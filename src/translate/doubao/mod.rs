// SPDX-License-Identifier: GPL-3.0-only
//! DBT-002..008：匿名豆包文本翻译，串行批次与退避共享整轮预算。

pub(crate) mod languages;
#[cfg(test)]
mod live_tests;
mod split;
#[cfg(test)]
mod tests;

use crate::settings::TranslationSettings;
use crate::translate::{
    DoubaoFailure, HttpMethod, HttpRequest, HttpTransport, TranslateError, TranslationRequest, TranslationResult,
    TranslationToken, send_request,
};
use split::Piece;
use std::time::{Duration, Instant};

const URL: &str = "https://ime.doubao.com/api/v2/tools/translate";
const MAX_BATCH: usize = 100;

struct Budget<'a> {
    deadline: Instant,
    token: &'a TranslationToken,
}

impl Budget<'_> {
    fn check(&self) -> Result<Duration, TranslateError> {
        if self.token.is_cancelled() {
            return Err(TranslateError::Cancelled);
        }
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or(TranslateError::Timeout)
    }

    fn wait(&self, delay: Duration) -> Result<(), TranslateError> {
        let until = Instant::now() + delay;
        loop {
            let remaining = self.check()?;
            let Some(pause) = until.checked_duration_since(Instant::now()) else {
                return Ok(());
            };
            std::thread::sleep(pause.min(remaining).min(Duration::from_millis(10)));
        }
    }
}

pub fn translate(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    transport: &dyn HttpTransport,
    token: &TranslationToken,
) -> Result<TranslationResult, TranslateError> {
    let budget = Budget {
        deadline: Instant::now() + Duration::from_secs(settings.timeout_secs as u64),
        token,
    };
    translate_budget(request, transport, &budget)
}

fn translate_budget(
    request: &TranslationRequest,
    transport: &dyn HttpTransport,
    budget: &Budget<'_>,
) -> Result<TranslationResult, TranslateError> {
    budget.check()?;
    let source =
        languages::code(request.source_language.as_deref().unwrap_or("auto"), true).map_err(TranslateError::Config)?;
    let target = languages::code(&request.target_language, false).map_err(TranslateError::Config)?;
    let pieces = split::split(&request.text, budget)?;
    let inputs: Vec<&str> = pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Text(value) => Some(*value),
            _ => None,
        })
        .collect();
    if inputs.is_empty() {
        return Err(TranslateError::EmptyTranslation);
    }
    let mut translated = Vec::with_capacity(inputs.len());
    for batch in inputs.chunks(MAX_BATCH) {
        budget.check()?;
        let body = serde_json::to_vec(
            &serde_json::json!({ "source_language": source, "target_language": target, "text_list": batch }),
        )
        .map_err(|_| TranslateError::InvalidJson)?;
        let mut attempt = 0;
        loop {
            let http = HttpRequest {
                method: HttpMethod::Post,
                url: URL.into(),
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: body.clone(),
                timeout: budget.check()?,
            };
            let response = send_request(transport, &http, budget.token)?;
            budget.check()?;
            match parse(&response.body, batch.len()) {
                Ok(values) => {
                    translated.extend(values);
                    break;
                }
                Err((_, true)) if attempt < 2 => {
                    attempt += 1;
                    budget.wait(Duration::from_millis(600 * attempt))?;
                }
                Err((error, _)) => return Err(error),
            }
        }
    }
    let mut output = String::new();
    let mut values = translated.into_iter();
    for piece in pieces {
        budget.check()?;
        match piece {
            Piece::Local(value) => output.push_str(value),
            Piece::Text(_) => output.push_str(&values.next().ok_or(TranslateError::MissingTranslation)?),
        }
    }
    budget.check()?;
    Ok(TranslationResult { text: output })
}

fn parse(body: &[u8], expected: usize) -> Result<Vec<String>, (TranslateError, bool)> {
    let fail = |error| (error, false);
    let raw = std::str::from_utf8(body).map_err(|_| fail(TranslateError::InvalidUtf8))?;
    let value: serde_json::Value = serde_json::from_str(raw).map_err(|_| fail(TranslateError::InvalidJson))?;
    let code = value
        .get("code")
        .and_then(|value| value.as_i64())
        .ok_or_else(|| fail(TranslateError::MissingTranslation))?;
    if code != 0 {
        let rejection = value.get("msg").and_then(|value| value.as_str()) == Some("rejection");
        let kind = match code {
            900102019 | 900102021 => DoubaoFailure::RateLimited,
            900102022 if rejection => DoubaoFailure::RateLimited,
            900102020 => DoubaoFailure::Language,
            900102005 | 400 => DoubaoFailure::Request,
            _ => DoubaoFailure::Service,
        };
        return Err((TranslateError::Doubao { kind, code }, code == 900102022 && !rejection));
    }
    let list = value
        .pointer("/data/translation_list")
        .and_then(|value| value.as_array())
        .filter(|list| list.len() == expected)
        .ok_or_else(|| fail(TranslateError::MissingTranslation))?;
    list.iter()
        .map(|item| {
            let text = item
                .get("translation")
                .and_then(|value| value.as_str())
                .ok_or_else(|| fail(TranslateError::MissingTranslation))?;
            if text.trim().is_empty() {
                return Err(fail(TranslateError::EmptyTranslation));
            }
            Ok(text.to_owned())
        })
        .collect()
}

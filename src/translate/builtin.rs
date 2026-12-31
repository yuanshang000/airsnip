// SPDX-License-Identifier: GPL-3.0-only
//! 内置网页翻译接口（ADR 0071）：Google GTX 与 Bing 网页版。
//!
//! 两者都不需要用户配置 Base URL / 模型 / API Key；只发送用户显式触发的 OCR 文本。
//! Bing 网页版先取翻译页里的防滥用令牌，再调用 `ttranslatev3` 表单接口。

use std::time::Duration;

use serde_json::Value;

use crate::settings::{ProviderKind, TranslationSettings};

use super::{
    FieldError, HttpMethod, HttpRequest, HttpTransport, RenderedRequest, TranslateError, TranslationRequest,
    TranslationToken, send_request,
};

const GOOGLE_URL: &str = "https://translate.googleapis.com/translate_a/single";
const BING_PAGE_URL: &str = "https://www.bing.com/translator";
const BING_TRANSLATE_URL: &str = "https://www.bing.com/ttranslatev3?isVertical=1";
const BING_FALLBACK_IID: &str = "translator.5023";
const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// 执行内置 Provider 的翻译请求；仅支持 GoogleGtx / BingWeb。
pub(super) fn translate_builtin(
    provider: ProviderKind,
    settings: &TranslationSettings,
    request: &TranslationRequest,
    transport: &dyn HttpTransport,
    cancel: &TranslationToken,
) -> Result<String, TranslateError> {
    match provider {
        ProviderKind::GoogleGtx => translate_google(settings, request, transport, cancel),
        ProviderKind::BingWeb => translate_bing(settings, request, transport, cancel),
        _ => Err(TranslateError::Config(FieldError::BaseUrlNotHttps)),
    }
}

fn translate_google(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    transport: &dyn HttpTransport,
    cancel: &TranslationToken,
) -> Result<String, TranslateError> {
    let rendered = build_google_request(request);
    let http_request = into_http_request(rendered, settings);
    let response = send_request(transport, &http_request, cancel)?;
    parse_google_response(&response.body)
}

fn build_google_request(request: &TranslationRequest) -> RenderedRequest {
    let source = request.source_language.as_deref().unwrap_or("auto");
    let url = format!(
        "{GOOGLE_URL}?client=gtx&sl={}&tl={}&dt=t&q={}",
        percent_encode(&google_language(source)),
        percent_encode(&google_language(&request.target_language)),
        percent_encode(&request.text),
    );
    RenderedRequest {
        method: HttpMethod::Get,
        url,
        headers: Vec::new(),
        body: Vec::new(),
    }
}

fn parse_google_response(body: &[u8]) -> Result<String, TranslateError> {
    let value = parse_json(body)?;
    let segments = value
        .get(0)
        .and_then(Value::as_array)
        .ok_or(TranslateError::MissingTranslation)?;
    let mut text = String::new();
    for segment in segments {
        if let Some(part) = segment.get(0).and_then(Value::as_str) {
            text.push_str(part);
        }
    }
    finish_text(text)
}

fn translate_bing(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    transport: &dyn HttpTransport,
    cancel: &TranslationToken,
) -> Result<String, TranslateError> {
    let page_request = HttpRequest {
        method: HttpMethod::Get,
        url: BING_PAGE_URL.into(),
        headers: vec![
            ("User-Agent".into(), BROWSER_UA.into()),
            ("Accept".into(), "text/html,application/xhtml+xml".into()),
        ],
        body: Vec::new(),
        timeout: Duration::from_secs(settings.timeout_secs as u64),
    };
    let page = send_request(transport, &page_request, cancel)?;
    let html = std::str::from_utf8(&page.body).map_err(|_| TranslateError::InvalidUtf8)?;
    let params = parse_bing_params(html)?;
    let translate_request = build_bing_translate_request(settings, request, &params)?;
    let response = send_request(transport, &translate_request, cancel)?;
    parse_bing_response(&response.body)
}

#[derive(Debug)]
struct BingParams {
    key: String,
    token: String,
    ig: String,
    iid: String,
}

fn build_bing_translate_request(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    params: &BingParams,
) -> Result<HttpRequest, TranslateError> {
    let from = bing_language(request.source_language.as_deref().unwrap_or("auto"));
    let to = bing_language(&request.target_language);
    if to.is_empty() {
        return Err(TranslateError::Config(FieldError::TargetLanguageEmpty));
    }
    let from = if from.is_empty() {
        "auto-detect".to_string()
    } else {
        from
    };
    let form = format!(
        "fromLang={}&to={}&text={}&token={}&key={}",
        percent_encode(&from),
        percent_encode(&to),
        percent_encode(&request.text),
        percent_encode(&params.token),
        percent_encode(&params.key),
    );
    Ok(HttpRequest {
        method: HttpMethod::Post,
        url: format!(
            "{BING_TRANSLATE_URL}&IG={}&IID={}",
            percent_encode(&params.ig),
            percent_encode(&params.iid)
        ),
        headers: vec![
            ("User-Agent".into(), BROWSER_UA.into()),
            ("Content-Type".into(), "application/x-www-form-urlencoded".into()),
        ],
        body: form.into_bytes(),
        timeout: Duration::from_secs(settings.timeout_secs as u64),
    })
}

fn parse_bing_params(html: &str) -> Result<BingParams, TranslateError> {
    let (key, token) = parse_bing_helper(html)?;
    let ig = find_quoted_after(html, "IG:\"")
        .or_else(|| find_quoted_after(html, "IG: \""))
        .filter(|value| !value.is_empty() && value.len() <= 128 && value.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or(TranslateError::MissingTranslation)?;
    let iid = find_bing_iid(html).unwrap_or_else(|| BING_FALLBACK_IID.to_string());
    Ok(BingParams {
        key,
        token,
        ig: ig.to_string(),
        iid,
    })
}

fn parse_bing_helper(html: &str) -> Result<(String, String), TranslateError> {
    let start = html
        .find("params_AbusePreventionHelper")
        .ok_or(TranslateError::MissingTranslation)?;
    let rest = &html[start..];
    let open = rest.find('[').ok_or(TranslateError::MissingTranslation)?;
    let tail = &rest[open + 1..];
    let close = tail.find(']').ok_or(TranslateError::MissingTranslation)?;
    let mut parts = tail[..close].split(',');
    let key = parts.next().map(str::trim).unwrap_or("").to_string();
    let token = parts
        .next()
        .map(str::trim)
        .map(|value| value.trim_matches('"').to_string())
        .unwrap_or_default();
    if key.is_empty() || key.len() > 32 || !key.bytes().all(|b| b.is_ascii_digit()) || !valid_bing_token(&token) {
        return Err(TranslateError::MissingTranslation);
    }
    Ok((key, token))
}

fn valid_bing_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= 4096 && token.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

fn find_quoted_after<'a>(html: &'a str, marker: &str) -> Option<&'a str> {
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn find_bing_iid(html: &str) -> Option<String> {
    let marker = "data-iid=\"";
    let mut rest = html;
    while let Some(pos) = rest.find(marker) {
        let after = &rest[pos + marker.len()..];
        let end = after.find('"')?;
        let value = &after[..end];
        if let Some(suffix) = value.strip_prefix("translator.")
            && !suffix.is_empty()
            && suffix.len() <= 16
            && suffix.bytes().all(|b| b.is_ascii_digit())
        {
            return Some(value.to_string());
        }
        rest = &rest[pos + marker.len()..];
    }
    None
}

fn parse_bing_response(body: &[u8]) -> Result<String, TranslateError> {
    let value = parse_json(body)?;
    let first = value
        .as_array()
        .and_then(|items| items.first())
        .ok_or(TranslateError::MissingTranslation)?;
    let translations = first
        .get("translations")
        .and_then(Value::as_array)
        .ok_or(TranslateError::MissingTranslation)?;
    let mut text = String::new();
    for item in translations {
        if let Some(part) = item.get("text").and_then(Value::as_str) {
            text.push_str(part);
        }
    }
    finish_text(text)
}

fn parse_json(body: &[u8]) -> Result<Value, TranslateError> {
    if body.len() > 1024 * 1024 {
        return Err(TranslateError::ResponseTooLarge);
    }
    let text = std::str::from_utf8(body).map_err(|_| TranslateError::InvalidUtf8)?;
    serde_json::from_str(text).map_err(|_| TranslateError::InvalidJson)
}

fn finish_text(text: String) -> Result<String, TranslateError> {
    let trimmed = text.trim();
    (!trimmed.is_empty())
        .then(|| trimmed.to_string())
        .ok_or(TranslateError::EmptyTranslation)
}

fn into_http_request(rendered: RenderedRequest, settings: &TranslationSettings) -> HttpRequest {
    HttpRequest {
        method: rendered.method,
        url: rendered.url,
        headers: rendered.headers,
        body: rendered.body,
        timeout: Duration::from_secs(settings.timeout_secs as u64),
    }
}

fn google_language(code: &str) -> String {
    let trimmed = code.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "zh" | "zh-hans" | "zh-cn" | "zh_cn" => "zh-CN".into(),
        "zh-hant" | "zh-tw" | "zh_tw" => "zh-TW".into(),
        "auto" | "" => "auto".into(),
        _ => trimmed.to_string(),
    }
}

fn bing_language(code: &str) -> String {
    let trimmed = code.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" | "auto" | "auto-detect" => String::new(),
        "zh" | "zh-hans" | "zh-cn" | "zh_cn" => "zh-Hans".into(),
        "zh-hant" | "zh-tw" | "zh_tw" => "zh-Hant".into(),
        _ => trimmed.to_string(),
    }
}

fn percent_encode(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TranslationSettings;
    use std::sync::Mutex;

    struct FakeTransport {
        requests: Mutex<Vec<HttpRequest>>,
        responses: Mutex<Vec<super::super::HttpResponse>>,
    }

    impl FakeTransport {
        fn new(responses: Vec<super::super::HttpResponse>) -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                responses: Mutex::new(responses),
            }
        }
    }

    impl HttpTransport for FakeTransport {
        fn send(
            &self,
            request: &HttpRequest,
            _cancel: &TranslationToken,
        ) -> Result<super::super::HttpResponse, TranslateError> {
            self.requests.lock().unwrap().push(request.clone());
            if self.responses.lock().unwrap().is_empty() {
                return Err(TranslateError::Network);
            }
            Ok(self.responses.lock().unwrap().remove(0))
        }
    }

    fn settings(provider: ProviderKind) -> TranslationSettings {
        TranslationSettings {
            enabled: true,
            provider,
            source_language: "auto".into(),
            target_language: "zh-Hans".into(),
            timeout_secs: 30,
            ..TranslationSettings::default()
        }
    }

    fn request(text: &str) -> TranslationRequest {
        TranslationRequest {
            text: text.into(),
            source_language: Some("auto".into()),
            target_language: "zh-Hans".into(),
        }
    }

    fn response(body: &str) -> super::super::HttpResponse {
        super::super::HttpResponse {
            status: 200,
            location: None,
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn google_request_uses_gtx_get_and_maps_language_codes() {
        let rendered = build_google_request(&TranslationRequest {
            text: "Hello \"world\"\n第二行".into(),
            source_language: Some("auto".into()),
            target_language: "zh-Hans".into(),
        });
        assert_eq!(rendered.method, HttpMethod::Get);
        assert!(
            rendered
                .url
                .starts_with("https://translate.googleapis.com/translate_a/single?")
        );
        assert!(rendered.url.contains("client=gtx"));
        assert!(rendered.url.contains("sl=auto"));
        assert!(rendered.url.contains("tl=zh-CN"));
        assert!(rendered.url.contains("dt=t"));
        assert!(
            rendered
                .url
                .contains("q=Hello%20%22world%22%0A%E7%AC%AC%E4%BA%8C%E8%A1%8C")
        );
        assert!(rendered.body.is_empty());
    }

    #[test]
    fn google_response_concatenates_segments_and_rejects_bad_shapes() {
        let body = br#"[[["\u4f60\u597d","Hello",null,null,10],["\u4e16\u754c","world",null,null,10]],null,"en"]"#;
        assert_eq!(parse_google_response(body), Ok("你好世界".into()));
        assert_eq!(parse_google_response(b"{}"), Err(TranslateError::MissingTranslation));
        assert_eq!(
            parse_google_response(br#"[[[""]]]"#),
            Err(TranslateError::EmptyTranslation)
        );
        assert_eq!(parse_google_response(b"not json"), Err(TranslateError::InvalidJson));
    }

    #[test]
    fn google_translate_uses_transport_and_parses_response() {
        let transport = FakeTransport::new(vec![response(r#"[[["你好","Hello",null,null,10]],null,"en"]"#)]);
        let token = TranslationToken::default();
        let out = translate_builtin(
            ProviderKind::GoogleGtx,
            &settings(ProviderKind::GoogleGtx),
            &request("Hello"),
            &transport,
            &token,
        );
        assert_eq!(out, Ok("你好".into()));
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, HttpMethod::Get);
    }

    #[test]
    fn bing_parses_web_tokens() {
        let html = r#"<script>IG:"ABC123", params_AbusePreventionHelper = [1700000000,"tok-1_2.3",3600000];</script><div data-iid="translator.5026"></div>"#;
        let params = parse_bing_params(html).unwrap();
        assert_eq!(params.key, "1700000000");
        assert_eq!(params.token, "tok-1_2.3");
        assert_eq!(params.ig, "ABC123");
        assert_eq!(params.iid, "translator.5026");
        assert_eq!(
            parse_bing_params("<html></html>").unwrap_err(),
            TranslateError::MissingTranslation
        );
    }

    #[test]
    fn bing_flow_fetches_page_then_posts_form_and_parses_result() {
        let page = response(
            r#"<script>IG:"AB12"; params_AbusePreventionHelper = [99,"secret-tok",3600];</script><i data-iid="translator.5026"></i>"#,
        );
        let translated = response(r#"[{"translations":[{"text":"你好，世界","to":"zh-Hans"}]}]"#);
        let transport = FakeTransport::new(vec![page, translated]);
        let token = TranslationToken::default();
        let out = translate_builtin(
            ProviderKind::BingWeb,
            &settings(ProviderKind::BingWeb),
            &request("Hello, world"),
            &transport,
            &token,
        );
        assert_eq!(out, Ok("你好，世界".into()));
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].method, HttpMethod::Get);
        assert_eq!(requests[0].url, BING_PAGE_URL);
        assert_eq!(requests[1].method, HttpMethod::Post);
        assert!(requests[1].url.starts_with(BING_TRANSLATE_URL));
        assert!(requests[1].url.contains("IG=AB12"));
        assert!(requests[1].url.contains("IID=translator.5026"));
        let body = String::from_utf8(requests[1].body.clone()).unwrap();
        assert!(body.contains("fromLang=auto-detect"));
        assert!(body.contains("to=zh-Hans"));
        assert!(body.contains("text=Hello%2C%20world"));
        assert!(body.contains("token=secret-tok"));
        assert!(body.contains("key=99"));
    }

    #[test]
    #[ignore = "需要访问真实 Bing 网页翻译接口"]
    fn real_bing_web_translates_hello_world() {
        let transport = crate::translate::WinHttpTransport;
        let token = TranslationToken::default();
        let out = translate_builtin(
            ProviderKind::BingWeb,
            &settings(ProviderKind::BingWeb),
            &request("Hello world"),
            &transport,
            &token,
        )
        .expect("real bing translation");
        println!("bing output: {out}");
        assert!(!out.trim().is_empty());
    }

    #[test]
    fn builtin_validation_needs_no_url_model_or_key() {
        for provider in [ProviderKind::GoogleGtx, ProviderKind::BingWeb] {
            let s = settings(provider);
            assert!(super::super::validate_translation_settings(&s, false).is_empty());
            let mut bad = s;
            bad.target_language.clear();
            assert_eq!(
                super::super::validate_translation_settings(&bad, false),
                vec![FieldError::TargetLanguageEmpty]
            );
        }
    }
}

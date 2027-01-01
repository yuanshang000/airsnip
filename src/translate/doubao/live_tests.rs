// SPDX-License-Identifier: GPL-3.0-only
//! DBT-009：仅在用户授权后发送现场生成的无敏感合成文本。

use super::*;
use crate::settings::ProviderKind;
use crate::translate::{RestTranslationBackend, WinHttpTransport, run_with_timeout};
use std::sync::Arc;

#[test]
#[ignore = "requires explicit AIRSNIP_DOUBAO_TRANSLATE_SYNTHETIC=1; generated public test sentences only"]
fn real_doubao_translation_synthetic_text_only() {
    assert_eq!(std::env::var("AIRSNIP_DOUBAO_TRANSLATE_SYNTHETIC").as_deref(), Ok("1"));
    let long = format!(
        "{}\n\n{}\n",
        "This is a generated weather test sentence. ".repeat(85),
        "Please preserve the paragraph structure."
    );
    let cases = [
        ("zh-en", "今天天气很好，我们一起去公园散步。".to_owned(), "auto", "en"),
        ("en-zh", "The weather is fine today.".to_owned(), "en", "zh"),
        ("en-ja", "Have a nice day.".to_owned(), "en", "ja"),
        ("long-en-zh", long, "en", "zh"),
    ];
    for (label, text, source, target) in cases {
        let settings = TranslationSettings {
            provider: ProviderKind::DoubaoIme,
            enabled: true,
            source_language: source.into(),
            target_language: target.into(),
            ..Default::default()
        };
        let input_chars = text.chars().count();
        let newline_count = text.matches('\n').count();
        let started = Instant::now();
        let result = run_with_timeout(
            Arc::new(RestTranslationBackend::new(settings, Arc::new(WinHttpTransport))),
            TranslationRequest {
                text,
                source_language: Some(source.into()),
                target_language: target.into(),
            },
            String::new(),
            TranslationToken::default(),
            Duration::from_secs(30),
        );
        match result {
            Ok(result) => {
                assert!(!result.text.trim().is_empty(), "{label}: empty output");
                if target == "zh" {
                    assert!(
                        result
                            .text
                            .chars()
                            .any(|character| ('\u{4e00}'..='\u{9fff}').contains(&character)),
                        "{label}: no expected script"
                    );
                }
                if target == "en" {
                    assert!(
                        result.text.to_ascii_lowercase().contains("weather"),
                        "{label}: semantic check failed"
                    );
                }
                if target == "ja" {
                    assert!(
                        result
                            .text
                            .chars()
                            .any(|character| ('\u{3040}'..='\u{30ff}').contains(&character)),
                        "{label}: no expected script"
                    );
                }
                assert_eq!(
                    result.text.matches('\n').count(),
                    newline_count,
                    "{label}: paragraph structure changed"
                );
                eprintln!(
                    "doubao-live case={label} input_chars={input_chars} output_chars={} elapsed_ms={} success=true",
                    result.text.chars().count(),
                    started.elapsed().as_millis()
                );
            }
            Err(error) => panic!(
                "doubao-live case={label} elapsed_ms={} failure={error}",
                started.elapsed().as_millis()
            ),
        }
    }
}

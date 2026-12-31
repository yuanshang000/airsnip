// SPDX-License-Identifier: GPL-3.0-only
//! 设置、字段校验与 DPAPI 凭据规格测试（SET-01..05）。

use crate::i18n::{Key, Lang, SettingsKey, text};
use crate::settings::{Config, HeaderEntry, ProviderKind, ScreenshotTranslateMode, TranslationSettings};
use crate::translate::{
    SecretStore, TranslateViewState, TranslationModel, TranslationResult, normalize_translation_for_save,
};

use super::support_tests::{custom_settings, openai_settings, temp_dir};

#[test]
fn set_01_settings_pages_fields_and_save_normalization() {
    for lang in Lang::ALL {
        for key in [SettingsKey::NavOcr, SettingsKey::NavTranslation] {
            let value = text(lang, Key::Settings(key));
            assert!(!value.trim().is_empty(), "{lang:?} {key:?} 缺文案");
            assert_ne!(value, "TODO", "{lang:?} {key:?} 仍是占位文案");
        }
    }
    assert_ne!(
        text(Lang::ZhHans, Key::Settings(SettingsKey::NavOcr)),
        text(Lang::En, Key::Settings(SettingsKey::NavOcr)),
        "OCR 页导航需本地化"
    );
    assert_ne!(
        text(Lang::ZhHans, Key::Settings(SettingsKey::NavTranslation)),
        text(Lang::En, Key::Settings(SettingsKey::NavTranslation)),
        "翻译页导航需本地化"
    );

    // 配置结构必须容纳翻译页全部字段，且 Provider 两档都存在。
    let settings = TranslationSettings {
        enabled: true,
        provider: ProviderKind::CustomRest,
        base_url: "https://api.example.com/v1/translate".into(),
        model: "m".into(),
        source_language: "auto".into(),
        target_language: "zh-Hans".into(),
        timeout_secs: 30,
        headers: vec![HeaderEntry {
            name: "X-Api-Key".into(),
            value: "{{api_key}}".into(),
        }],
        request_template: "{\"text\":\"{{text}}\"}".into(),
        response_pointer: "/translation".into(),
        screenshot_mode: ScreenshotTranslateMode::OcrText,
        google_verify_hint: true,
        google_verify_recovery: true,
    };
    assert_eq!(settings.provider, ProviderKind::CustomRest);
    assert_ne!(ProviderKind::OpenAiCompatible, ProviderKind::CustomRest);

    let mut valid = openai_settings();
    let errors = normalize_translation_for_save(&mut valid, true);
    assert!(errors.is_empty());
    assert!(valid.enabled, "必填项合法时才把翻译开关持久化为开");

    let mut invalid = openai_settings();
    invalid.base_url = "http://insecure.example.com".into();
    invalid.enabled = true;
    let errors = normalize_translation_for_save(&mut invalid, true);
    assert!(!errors.is_empty(), "非法配置应标出缺失/非法字段");
    assert!(!invalid.enabled, "非法时必须保持翻译开关为关");
}

#[test]
fn set_02_config_has_no_key_and_secret_uses_dpapi_file() {
    let dir = temp_dir("set02");
    let settings = custom_settings();
    let mut cfg = Config::default();
    cfg.ocr.enabled = false;
    cfg.ocr.translation = settings.clone();
    let encoded = toml::to_string_pretty(&cfg).expect("serialize config");
    for field in [
        "[ocr.translation]",
        "provider = \"custom_rest\"",
        "base_url",
        "model",
        "source_language",
        "target_language",
        "timeout_secs",
        "headers",
        "request_template",
        "response_pointer",
    ] {
        assert!(
            encoded.contains(field),
            "config.toml 缺少非密钥字段 {field}:\n{encoded}"
        );
    }
    assert!(
        !encoded.lines().any(|line| line.trim_start().starts_with("api_key")),
        "config.toml 不得出现 API Key 字段"
    );
    assert!(!encoded.contains("sk-set02-secret"), "config.toml 不得出现密钥明文");

    let path = SecretStore::api_key_path(&dir);
    assert_eq!(path, dir.join("secrets").join("translate_api_key.dpapi"));
    SecretStore::save_api_key(&dir, "sk-set02-secret").expect("save api key");
    assert!(path.is_file(), "密钥文件应写入配置目录 secrets 下");
    let bytes = std::fs::read(&path).expect("read secret file");
    assert_ne!(bytes, b"sk-set02-secret");
    assert!(!bytes.windows(b"sk-set02-secret".len()).any(|w| w == b"sk-set02-secret"));
    assert_eq!(SecretStore::load_api_key(&dir).as_deref(), Some("sk-set02-secret"));

    let back: Config = toml::from_str(&encoded).expect("reload config");
    assert_eq!(back.ocr.translation, settings, "重新加载设置应还原非密钥字段");
    assert_eq!(
        SecretStore::load_api_key(&dir).as_deref(),
        Some("sk-set02-secret"),
        "密钥应可解密"
    );
}

#[test]
fn set_03_corrupt_missing_clear_and_atomic_write_failure() {
    let dir = temp_dir("set03");
    assert_eq!(SecretStore::load_api_key(&dir), None, "密钥不存在视为未保存");

    let path = SecretStore::api_key_path(&dir);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"corrupted-ciphertext").unwrap();
    assert_eq!(SecretStore::load_api_key(&dir), None, "损坏密文视为未保存且不崩溃");

    SecretStore::save_api_key(&dir, "sk-recovered").expect("重新保存应恢复");
    assert_eq!(SecretStore::load_api_key(&dir).as_deref(), Some("sk-recovered"));

    let old_bytes = std::fs::read(&path).unwrap();
    let mut permissions = std::fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions).unwrap();
    let failed = SecretStore::save_api_key(&dir, "sk-new-value");
    let mut permissions = std::fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(false);
    std::fs::set_permissions(&path, permissions).unwrap();
    assert!(failed.is_err(), "原子替换失败时应返回错误");
    assert_eq!(std::fs::read(&path).unwrap(), old_bytes, "写失败时旧密钥文件必须保留");
    assert_eq!(SecretStore::load_api_key(&dir).as_deref(), Some("sk-recovered"));
    let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path() != path)
        .collect();
    assert!(leftovers.is_empty(), "写失败不得留下半写临时文件：{leftovers:?}");

    SecretStore::clear_api_key(&dir).expect("clear api key");
    assert!(!path.exists(), "点击清除应删除密钥文件");
    assert_eq!(SecretStore::load_api_key(&dir), None);
    SecretStore::save_api_key(&dir, "sk-after-clear").expect("清除后可重新保存");
    assert_eq!(SecretStore::load_api_key(&dir).as_deref(), Some("sk-after-clear"));
}

#[test]
fn set_04_tolerant_config_deserialization_preserves_other_fields() {
    let unknown_provider = r#"
window_snap = false
last_save_dir = "C:\\keep"
[ocr.translation]
provider = "future_provider"
base_url = "https://api.example.com/v1/"
model = "m"
timeout_secs = 12
"#;
    let cfg = Config::parse_with_migrations(unknown_provider);
    assert_eq!(cfg.ocr.translation.provider, ProviderKind::GoogleGtx);
    assert_eq!(cfg.ocr.translation.timeout_secs, 12);
    assert_eq!(cfg.ocr.translation.base_url, "https://api.example.com/v1/");
    assert_eq!(cfg.ocr.translation.model, "m");
    assert!(!cfg.window_snap, "其他已知字段不得因单项错误重置");
    assert_eq!(cfg.last_save_dir.as_deref(), Some(r"C:\keep"));

    let non_number_timeout = r#"
window_snap = false
last_save_dir = "C:\\keep"
[ocr.translation]
provider = "custom_rest"
base_url = "https://api.example.com/v1/translate"
model = "m"
timeout_secs = "not-a-number"
"#;
    let cfg = Config::parse_with_migrations(non_number_timeout);
    assert_eq!(cfg.ocr.translation.timeout_secs, 30, "非数字超时应回落默认 30");
    assert_eq!(cfg.ocr.translation.provider, ProviderKind::CustomRest);
    assert_eq!(cfg.ocr.translation.base_url, "https://api.example.com/v1/translate");
    assert!(!cfg.window_snap);
    assert_eq!(cfg.last_save_dir.as_deref(), Some(r"C:\keep"));

    for bad_timeout in [0, 121, 999] {
        let text = format!(
            r#"
window_snap = false
[ocr.translation]
provider = "custom_rest"
base_url = "https://api.example.com/v1/translate"
model = "m"
timeout_secs = {bad_timeout}
"#
        );
        let cfg = Config::parse_with_migrations(&text);
        assert_eq!(cfg.ocr.translation.timeout_secs, 30, "越界超时 {bad_timeout} 应回落 30");
        assert_eq!(cfg.ocr.translation.provider, ProviderKind::CustomRest);
        assert_eq!(cfg.ocr.translation.base_url, "https://api.example.com/v1/translate");
        assert!(!cfg.window_snap);
    }

    let missing_fields = r#"
window_snap = false
[ocr.translation]
provider = "custom_rest"
"#;
    let cfg = Config::parse_with_migrations(missing_fields);
    assert_eq!(cfg.ocr.translation.provider, ProviderKind::CustomRest);
    assert_eq!(cfg.ocr.translation.timeout_secs, 30);
    assert_eq!(cfg.ocr.translation.source_language, "auto");
    assert_eq!(cfg.ocr.translation.target_language, "zh-CN");
    assert!(cfg.ocr.translation.headers.is_empty());
    assert_eq!(cfg.ocr.translation.request_template, "");
    assert_eq!(cfg.ocr.translation.response_pointer, "");
    assert!(!cfg.window_snap);

    let dir = temp_dir("set04");
    let file = dir.join("config.toml");
    std::fs::write(&file, unknown_provider).unwrap();
    let _ = Config::parse_with_migrations(unknown_provider);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        unknown_provider,
        "用户不主动保存时文件不得被改写"
    );
}

#[test]
fn set_05_settings_snapshot_is_immutable_and_next_trigger_uses_new_config() {
    let mut settings = openai_settings();
    let mut model = TranslationModel::new();
    let (first_generation, first_snapshot) = model.start("source".into(), &settings, true).unwrap();
    settings.base_url = "https://new.example.com/v2/".into();
    settings.model = "new-model".into();
    settings.timeout_secs = 99;
    assert_eq!(
        first_snapshot.settings,
        openai_settings(),
        "在途请求使用开始时的配置快照"
    );
    assert_eq!(first_snapshot.source_text, "source");
    assert_eq!(model.snapshot(), Some(&first_snapshot));
    assert!(model.complete(
        first_generation,
        Ok(TranslationResult {
            text: "旧配置译文".into()
        })
    ));
    assert!(matches!(model.state(), TranslateViewState::Done { .. }));

    let mut ocr = crate::ocr::OcrResultModel::new();
    let image = crate::ocr::RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
    let g = ocr.begin(image);
    assert!(ocr.complete(g, Ok(vec![super::support_tests::ocr_line("source", 0, 0)])));
    let ocr_state = ocr.state().clone();
    settings.enabled = false;
    assert_eq!(ocr.state(), &ocr_state, "改翻译开关不得关闭已打开结果窗口");
    assert!(
        model.start("source".into(), &settings, true).is_none(),
        "翻译关闭后仍可查看旧结果，但不得启动新请求"
    );

    settings.enabled = true;
    let (second_generation, second_snapshot) = model.start("source".into(), &settings, true).unwrap();
    assert_eq!(second_snapshot.settings.base_url, "https://new.example.com/v2/");
    assert_eq!(second_snapshot.settings.model, "new-model");
    assert_eq!(second_snapshot.settings.timeout_secs, 99);
    assert!(second_generation > first_generation);
    assert!(model.complete(
        second_generation,
        Ok(TranslationResult {
            text: "新配置译文".into()
        })
    ));
}

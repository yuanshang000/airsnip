// SPDX-License-Identifier: GPL-3.0-only
//! 回归与运行约束规格测试（REG-01..06）。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::component::{ComponentManager, ComponentStore, DownloadToken, download_with};
use crate::i18n::{Key, Lang, OverlayKey, SettingsKey, text};
use crate::ocr::{
    OCR_IDLE_TIMEOUT, OcrBackend, OcrConfig, OcrError, OcrLine, OcrResultModel, OcrService, OcrTriggerContext,
    OcrTriggerDecision, OutputKind, RgbImage, decide_ocr_trigger, planned_output, result_window_font_sizes,
};
use crate::translate::{
    FieldError, TranslateError, TranslateViewState, TranslationBackend, TranslationModel, TranslationRequest,
    TranslationResult, TranslationToken, parse_translation_response, run_with_timeout, translation_window_font_sizes,
};

use super::support_tests::{ocr_line, openai_settings, temp_dir};

#[test]
fn reg_01_original_outputs_unchanged_and_never_open_ocr() {
    let cases = [
        (OutputKind::Copy, true, false, false, false),
        (OutputKind::DoubleClickCopy, true, false, false, false),
        (OutputKind::DoubleClickPin, false, false, true, false),
        (OutputKind::Save, false, true, false, false),
        (OutputKind::QuickSave, false, true, false, false),
        (OutputKind::Pin, false, false, true, false),
        (OutputKind::Longshot, false, false, false, true),
    ];
    for (kind, copies, saves, pins, longshot) in cases {
        for ocr_enabled in [false, true] {
            let effects = planned_output(kind, ocr_enabled);
            assert!(effects.closes_overlay, "{kind:?} 应关闭覆盖层");
            assert_eq!(effects.copies, copies, "{kind:?} copies");
            assert_eq!(effects.saves, saves, "{kind:?} saves");
            assert_eq!(effects.pins, pins, "{kind:?} pins");
            assert_eq!(effects.starts_longshot, longshot, "{kind:?} longshot");
            assert!(
                !effects.opens_ocr,
                "{kind:?}（ocr_enabled={ocr_enabled}）绝不能隐式打开 OCR"
            );
        }
    }
}

struct FailingBackend;

impl OcrBackend for FailingBackend {
    fn recognize(&self, _image: &RgbImage) -> Result<Vec<OcrLine>, OcrError> {
        Err(OcrError::Recognize("simulated failure".into()))
    }
}

#[test]
fn reg_02_ocr_and_translation_failures_keep_capture_and_files_intact() {
    let dir = temp_dir("reg02");
    let saved = dir.join("saved.png");
    std::fs::write(&saved, b"saved-before-failure").unwrap();
    let image = RgbImage::new(2, 1, vec![1, 2, 3, 4, 5, 6]).unwrap();
    let original = image.clone();

    let mut model = OcrResultModel::new();
    let generation = model.begin(image.clone());
    assert!(model.complete(generation, Err(OcrError::Recognize("bad".into()))));
    assert!(matches!(model.state(), crate::ocr::OcrViewState::Error { .. }));
    let (_, retry_image) = model.begin_retry().expect("失败后保留裁剪以便重试");
    assert_eq!(retry_image, original, "失败不得改写当前捕获");
    assert_eq!(std::fs::read(&saved).unwrap(), b"saved-before-failure");

    let mut ocr = OcrResultModel::new();
    let g = ocr.begin(image);
    assert!(ocr.complete(g, Ok(vec![ocr_line("原文", 0, 0)])));
    let before = ocr.state().clone();
    let settings = openai_settings();
    let mut translation = TranslationModel::new();
    let (tg, _) = translation.start("原文".into(), &settings, true).unwrap();
    assert!(translation.complete(tg, Err(TranslateError::Network)));
    assert_eq!(ocr.state(), &before, "翻译失败不得改动 OCR 结果");
    assert_eq!(ocr.source_text(), Some("原文"));
    assert_eq!(std::fs::read(&saved).unwrap(), b"saved-before-failure");
    assert!(!ocr.is_modal());
}

struct GateBackend {
    started: Mutex<Option<mpsc::Sender<()>>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
}

impl OcrBackend for GateBackend {
    fn recognize(&self, _image: &RgbImage) -> Result<Vec<OcrLine>, OcrError> {
        if let Some(tx) = self.started.lock().unwrap().take() {
            let _ = tx.send(());
        }
        let (lock, cv) = &*self.gate;
        let mut released = lock.lock().unwrap();
        while !*released {
            released = cv.wait(released).unwrap();
        }
        Ok(vec![ocr_line("done", 0, 0)])
    }
}

struct SlowTranslation;

impl TranslationBackend for SlowTranslation {
    fn translate(
        &self,
        _request: &TranslationRequest,
        _api_key: &str,
        _token: &TranslationToken,
    ) -> Result<TranslationResult, TranslateError> {
        std::thread::sleep(Duration::from_millis(200));
        Ok(TranslationResult { text: "late".into() })
    }
}

#[test]
fn reg_03_ui_side_returns_promptly_while_work_is_blocked_in_background() {
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let (started_tx, started_rx) = mpsc::channel();
    let gate_loader = Arc::clone(&gate);
    let started_holder = Arc::new(Mutex::new(Some(started_tx)));
    let started_loader = Arc::clone(&started_holder);
    let service = OcrService::with_loader(
        Arc::new(move |_| {
            Ok(Box::new(GateBackend {
                started: Mutex::new(started_loader.lock().unwrap().take()),
                gate: Arc::clone(&gate_loader),
            }))
        }),
        OCR_IDLE_TIMEOUT,
    );
    let config = OcrConfig {
        dll_path: PathBuf::from("fake.dll"),
        det_model: PathBuf::from("det.onnx"),
        rec_model: PathBuf::from("rec.onnx"),
        dictionary: PathBuf::from("dict.txt"),
    };
    let image = RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
    let start = Instant::now();
    let receiver = service.submit(config, image).expect("submit should not block");
    assert!(
        start.elapsed() < Duration::from_millis(150),
        "提交 OCR 不得阻塞 UI/调用线程"
    );
    started_rx.recv_timeout(Duration::from_secs(1)).expect("engine running");
    let mut model = OcrResultModel::new();
    let generation = model.begin(RgbImage::new(1, 1, vec![0, 0, 0]).unwrap());
    assert_eq!(
        model.state(),
        &crate::ocr::OcrViewState::Loading { generation },
        "结果窗口先显示识别中"
    );
    model.close();
    let (lock, cv) = &*gate;
    *lock.lock().unwrap() = true;
    cv.notify_all();
    assert!(receiver.recv_timeout(Duration::from_secs(1)).is_ok());
    assert!(!model.complete(generation, Ok(vec![ocr_line("late", 0, 0)])));

    let settings = openai_settings();
    let start = Instant::now();
    let mut translation = TranslationModel::new();
    let (tg, _) = translation.start("source".into(), &settings, true).unwrap();
    assert!(
        start.elapsed() < Duration::from_millis(50),
        "点击翻译应立即显示翻译中，不等待后台"
    );
    assert_eq!(translation.state(), &TranslateViewState::Loading { generation: tg });
    assert!(translation.cancel(tg));
    let start = Instant::now();
    let timeout = run_with_timeout(
        Arc::new(SlowTranslation),
        TranslationRequest {
            text: "source".into(),
            source_language: Some("auto".into()),
            target_language: "zh-Hans".into(),
        },
        "key".into(),
        TranslationToken::default(),
        Duration::from_millis(20),
    );
    assert_eq!(timeout, Err(TranslateError::Timeout));
    assert!(start.elapsed() < Duration::from_millis(150), "超时应及时响应界面");

    // 慢速组件下载：取消后立即返回，不阻塞调用线程。
    let root = temp_dir("reg03-download");
    let store = ComponentStore::new(&root);
    let token = DownloadToken::default();
    let cancel_handle = token.clone();
    let slow_gate = Arc::new((Mutex::new(false), Condvar::new()));
    let slow_gate_closure = Arc::clone(&slow_gate);
    let (done_tx, done_rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let token_in_closure = token.clone();
        let result = download_with(
            &store,
            "1.0.0",
            "https://example.invalid/ocr.zip",
            &"0".repeat(64),
            &token,
            &mut |_, _| {},
            move |emit| {
                emit(b"partial", 7, None)?;
                let (lock, cv) = &*slow_gate_closure;
                let mut released = lock.lock().unwrap();
                while !*released {
                    released = cv.wait(released).unwrap();
                }
                if token_in_closure.is_cancelled() {
                    return Err("cancelled".into());
                }
                Ok(7)
            },
        );
        let _ = done_tx.send(result);
    });
    std::thread::sleep(Duration::from_millis(30));
    cancel_handle.cancel();
    {
        let (lock, cv) = &*slow_gate;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    let result = done_rx
        .recv_timeout(Duration::from_millis(300))
        .expect("取消下载应及时返回");
    assert!(
        matches!(result, Err(crate::component::ComponentError::Cancelled)),
        "{result:?}"
    );
    worker.join().expect("download worker joins");
}

#[test]
fn reg_04_idle_has_no_ocr_thread_network_or_polling() {
    let loads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&loads);
    let service = OcrService::with_loader(
        Arc::new(move |_| {
            counter.fetch_add(1, Ordering::AcqRel);
            Ok(Box::new(FailingBackend))
        }),
        OCR_IDLE_TIMEOUT,
    );
    assert!(!service.is_started(), "空闲且未触发时无 OCR 线程/引擎");
    assert_eq!(loads.load(Ordering::Acquire), 0);

    let root = temp_dir("reg04");
    let manager = ComponentManager::new(&root);
    assert_eq!(manager.network_requests(), 0);
    assert_eq!(manager.status(), crate::component::ComponentStatus::NotInstalled);

    let translation = TranslationModel::new();
    assert!(!translation.is_open());
    assert!(translation.snapshot().is_none());
}

#[test]
fn reg_05_errors_and_details_never_leak_sensitive_request_data() {
    let secrets = [
        "sk-super-secret-key",
        "Authorization",
        "Bearer",
        "X-Custom-Header",
        "secret-header-value",
        "TOP SECRET SOURCE",
        "TOP SECRET RESPONSE",
        "TRANSLATED SECRET",
    ];
    let errors = [
        TranslateError::Http(401),
        TranslateError::Redirect(302),
        TranslateError::Timeout,
        TranslateError::Network,
        TranslateError::Cancelled,
        TranslateError::ResponseTooLarge,
        TranslateError::InvalidUtf8,
        TranslateError::InvalidJson,
        TranslateError::InvalidPointer,
        TranslateError::MissingTranslation,
        TranslateError::EmptyTranslation,
        TranslateError::Config(FieldError::ApiKeyMissing),
        TranslateError::Config(FieldError::HeaderValueInvalid),
    ];
    for error in errors {
        for text in [error.to_string(), error.sanitized_detail(), format!("{error:?}")] {
            for secret in secrets {
                assert!(!text.contains(secret), "错误详情泄露 {secret}: {text}");
            }
        }
    }
    let error =
        parse_translation_response(b"{TOP SECRET RESPONSE", Some("/translation")).expect_err("invalid JSON must fail");
    assert_eq!(error, TranslateError::InvalidJson);
    for text in [error.to_string(), error.sanitized_detail(), format!("{error:?}")] {
        for secret in secrets {
            assert!(!text.contains(secret), "解析错误泄露 {secret}: {text}");
        }
    }
}

#[test]
fn reg_06_new_ui_texts_and_minimum_font_sizes() {
    let settings_keys = [SettingsKey::NavOcr, SettingsKey::NavTranslation];
    let overlay_keys = [
        OverlayKey::OcrLoading,
        OverlayKey::OcrTranslate,
        OverlayKey::OcrRetry,
        OverlayKey::OcrOpenSettings,
        OverlayKey::OcrCancel,
        OverlayKey::OcrTranslating,
        OverlayKey::OcrCancelled,
        OverlayKey::OcrTimeout,
        OverlayKey::OcrErrorComponentMissing,
        OverlayKey::OcrErrorComponentDamaged,
        OverlayKey::OcrErrorComponentIncomplete,
        OverlayKey::OcrErrorInitFailed,
        OverlayKey::OcrErrorRecognizeFailed,
        OverlayKey::OcrErrorInvalidImage,
        OverlayKey::OcrErrorServiceUnavailable,
        OverlayKey::OcrErrorResponseInvalid,
        OverlayKey::OcrErrorResponseTooLarge,
        OverlayKey::OcrErrorEmptyTranslation,
        OverlayKey::OcrErrorNetwork,
        OverlayKey::OcrErrorHttp,
        OverlayKey::OcrErrorConfig,
    ];
    let all_keys: Vec<Key> = settings_keys
        .iter()
        .copied()
        .map(Key::Settings)
        .chain(overlay_keys.iter().copied().map(Key::Overlay))
        .collect();
    assert!(Key::all().count() > all_keys.len());

    for key in &all_keys {
        assert!(
            Key::all().any(|candidate| candidate == *key),
            "新增文案键未进入全局语言表：{key:?}"
        );
        let zh_hans = text(Lang::ZhHans, *key);
        let zh_hant = text(Lang::ZhHant, *key);
        let en = text(Lang::En, *key);
        let ja = text(Lang::Ja, *key);
        for (lang, value) in [
            (Lang::ZhHans, zh_hans),
            (Lang::ZhHant, zh_hant),
            (Lang::En, en),
            (Lang::Ja, ja),
        ] {
            assert!(!value.trim().is_empty(), "{lang:?} 缺文案：{key:?}");
            assert_ne!(value, "TODO", "{lang:?} 仍是占位文案：{key:?}");
        }
        assert!(!en.chars().any(is_cjk), "英文文案不得出现 CJK：{key:?} -> {en}");
        assert!(ja.chars().any(is_kana), "日文文案应包含假名：{key:?} -> {ja}");
        assert_ne!(zh_hans, zh_hant, "繁简文案应有差异：{key:?}");
    }

    // 新增面板最小字号守门：主数据 ≥16，次级正文 ≥15，禁止禁用态颜色画正文由实现侧保证。
    let result_fonts = result_window_font_sizes();
    assert!(result_fonts.body >= 16.0, "结果窗口主字号过小：{result_fonts:?}");
    assert!(result_fonts.secondary >= 15.0, "结果窗口次级字号过小：{result_fonts:?}");
    let translation_fonts = translation_window_font_sizes();
    assert!(
        translation_fonts.body >= 16.0,
        "翻译窗口主字号过小：{translation_fonts:?}"
    );
    assert!(
        translation_fonts.secondary >= 15.0,
        "翻译窗口次级字号过小：{translation_fonts:?}"
    );

    // 触发决策应覆盖普通截图选区（隐藏按钮仍可用快捷键）。
    let ctx = OcrTriggerContext {
        enabled: true,
        has_config: true,
        has_selection: true,
        ocr_key: 0x54,
        pressed_key: 0x54,
        ..OcrTriggerContext::default()
    };
    assert_eq!(decide_ocr_trigger(&ctx), OcrTriggerDecision::Trigger);
}

fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{3000}'..='\u{303f}'
        | '\u{3040}'..='\u{30ff}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ac00}'..='\u{d7af}')
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}')
}

#[allow(dead_code)]
fn _unused_imports(_: AtomicBool) {}

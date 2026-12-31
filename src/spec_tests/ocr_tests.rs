// SPDX-License-Identifier: GPL-3.0-only
//! OCR 触发、输入、执行与结果窗口规格测试（OCR-01..13、RES-01..02）。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

use tiny_skia::{Pixmap, PremultipliedColorU8};

use crate::ocr::{
    OCR_IDLE_TIMEOUT, OcrBackend, OcrConfig, OcrError, OcrErrorKind, OcrLine, OcrResultModel, OcrService,
    OcrTriggerContext, OcrTriggerDecision, OcrViewState, OutputEffects, OutputKind, RgbImage, decide_ocr_trigger,
    normalize_lines, place_result_window, planned_output,
};
use crate::settings::{ProviderKind, ToolbarConfig, TranslationSettings};
use crate::translate::{TranslateError, TranslationModel, TranslationResult, TranslationSnapshot};

use super::support_tests::{ocr_line, openai_settings};

fn config() -> OcrConfig {
    OcrConfig {
        dll_path: PathBuf::from("Z:\\missing\\rapidocrlite.dll"),
        det_model: PathBuf::from("Z:\\missing\\det.onnx"),
        rec_model: PathBuf::from("Z:\\missing\\rec.onnx"),
        dictionary: PathBuf::from("Z:\\missing\\dict.txt"),
    }
}

fn one_pixel(rgb: u8) -> RgbImage {
    RgbImage::new(1, 1, vec![rgb, rgb, rgb]).expect("valid 1x1 RGB")
}

fn trigger_ctx() -> OcrTriggerContext {
    OcrTriggerContext {
        enabled: true,
        has_config: true,
        has_selection: true,
        ocr_key: 0x54,
        pressed_key: 0x54,
        ..OcrTriggerContext::default()
    }
}

#[test]
fn ocr_01_explicit_trigger_only_submits_raw_crop() {
    assert_eq!(
        decide_ocr_trigger(&trigger_ctx()),
        OcrTriggerDecision::Trigger,
        "快捷键显式触发应被接受"
    );
    let toolbar = OcrTriggerContext {
        pressed_key: 0,
        via_toolbar: true,
        ..trigger_ctx()
    };
    assert_eq!(
        decide_ocr_trigger(&toolbar),
        OcrTriggerDecision::Trigger,
        "工具栏 OCR 按钮应同效"
    );
    let mut model = OcrResultModel::new();
    let generation = model.begin(one_pixel(10));
    assert_eq!(
        model.state(),
        &OcrViewState::Loading { generation },
        "请求被接受后结果窗口应先显示识别中"
    );
    assert!(!model.is_modal(), "结果窗口必须是非模态自绘窗口");
}

#[test]
fn ocr_02_disabled_empty_selection_or_pin_edit_does_nothing() {
    let disabled = OcrTriggerContext {
        enabled: false,
        ..trigger_ctx()
    };
    let no_selection = OcrTriggerContext {
        has_selection: false,
        ..trigger_ctx()
    };
    let pin_edit = OcrTriggerContext {
        pin_edit: true,
        ..trigger_ctx()
    };
    for ctx in [disabled, no_selection, pin_edit] {
        assert_eq!(decide_ocr_trigger(&ctx), OcrTriggerDecision::Ignore, "{ctx:?}");
    }

    assert!(
        ToolbarConfig::default().ocr_button_visible(),
        "新设计工具栏的 OCR 入口默认可见"
    );
    let loads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&loads);
    let service = OcrService::with_loader(
        Arc::new(move |_| {
            counter.fetch_add(1, Ordering::AcqRel);
            Ok(Box::new(ConstantBackend { text: "unused".into() }))
        }),
        OCR_IDLE_TIMEOUT,
    );
    assert!(!service.is_started(), "未触发 OCR 不应创建 worker/引擎");
    assert_eq!(loads.load(Ordering::Acquire), 0);
}

#[test]
fn ocr_03_text_editing_keeps_shortcut_for_text_input() {
    let ctx = OcrTriggerContext {
        text_editing: true,
        ..trigger_ctx()
    };
    assert_eq!(
        decide_ocr_trigger(&ctx),
        OcrTriggerDecision::ForwardToText,
        "文本输入态必须先把按键交给文本对象"
    );
}

#[test]
fn ocr_04_toolbar_entry_visible_by_default_and_toggleable() {
    let mut cfg = ToolbarConfig::default();
    assert!(cfg.ocr_button_visible(), "默认配置 OCR 槽位应可见");
    assert!(
        cfg.visible(crate::settings::ToolbarSlot::Translate),
        "默认配置翻译槽位应可见"
    );
    let legacy: ToolbarConfig = toml::from_str("hidden = [\"tool.rect\"]").unwrap();
    assert!(legacy.ocr_button_visible(), "旧配置升级后 OCR 槽位默认可见");
    let old_hidden: ToolbarConfig = toml::from_str("ocr_visible = false").unwrap();
    assert!(!old_hidden.ocr_button_visible(), "旧配置显式关闭仍应生效");

    cfg.set_ocr_button_visible(false);
    assert!(!cfg.ocr_button_visible(), "关闭后应隐藏");
    let encoded = toml::to_string(&cfg).unwrap();
    let back: ToolbarConfig = toml::from_str(&encoded).unwrap();
    assert!(!back.ocr_button_visible(), "隐藏状态应可持久化");
    cfg.set_ocr_button_visible(true);
    assert!(cfg.ocr_button_visible(), "重新开启后应显示");

    // 隐藏按钮不等于禁用快捷键。
    let shortcut = OcrTriggerContext {
        via_toolbar: false,
        ..trigger_ctx()
    };
    assert_eq!(decide_ocr_trigger(&shortcut), OcrTriggerDecision::Trigger);
}

#[test]
fn ocr_05_input_is_original_crop_without_annotations() {
    let mut pixmap = Pixmap::new(4, 3).expect("pixmap");
    for y in 0..3u32 {
        for x in 0..4u32 {
            let r = (x * 10) as u8;
            let g = (y * 20) as u8;
            let b = (x + y) as u8;
            pixmap.pixels_mut()[(y * 4 + x) as usize] = PremultipliedColorU8::from_rgba(r, g, b, 255).expect("pixel");
        }
    }
    let cropped = RgbImage::from_pixmap_region(&pixmap, 1, 1, 2, 1).expect("crop");
    assert_eq!((cropped.width(), cropped.height()), (2, 1));
    assert_eq!(
        cropped.rgb(),
        &[10, 20, 2, 20, 20, 3],
        "只做 RGBA→RGB，不得缩放、锐化、二值化或包含标注"
    );
    assert!(
        RgbImage::from_pixmap_region(&pixmap, 3, 2, 2, 1).is_err(),
        "越界裁剪应返回 InvalidImage"
    );
}

struct ConstantBackend {
    text: String,
}

impl OcrBackend for ConstantBackend {
    fn recognize(&self, _image: &RgbImage) -> Result<Vec<OcrLine>, OcrError> {
        Ok(vec![ocr_line(&self.text, 0, 0)])
    }
}

#[derive(Default)]
struct SerialStats {
    loads: usize,
    calls: usize,
    active: usize,
    max_active: usize,
}

struct BlockingBackend {
    stats: Arc<Mutex<SerialStats>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
    started: Arc<Mutex<Option<mpsc::Sender<()>>>>,
}

impl OcrBackend for BlockingBackend {
    fn recognize(&self, _image: &RgbImage) -> Result<Vec<OcrLine>, OcrError> {
        let call = {
            let mut stats = self.stats.lock().unwrap();
            stats.calls += 1;
            stats.active += 1;
            stats.max_active = stats.max_active.max(stats.active);
            stats.calls
        };
        if call == 1 {
            if let Some(tx) = self.started.lock().unwrap().take() {
                let _ = tx.send(());
            }
            let (lock, cv) = &*self.gate;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = cv.wait(released).unwrap();
            }
        }
        self.stats.lock().unwrap().active -= 1;
        Ok(vec![ocr_line(&format!("result-{call}"), 0, 0)])
    }
}

#[test]
fn ocr_06_global_single_serial_task_and_latest_generation_wins() {
    let stats = Arc::new(Mutex::new(SerialStats::default()));
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let (started_tx, started_rx) = mpsc::channel();
    let started = Arc::new(Mutex::new(Some(started_tx)));
    let loader_stats = Arc::clone(&stats);
    let loader_gate = Arc::clone(&gate);
    let loader_started = Arc::clone(&started);
    let service = OcrService::with_loader(
        Arc::new(move |_| {
            loader_stats.lock().unwrap().loads += 1;
            Ok(Box::new(BlockingBackend {
                stats: Arc::clone(&loader_stats),
                gate: Arc::clone(&loader_gate),
                started: Arc::clone(&loader_started),
            }))
        }),
        OCR_IDLE_TIMEOUT,
    );

    let first = service
        .submit(config(), one_pixel(1))
        .expect("first submit should be accepted");
    started_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("first task started");
    let second = service
        .submit(config(), one_pixel(2))
        .expect("second submit should be accepted");
    assert!(second.try_recv().is_err(), "第一个任务未完成时第二个任务不得提前完成");
    {
        let stats = stats.lock().unwrap();
        assert_eq!(stats.max_active, 1, "同一时刻最多一个 OCR 任务");
        assert_eq!(stats.calls, 1);
    }
    {
        let (lock, cv) = &*gate;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    let first_result = first.recv_timeout(Duration::from_secs(1)).expect("first done");
    let second_result = second.recv_timeout(Duration::from_secs(1)).expect("second done");
    assert_eq!(first_result.unwrap()[0].text, "result-1");
    assert_eq!(second_result.unwrap()[0].text, "result-2");
    assert_eq!(stats.lock().unwrap().max_active, 1, "串行执行且不丢失第二个结果");

    let mut model = OcrResultModel::new();
    let g1 = model.begin(one_pixel(1));
    let g2 = model.begin(one_pixel(2));
    assert!(g2 > g1);
    assert!(
        !model.complete(g1, Ok(vec![ocr_line("stale", 0, 0)])),
        "旧代号结果必须丢弃"
    );
    assert_eq!(model.state(), &OcrViewState::Loading { generation: g2 });
    assert!(model.complete(g2, Ok(vec![ocr_line("latest", 0, 0)])));
    assert_eq!(model.source_text(), Some("latest"));
}

#[test]
fn ocr_07_closing_result_window_discards_late_result_and_can_reopen() {
    let mut model = OcrResultModel::new();
    let image = one_pixel(7);
    let first = model.begin(image.clone());
    model.close();
    assert_eq!(model.state(), &OcrViewState::Hidden);
    assert!(
        !model.complete(first, Ok(vec![ocr_line("late", 0, 0)])),
        "关闭后结果不得重新打开"
    );
    assert_eq!(model.state(), &OcrViewState::Hidden);

    let next = model.begin(image);
    assert!(next > first);
    assert!(model.complete(next, Ok(vec![ocr_line("fresh", 0, 0)])));
    assert_eq!(model.source_text(), Some("fresh"));
}

#[test]
fn ocr_08_missing_component_retains_crop_for_retry_without_dll_load() {
    assert!(
        OcrErrorKind::ComponentMissing.needs_settings(),
        "缺失组件需提供打开设置"
    );
    assert!(
        OcrErrorKind::ComponentDamaged.needs_settings(),
        "损坏组件需提供打开设置"
    );
    assert!(!OcrErrorKind::InitFailed.needs_settings());

    let mut model = OcrResultModel::new();
    let image = one_pixel(9);
    let first = model.begin(image.clone());
    assert!(model.complete(first, Err(OcrError::Dll("missing dll".into()))));
    assert!(matches!(
        model.state(),
        OcrViewState::Error {
            kind: OcrErrorKind::ComponentDamaged,
            ..
        }
    ));
    let (retry, same_image) = model.begin_retry().expect("应支持同一裁剪重试");
    assert_eq!(same_image, image, "重试必须使用内存中同一裁剪");
    assert_eq!(model.state(), &OcrViewState::Loading { generation: retry });
    assert!(model.complete(retry, Ok(vec![ocr_line("recovered", 0, 0)])));
    assert_eq!(model.source_text(), Some("recovered"));
}

#[test]
fn ocr_09_all_engine_errors_map_to_result_window_states() {
    let table = [
        (OcrError::Dll("missing".into()), OcrErrorKind::ComponentDamaged),
        (OcrError::ModelNotFound("det".into()), OcrErrorKind::ComponentIncomplete),
        (OcrError::Create("init".into()), OcrErrorKind::InitFailed),
        (OcrError::Recognize("failed".into()), OcrErrorKind::RecognizeFailed),
        (OcrError::InvalidImage("bad".into()), OcrErrorKind::InvalidImage),
        (OcrError::WorkerClosed, OcrErrorKind::ServiceUnavailable),
    ];
    for (error, expected) in table {
        assert_eq!(OcrErrorKind::of(&error), expected, "{error:?}");
    }
    assert!(OcrErrorKind::ComponentIncomplete.needs_settings());
    assert!(!OcrErrorKind::RecognizeFailed.needs_settings());
    assert!(!OcrErrorKind::ServiceUnavailable.needs_settings());

    let mut model = OcrResultModel::new();
    let image = one_pixel(3);
    let generation = model.begin(image);
    assert!(model.complete(generation, Err(OcrError::Recognize("failure".into()))));
    assert!(matches!(
        model.state(),
        OcrViewState::Error {
            kind: OcrErrorKind::RecognizeFailed,
            ..
        }
    ));
    assert!(model.begin_retry().is_some());
}

#[test]
fn ocr_10_empty_result_is_not_error_and_cannot_translate() {
    let mut model = OcrResultModel::new();
    let image = one_pixel(4);
    let g1 = model.begin(image.clone());
    assert!(model.complete(g1, Ok(vec![ocr_line("   ", 0, 0), ocr_line("", 0, 10)])));
    assert!(matches!(model.state(), OcrViewState::Empty { generation } if *generation == g1));
    assert_eq!(model.source_text(), None);
    assert!(!model.translate_enabled(true), "空结果不得启用翻译");

    let g2 = model.begin(image);
    assert!(model.complete(g2, Ok(Vec::new())));
    assert!(matches!(model.state(), OcrViewState::Empty { generation } if *generation == g2));
    assert!(!model.translate_enabled(true));
}

#[test]
fn ocr_11_idle_timeout_is_sixty_seconds() {
    assert_eq!(OCR_IDLE_TIMEOUT, Duration::from_secs(60));
    assert_eq!(OcrService::new().idle_timeout(), Duration::from_secs(60));
    // 释放后按需重载的完整行为由 ocr::worker::tests::
    // worker_loads_lazily_serializes_releases_and_remains_reusable 覆盖。
}

#[test]
fn ocr_12_startup_and_idle_do_not_load_ocr() {
    let loads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&loads);
    let service = OcrService::with_loader(
        Arc::new(move |_| {
            counter.fetch_add(1, Ordering::AcqRel);
            Ok(Box::new(ConstantBackend { text: "lazy".into() }))
        }),
        OCR_IDLE_TIMEOUT,
    );
    assert_eq!(loads.load(Ordering::Acquire), 0, "构造服务不得加载引擎");
    assert!(!service.is_started(), "启动/待机不得创建 OCR 线程");
    assert_eq!(loads.load(Ordering::Acquire), 0);
}

#[test]
fn res_01_source_text_is_normalized_without_auto_send() {
    let mut lines = vec![
        ocr_line("World", 0, 30),
        ocr_line("   ", 0, 20),
        ocr_line("  Hello  ", 0, 10),
    ];
    lines.sort_by_key(|line| (line.bbox.y, line.bbox.x));
    assert_eq!(normalize_lines(&lines), "Hello\nWorld");
    assert_eq!(normalize_lines(&[ocr_line("  only  ", 0, 0)]), "only");
    assert_eq!(normalize_lines(&[]), "");

    let translation = TranslationModel::new();
    assert!(!translation.is_open(), "识别完成不得自动翻译");
    let mut model = OcrResultModel::new();
    let generation = model.begin(one_pixel(1));
    assert!(model.complete(generation, Ok(lines)));
    assert_eq!(model.source_text(), Some("Hello\nWorld"));
    assert!(!model.translate_enabled(false), "翻译开关关闭时按钮禁用");
}

#[test]
fn res_02_single_result_window_lifecycle_and_non_modal_placement() {
    let mut model = OcrResultModel::new();
    assert!(!model.is_modal(), "不得使用系统模态 MessageBox 充当结果窗口");
    let image = one_pixel(5);
    let g1 = model.begin(image.clone());
    let g2 = model.begin(image);
    assert!(g2 > g1, "再次触发复用单实例并递增代号");
    assert_eq!(model.state(), &OcrViewState::Loading { generation: g2 });
    assert!(!model.complete(g1, Ok(vec![ocr_line("old", 0, 0)])), "旧 OCR 结果作废");
    assert!(model.complete(g2, Ok(vec![ocr_line("new", 0, 0)])));

    let settings: TranslationSettings = openai_settings();
    let mut translation = TranslationModel::new();
    let (tg, snapshot) = translation
        .start("new".into(), &settings, true)
        .expect("start translation");
    assert_eq!(snapshot.source_text, "new");
    translation.invalidate();
    assert!(!translation.is_open(), "新 OCR 使旧翻译窗口关闭或重置");
    assert!(
        !translation.complete(
            tg,
            Ok(TranslationResult {
                text: "旧译文".into()
            })
        ),
        "旧译文绝不能写回新内容"
    );

    assert_eq!(
        place_result_window((100, 100), (0, 0, 1920, 1040), (200, 100)),
        (100, 100),
        "工作区内应保持锚点"
    );
    let clamped = place_result_window((1900, 1000), (0, 0, 1920, 1040), (200, 100));
    assert!(clamped.0 >= 0 && clamped.0 + 200 <= 1920, "{clamped:?}");
    assert!(clamped.1 >= 0 && clamped.1 + 100 <= 1040, "{clamped:?}");
    assert_eq!(place_result_window((-20, -10), (0, 0, 1920, 1040), (200, 100)), (0, 0));
}

// 便于编译期确认未使用导入不会掩盖规格引用。
#[allow(dead_code)]
fn _effects_are_covered_in_regression(kind: OutputKind, enabled: bool) -> OutputEffects {
    planned_output(kind, enabled)
}

#[allow(dead_code)]
fn _unused_provider_and_error_types(_p: ProviderKind, _e: TranslateError, _s: TranslationSnapshot) {}

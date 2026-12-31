// SPDX-License-Identifier: GPL-3.0-only
//! OCR 引擎生命周期与单次识别（ADR 0069 / OCR-P1）。
//!
//! `OcrEngine::load` 才加载 DLL 与模型；`Drop` 先 `rpocr_destroy` 再释放 DLL。
//! 默认单线程调用方负责串行化识别（同一时刻只允许一个 OCR 任务）。

use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::ptr;

use super::error::OcrError;
use super::ffi::{
    OPTIONS_SIZE, RPOCR_BACKEND_CPU, RPOCR_MODEL_PPOCR, RapidOcrLib, RpocrImage, RpocrOcr, RpocrOptions, RpocrResult,
    path_cstring,
};
use super::image::RgbImage;

/// 默认推理线程上限（任务书要求不超过 2）。
pub const MAX_INFERENCE_THREADS: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrConfig {
    pub dll_path: PathBuf,
    pub det_model: PathBuf,
    pub rec_model: PathBuf,
    pub dictionary: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OcrRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    pub text: String,
    pub confidence: f32,
    pub bbox: OcrRect,
}

pub struct OcrEngine {
    lib: RapidOcrLib,
    handle: *mut RpocrOcr,
}

impl OcrEngine {
    /// 校验组件文件、加载 DLL 并创建引擎。
    pub fn load(config: &OcrConfig) -> Result<Self, OcrError> {
        if !config.dll_path.is_file() {
            return Err(OcrError::Dll(format!("OCR DLL 不存在：{}", config.dll_path.display())));
        }
        check_model("检测模型", &config.det_model)?;
        check_model("识别模型", &config.rec_model)?;
        check_model("字典", &config.dictionary)?;

        ensure_sdk_thread_budget();
        let lib = RapidOcrLib::load(&config.dll_path).map_err(OcrError::Dll)?;
        let det = path_cstring(&config.det_model).map_err(OcrError::InvalidConfig)?;
        let rec = path_cstring(&config.rec_model).map_err(OcrError::InvalidConfig)?;
        let dict = path_cstring(&config.dictionary).map_err(OcrError::InvalidConfig)?;

        let mut options = RpocrOptions::default();
        lib.init_options(&mut options);
        if options.struct_size as usize != OPTIONS_SIZE {
            return Err(OcrError::InvalidConfig(format!(
                "rpocr_options 结构体大小不匹配：{}（期望 {OPTIONS_SIZE}）",
                options.struct_size
            )));
        }
        enforce_limits(&mut options);

        let handle = lib.create(&det, &rec, &dict, &options);
        if handle.is_null() {
            let detail = lib.last_error();
            let detail = if detail.is_empty() {
                "rpocr_create 返回空句柄".to_string()
            } else {
                detail
            };
            return Err(OcrError::Create(detail));
        }
        Ok(Self { lib, handle })
    }

    /// 对单张 RGB 图像执行检测 + 识别，返回按阅读顺序（上→下、左→右）排序的行。
    pub fn recognize(&self, image: &RgbImage) -> Result<Vec<OcrLine>, OcrError> {
        let width = i32::try_from(image.width()).map_err(|_| OcrError::InvalidImage("图像宽度超出引擎范围".into()))?;
        let height =
            i32::try_from(image.height()).map_err(|_| OcrError::InvalidImage("图像高度超出引擎范围".into()))?;
        let raw_image = RpocrImage {
            width,
            height,
            rgb: image.rgb().as_ptr(),
        };
        let mut raw = self
            .lib
            .recognize(self.handle, &raw_image)
            .map_err(OcrError::Recognize)?;
        let lines = unsafe { extract_lines(&raw) };
        self.lib.free_result(&mut raw);

        let mut lines = lines?;
        lines.sort_by_key(|line| (line.bbox.y, line.bbox.x));
        Ok(lines)
    }
}

impl Drop for OcrEngine {
    fn drop(&mut self) {
        self.lib.destroy(self.handle);
    }
}

fn check_model(label: &str, path: &Path) -> Result<(), OcrError> {
    if path.is_file() {
        Ok(())
    } else {
        Err(OcrError::ModelNotFound(format!(
            "OCR {label}不存在：{}",
            path.display()
        )))
    }
}

/// 强制纯 CPU、最多 2 推理线程，并关闭 lite / 方向分类可选路径。
fn enforce_limits(options: &mut RpocrOptions) {
    options.backend = RPOCR_BACKEND_CPU;
    options.rec_parallelism = MAX_INFERENCE_THREADS;
    options.hybrid_graph_parallelism = 1;
    options.det_batch_size = 1;
    options.batch_preprocess_parallelism = 1;
    options.image_batch_parallelism = 1;
    options.use_cls = 0;
    options.model_type = RPOCR_MODEL_PPOCR;
    options.cls_model = ptr::null();
}

/// SDK 内部常驻 SIMD 线程池默认取 `min(16, CPU 核数)`，C options 无法控制；
/// 在首次加载 DLL 前用 SDK 约定的环境变量设默认上限，用户显式配置时尊重用户。
fn ensure_sdk_thread_budget() {
    let configured = std::env::var("PPOCR_BENCH_THREADS")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|n| (1..=1024).contains(n));
    if configured.is_some() {
        return;
    }
    // SAFETY: 只在首次加载 OCR DLL 前调用；RapidOCRLite 的线程池在首次识别时
    // 才读取该变量。这里写入进程环境，且仅当用户未提供有效配置。
    unsafe {
        std::env::set_var("PPOCR_BENCH_THREADS", MAX_INFERENCE_THREADS.to_string());
    }
}

unsafe fn extract_lines(result: &RpocrResult) -> Result<Vec<OcrLine>, OcrError> {
    if result.count == 0 {
        return Ok(Vec::new());
    }
    if result.items.is_null() {
        return Err(OcrError::Recognize("结果项指针为空".into()));
    }
    let items = unsafe { std::slice::from_raw_parts(result.items, result.count) };
    let mut lines = Vec::with_capacity(items.len());
    for item in items {
        let text = if item.text.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(item.text) }.to_string_lossy().into_owned()
        };
        lines.push(OcrLine {
            text,
            confidence: item.confidence,
            bbox: OcrRect {
                x: item.bbox_x,
                y: item.bbox_y,
                width: item.bbox_w,
                height: item.bbox_h,
            },
        });
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_force_cpu_two_threads_and_ppocr() {
        let mut options = RpocrOptions {
            backend: 2,
            rec_parallelism: 12,
            det_batch_size: 4,
            batch_preprocess_parallelism: 4,
            image_batch_parallelism: 4,
            use_cls: 1,
            model_type: 0,
            ..RpocrOptions::default()
        };
        enforce_limits(&mut options);
        assert_eq!(options.backend, RPOCR_BACKEND_CPU);
        assert_eq!(options.rec_parallelism, 2);
        assert_eq!(options.det_batch_size, 1);
        assert_eq!(options.batch_preprocess_parallelism, 1);
        assert_eq!(options.image_batch_parallelism, 1);
        assert_eq!(options.use_cls, 0);
        assert_eq!(options.model_type, RPOCR_MODEL_PPOCR);
        assert!(options.cls_model.is_null());
    }

    #[test]
    fn ocr_13_engine_limits_default_and_respect_user_thread_budget() {
        // 选项强制纯 CPU、2 线程与 PPOCR（OCR-13 第一半）。
        let mut options = RpocrOptions {
            backend: 2,
            rec_parallelism: 12,
            det_batch_size: 4,
            batch_preprocess_parallelism: 4,
            image_batch_parallelism: 4,
            use_cls: 1,
            model_type: 0,
            ..RpocrOptions::default()
        };
        enforce_limits(&mut options);
        assert_eq!(options.backend, RPOCR_BACKEND_CPU);
        assert_eq!(options.rec_parallelism, 2);
        assert_eq!(options.det_batch_size, 1);
        assert_eq!(options.batch_preprocess_parallelism, 1);
        assert_eq!(options.image_batch_parallelism, 1);
        assert_eq!(options.use_cls, 0);
        assert_eq!(options.model_type, RPOCR_MODEL_PPOCR);
        assert!(options.cls_model.is_null());

        // 环境未提供有效 PPOCR_BENCH_THREADS 时设置 2；用户合法值（4）不得覆盖（OCR-13 第二半）。
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let previous = std::env::var_os("PPOCR_BENCH_THREADS");
        // SAFETY: 测试用互斥锁串行化该进程环境变量，结束后恢复原值。
        unsafe {
            std::env::remove_var("PPOCR_BENCH_THREADS");
        }
        ensure_sdk_thread_budget();
        assert_eq!(std::env::var("PPOCR_BENCH_THREADS").as_deref(), Ok("2"));
        unsafe {
            std::env::set_var("PPOCR_BENCH_THREADS", "4");
        }
        ensure_sdk_thread_budget();
        assert_eq!(
            std::env::var("PPOCR_BENCH_THREADS").as_deref(),
            Ok("4"),
            "用户显式合法配置不得覆盖"
        );
        unsafe {
            std::env::set_var("PPOCR_BENCH_THREADS", "0");
        }
        ensure_sdk_thread_budget();
        assert_eq!(
            std::env::var("PPOCR_BENCH_THREADS").as_deref(),
            Ok("2"),
            "无效值应回落默认 2"
        );
        match previous {
            Some(value) => unsafe { std::env::set_var("PPOCR_BENCH_THREADS", value) },
            None => unsafe { std::env::remove_var("PPOCR_BENCH_THREADS") },
        }
    }

    #[cfg(windows)]
    #[test]
    fn missing_dll_is_reported_before_loading() {
        let cfg = OcrConfig {
            dll_path: PathBuf::from("Z:\\missing\\rapidocrlite.dll"),
            det_model: PathBuf::from("det.onnx"),
            rec_model: PathBuf::from("rec.onnx"),
            dictionary: PathBuf::from("dict.txt"),
        };
        assert!(matches!(OcrEngine::load(&cfg), Err(OcrError::Dll(_))));
    }

    #[test]
    fn missing_model_is_reported_without_loading_dll() {
        let dir = std::env::temp_dir().join("airsnip-ocr-test-dummy");
        let _ = std::fs::create_dir_all(&dir);
        let dummy_dll = dir.join("dummy.dll");
        let _ = std::fs::write(&dummy_dll, b"not a dll");
        let cfg = OcrConfig {
            dll_path: dummy_dll,
            det_model: dir.join("missing-det.onnx"),
            rec_model: dir.join("missing-rec.onnx"),
            dictionary: dir.join("missing-dict.txt"),
        };
        assert!(matches!(OcrEngine::load(&cfg), Err(OcrError::ModelNotFound(_))));
    }

    fn env_path(name: &str) -> Option<PathBuf> {
        std::env::var_os(name).map(PathBuf::from)
    }

    /// 真实 SDK + PP-OCRv6 tiny 模型的端到端验证；默认忽略，需显式提供环境变量：
    /// `AIRSNIP_OCR_DLL` / `AIRSNIP_OCR_DET` / `AIRSNIP_OCR_REC` / `AIRSNIP_OCR_DICT` /
    /// `AIRSNIP_OCR_TEST_PPM`（P6 格式测试图）。
    #[test]
    #[ignore = "需要 RapidOCRLite DLL、PP-OCRv6 模型和 PPM 测试图"]
    fn real_engine_recognizes_ppm_fixture() {
        let cfg = OcrConfig {
            dll_path: env_path("AIRSNIP_OCR_DLL").expect("AIRSNIP_OCR_DLL"),
            det_model: env_path("AIRSNIP_OCR_DET").expect("AIRSNIP_OCR_DET"),
            rec_model: env_path("AIRSNIP_OCR_REC").expect("AIRSNIP_OCR_REC"),
            dictionary: env_path("AIRSNIP_OCR_DICT").expect("AIRSNIP_OCR_DICT"),
        };
        let ppm_path = env_path("AIRSNIP_OCR_TEST_PPM").expect("AIRSNIP_OCR_TEST_PPM");
        let image = parse_ppm(&std::fs::read(&ppm_path).expect("read PPM fixture"));

        let engine = OcrEngine::load(&cfg).expect("load real OCR engine");
        let lines = engine.recognize(&image).expect("recognize fixture");
        assert!(!lines.is_empty(), "expected at least one OCR line");
        let joined = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ");
        println!("fixture OCR output: {joined}");
        let normalized = joined
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_uppercase();
        assert_eq!(normalized, "AIRSNIP OCR TEST 123", "unexpected text: {joined}");
        assert!(lines.iter().any(|l| l.confidence > 0.5), "{lines:?}");
        assert!(lines.iter().all(|l| l.bbox.width > 0 && l.bbox.height > 0));
        if let Ok(ms) = std::env::var("AIRSNIP_OCR_TEST_HOLD_MS") {
            let ms = ms.parse().unwrap_or(0);
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }

    fn parse_ppm(data: &[u8]) -> RgbImage {
        fn token<'a>(data: &'a [u8], pos: &mut usize) -> &'a [u8] {
            while *pos < data.len() && data[*pos].is_ascii_whitespace() {
                *pos += 1;
            }
            let start = *pos;
            while *pos < data.len() && !data[*pos].is_ascii_whitespace() {
                *pos += 1;
            }
            &data[start..*pos]
        }
        let mut pos = 0;
        assert_eq!(token(data, &mut pos), b"P6");
        let w: u32 = std::str::from_utf8(token(data, &mut pos)).unwrap().parse().unwrap();
        let h: u32 = std::str::from_utf8(token(data, &mut pos)).unwrap().parse().unwrap();
        assert_eq!(token(data, &mut pos), b"255");
        pos += 1; // 头部与像素之间的单个空白字节
        RgbImage::new(w, h, data[pos..].to_vec()).expect("PPM pixel data")
    }
}

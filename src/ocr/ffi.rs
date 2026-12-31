// SPDX-License-Identifier: GPL-3.0-only
//! RapidOCRLite 动态加载与 C ABI 定义（ADR 0069 / OCR-P1）。
//!
//! 只依赖官方 `rapidocrlite.h` 的稳定 C ABI；DLL 在首次创建引擎时加载，
//! 不静态链接、不在进程启动时加载。

use std::ffi::{CStr, CString, c_char, c_int};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PCSTR, PCWSTR};

/// `RPOCR_BACKEND_CPU`：无独显环境固定走 CPU。
pub const RPOCR_BACKEND_CPU: c_int = 0;
/// `RPOCR_MODEL_PPOCR`：只允许 Apache-2.0 的 PP-OCRv6 模型，禁止 lite。
pub const RPOCR_MODEL_PPOCR: c_int = 1;
/// 当前头文件 `sizeof(rpocr_options)`（5.0.0a18 实测）。
pub const OPTIONS_SIZE: usize = 168;

#[repr(C)]
pub struct RpocrOcr {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RpocrOptions {
    pub struct_size: c_int,
    pub backend: c_int,
    pub det_threshold: f32,
    pub det_box_threshold: f32,
    pub det_unclip_ratio: f32,
    pub det_limit_side_len: c_int,
    pub rec_height: c_int,
    pub rec_max_width: c_int,
    pub rec_batch_size: c_int,
    pub rec_batch_width_bucket: c_int,
    pub rec_parallelism: c_int,
    pub hybrid_graph_parallelism: c_int,
    pub det_batch_size: c_int,
    pub batch_preprocess_parallelism: c_int,
    pub image_batch_parallelism: c_int,
    pub det_limit_type: c_int,
    pub det_mean: [f32; 3],
    pub det_std: [f32; 3],
    pub rec_mean: [f32; 3],
    pub rec_std: [f32; 3],
    pub det_use_dilation: c_int,
    pub det_max_candidates: c_int,
    pub vulkan_device_index: c_int,
    pub rec_fast_mode: c_int,
    pub model_type: c_int,
    pub use_cls: c_int,
    pub cls_thresh: f32,
    pub cls_batch_size: c_int,
    pub cls_height: c_int,
    pub cls_width: c_int,
    pub cls_crop_long_lines: c_int,
    pub cls_model: *const c_char,
}

impl Default for RpocrOptions {
    fn default() -> Self {
        // 指针字段用空指针，其余数值字段由 rpocr_options_init_ex 填充默认值。
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RpocrImage {
    pub width: c_int,
    pub height: c_int,
    pub rgb: *const u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RpocrPoint {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
pub struct RpocrTextBox {
    pub text: *mut c_char,
    pub confidence: f32,
    pub bbox_x: c_int,
    pub bbox_y: c_int,
    pub bbox_w: c_int,
    pub bbox_h: c_int,
    pub r#box: [RpocrPoint; 4],
}

#[repr(C)]
pub struct RpocrResult {
    pub items: *mut RpocrTextBox,
    pub count: usize,
}

impl Default for RpocrResult {
    fn default() -> Self {
        Self {
            items: ptr::null_mut(),
            count: 0,
        }
    }
}

type OptionsInitExFn = unsafe extern "C" fn(*mut RpocrOptions, usize);
type CreateFn = unsafe extern "C" fn(*const c_char, *const c_char, *const c_char, *const RpocrOptions) -> *mut RpocrOcr;
type DestroyFn = unsafe extern "C" fn(*mut RpocrOcr);
type RecognizeFn = unsafe extern "C" fn(*mut RpocrOcr, *const RpocrImage, *mut RpocrResult) -> c_int;
type ResultFreeFn = unsafe extern "C" fn(*mut RpocrResult);
type LastErrorFn = unsafe extern "C" fn() -> *const c_char;

/// 已加载的 RapidOCRLite DLL 及所需符号。
pub struct RapidOcrLib {
    module: HMODULE,
    options_init_ex: OptionsInitExFn,
    create: CreateFn,
    destroy: DestroyFn,
    recognize: RecognizeFn,
    result_free: ResultFreeFn,
    last_error: LastErrorFn,
}

impl RapidOcrLib {
    /// 从指定路径加载 DLL。只解析 Phase 1 必需的 6 个符号。
    pub fn load(dll: &Path) -> Result<Self, String> {
        if !dll.is_file() {
            return Err(format!("OCR DLL 不存在：{}", dll.display()));
        }
        let wide: Vec<u16> = dll.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let module = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.map_err(|e| format!("加载 OCR DLL 失败：{e}"))?;

        let resolved = (|| -> Result<Self, String> {
            unsafe {
                Ok(Self {
                    module,
                    options_init_ex: symbol(module, b"rpocr_options_init_ex\0")?,
                    create: symbol(module, b"rpocr_create\0")?,
                    destroy: symbol(module, b"rpocr_destroy\0")?,
                    recognize: symbol(module, b"rpocr_recognize\0")?,
                    result_free: symbol(module, b"rpocr_result_free\0")?,
                    last_error: symbol(module, b"rpocr_last_error\0")?,
                })
            }
        })();
        if resolved.is_err() {
            unsafe {
                let _ = FreeLibrary(module);
            }
        }
        resolved
    }

    pub fn init_options(&self, options: &mut RpocrOptions) {
        unsafe { (self.options_init_ex)(options, std::mem::size_of::<RpocrOptions>()) };
    }

    /// 调用 `rpocr_create`；失败返回空指针，原因通过 `last_error` 读取。
    pub fn create(
        &self,
        det_model: &CStr,
        rec_model: &CStr,
        dictionary: &CStr,
        options: &RpocrOptions,
    ) -> *mut RpocrOcr {
        unsafe { (self.create)(det_model.as_ptr(), rec_model.as_ptr(), dictionary.as_ptr(), options) }
    }

    pub fn recognize(&self, handle: *mut RpocrOcr, image: &RpocrImage) -> Result<RpocrResult, String> {
        let mut result = RpocrResult::default();
        let code = unsafe { (self.recognize)(handle, image, &mut result) };
        if code == 0 {
            Ok(result)
        } else {
            Err(format!("rpocr_recognize 失败（错误码 {code}）：{}", self.last_error()))
        }
    }

    pub fn free_result(&self, result: &mut RpocrResult) {
        unsafe { (self.result_free)(result) };
    }

    pub fn destroy(&self, handle: *mut RpocrOcr) {
        if !handle.is_null() {
            unsafe { (self.destroy)(handle) };
        }
    }

    pub fn last_error(&self) -> String {
        let ptr = unsafe { (self.last_error)() };
        if ptr.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
    }
}

impl Drop for RapidOcrLib {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.module);
        }
    }
}

unsafe fn symbol<T: Copy>(module: HMODULE, name: &'static [u8]) -> Result<T, String> {
    let raw = unsafe { GetProcAddress(module, PCSTR::from_raw(name.as_ptr())) }
        .ok_or_else(|| format!("OCR DLL 缺少符号：{}", String::from_utf8_lossy(&name[..name.len() - 1])))?;
    Ok(unsafe { std::mem::transmute_copy(&raw) })
}

/// 将路径转为 C ABI 需要的 UTF-8 C 字符串。
pub fn path_cstring(path: &Path) -> Result<CString, String> {
    let text = path
        .to_str()
        .ok_or_else(|| format!("OCR 路径不是有效 UTF-8：{}", path.display()))?;
    CString::new(text).map_err(|_| format!("OCR 路径包含 NUL：{}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn options_layout_matches_a18_header() {
        assert_eq!(size_of::<RpocrOptions>(), OPTIONS_SIZE);
        assert_eq!(offset_of!(RpocrOptions, model_type), 128);
        assert_eq!(offset_of!(RpocrOptions, use_cls), 132);
        assert_eq!(offset_of!(RpocrOptions, cls_model), 160);
    }

    #[test]
    fn load_missing_dll_reports_path() {
        let err = RapidOcrLib::load(Path::new("Z:\\definitely-missing\\rapidocrlite.dll"))
            .err()
            .expect("missing DLL must fail");
        assert!(err.contains("OCR DLL"), "{err}");
    }

    #[test]
    fn dll_without_required_symbols_is_rejected() {
        let root = std::env::var_os("SystemRoot").expect("SystemRoot");
        let dll = Path::new(&root).join("System32").join("kernel32.dll");
        let err = RapidOcrLib::load(&dll)
            .err()
            .expect("system DLL has no RapidOCR symbols");
        assert!(err.contains("缺少符号"), "{err}");
    }
}

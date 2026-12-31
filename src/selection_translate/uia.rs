// SPDX-License-Identifier: GPL-3.0-only
//! UI Automation 选区读取（ADR 0074）：只在后台 worker 线程内创建 / 使用 COM 对象。
//!
//! 使用 `CUIAutomation8` 并设置 200ms 连接 / 事务超时，目标无响应时不会卡住主线程或鼠标钩子。
//! 查找顺序：焦点元素及其祖先链 → 鼠标松开点元素及其祖先链 → 窗口根元素 → （疑似选区手势时）
//! 窗口后代中带 TextPattern 的元素。密码控件命中即整体拒绝。

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HWND, POINT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation, IUIAutomation2};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::{Interface, PWSTR};

use super::positioning::RectPx;
use super::uia_tree::{self, ChainResult};
use super::worker::DetectData;

const UIA_TIMEOUT_MS: u32 = 200;
/// 后代元素扫描的总时间上限（ms），避免大页面 / 复杂树拖慢按钮出现。
const DEEP_SCAN_BUDGET_MS: u64 = 320;

pub struct Uia {
    automation: IUIAutomation,
}

impl Uia {
    pub fn new() -> Option<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let uia: IUIAutomation2 = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.ok()?;
        unsafe {
            let _ = uia.SetConnectionTimeout(UIA_TIMEOUT_MS);
            let _ = uia.SetTransactionTimeout(UIA_TIMEOUT_MS);
        }
        Some(Self {
            automation: uia.cast().ok()?,
        })
    }

    fn process_name(hwnd: HWND) -> Option<String> {
        let mut pid = 0u32;
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let res = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
            let _ = CloseHandle(handle);
            res.ok()?;
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let name = path.rsplit(['\\', '/']).next()?.to_ascii_lowercase();
            Some(name)
        }
    }

    fn found(point: (i32, i32), text: String, rect: Option<RectPx>) -> DetectData {
        DetectData {
            text: Some(text),
            rect,
            point,
            eligible: true,
        }
    }

    /// 读取当前前台应用的选中文本与选区矩形。
    ///
    /// `deep` 为 true 表示本次是拖选 / 双击 / 键盘选区等「疑似选区手势」，UIA 首轮查不到时
    /// 才做窗口后代扫描；普通单击不做重扫描，保持常驻开销接近零。
    pub fn detect(
        &self,
        point: (i32, i32),
        excluded: &crate::settings::SelectionTranslateSettings,
        deep: bool,
    ) -> DetectData {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() || uia_tree::own_process(fg) {
            return DetectData::none(point, false);
        }
        if let Some(name) = Self::process_name(fg)
            && excluded.is_excluded_process(&name)
        {
            return DetectData::none(point, false);
        }
        let focused = unsafe { self.automation.GetFocusedElement() }.ok();
        let point_el = unsafe { self.automation.ElementFromPoint(POINT { x: point.0, y: point.1 }) }.ok();
        let root = unsafe { self.automation.ElementFromHandle(fg) }.ok();
        let walker = unsafe { self.automation.RawViewWalker() }.ok();

        for el in [focused.as_ref(), point_el.as_ref()].into_iter().flatten() {
            match uia_tree::probe_chain(el, walker.as_ref()) {
                ChainResult::Found(text, rect) => return Self::found(point, text, rect),
                ChainResult::Password => return DetectData::none(point, false),
                ChainResult::None => {}
            }
        }
        if let Some(root) = root.as_ref() {
            match uia_tree::probe_chain(root, walker.as_ref()) {
                ChainResult::Found(text, rect) => return Self::found(point, text, rect),
                ChainResult::Password => return DetectData::none(point, false),
                ChainResult::None => {}
            }
            if deep {
                let deadline = Instant::now() + Duration::from_millis(DEEP_SCAN_BUDGET_MS);
                if let ChainResult::Found(text, rect) =
                    uia_tree::descendant_with_selection(&self.automation, root, deadline)
                {
                    return Self::found(point, text, rect);
                }
            }
        }
        DetectData::none(point, true)
    }
}

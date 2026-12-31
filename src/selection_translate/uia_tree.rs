// SPDX-License-Identifier: GPL-3.0-only
//! UIA 元素树查询（ADR 0074）：元素链与后代 TextPattern 选区搜索、密码属性判断、选区矩形解析。
//!
//! 真实应用里选区往往不在焦点元素或窗口根元素上（Electron / 浏览器页面把 TextPattern 放在文档或
//! 文本节点上），所以除了焦点链还要按需在窗口后代中查找暴露 TextPattern 的元素；全程带时间上限。

use std::ffi::c_void;
use std::mem::size_of;
use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::{VARIANT, VT_BOOL};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTreeWalker, TreeScope_Descendants,
    UIA_IsPasswordPropertyId, UIA_IsTextPatternAvailablePropertyId, UIA_TextPatternId,
};

use super::positioning::RectPx;

pub(super) enum ChainResult {
    Found(String, Option<RectPx>),
    Password,
    None,
}

/// 元素链查询结果：找到选区 / 命中密码控件 / 没有选区。
pub(super) fn probe_chain(el: &IUIAutomationElement, walker: Option<&IUIAutomationTreeWalker>) -> ChainResult {
    let mut cur = el.clone();
    for _ in 0..14 {
        if is_password(&cur) == Some(true) {
            return ChainResult::Password;
        }
        if let Some((text, rect)) = text_from_element(&cur) {
            return ChainResult::Found(text, rect);
        }
        let Some(w) = walker else {
            break;
        };
        let Ok(parent) = (unsafe { w.GetParentElement(&cur) }) else {
            break;
        };
        cur = parent;
    }
    ChainResult::None
}

/// 在窗口后代元素里查找带选区的 TextPattern（Electron / 浏览器 / 编辑器常见）。
pub(super) fn descendant_with_selection(
    automation: &IUIAutomation,
    root: &IUIAutomationElement,
    deadline: Instant,
) -> ChainResult {
    let cond =
        unsafe { automation.CreatePropertyCondition(UIA_IsTextPatternAvailablePropertyId, &VARIANT::from(true)) };
    let Ok(cond) = cond else {
        return ChainResult::None;
    };
    let Ok(array) = (unsafe { root.FindAll(TreeScope_Descendants, &cond) }) else {
        return ChainResult::None;
    };
    let Ok(len) = (unsafe { array.Length() }) else {
        return ChainResult::None;
    };
    for i in 0..len.clamp(0, 800) {
        if Instant::now() >= deadline {
            break;
        }
        let Ok(el) = (unsafe { array.GetElement(i) }) else {
            continue;
        };
        if is_password(&el) == Some(true) {
            continue;
        }
        if let Some((text, rect)) = text_from_element(&el) {
            return ChainResult::Found(text, rect);
        }
    }
    ChainResult::None
}

/// 保守密码检测：属性明确为 true 时拒绝；属性读取失败不据此拦截（TextPattern 通常不暴露密码框）。
pub(super) fn is_password(el: &IUIAutomationElement) -> Option<bool> {
    let val: VARIANT = unsafe { el.GetCurrentPropertyValue(UIA_IsPasswordPropertyId) }.ok()?;
    unsafe {
        let inner = &*val.Anonymous.Anonymous;
        if inner.vt == VT_BOOL {
            Some(inner.Anonymous.boolVal.0 != 0)
        } else {
            None
        }
    }
}

pub(super) fn text_from_element(el: &IUIAutomationElement) -> Option<(String, Option<RectPx>)> {
    if is_password(el) == Some(true) {
        return None;
    }
    let pattern: IUIAutomationTextPattern = unsafe { el.GetCurrentPatternAs(UIA_TextPatternId) }.ok()?;
    let ranges = unsafe { pattern.GetSelection() }.ok()?;
    let count = unsafe { ranges.Length() }.ok()?;
    let mut text = String::new();
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    for i in 0..count {
        let Ok(range) = (unsafe { ranges.GetElement(i) }) else {
            continue;
        };
        if let Ok(enclosing) = unsafe { range.GetEnclosingElement() }
            && is_password(&enclosing) == Some(true)
        {
            return None;
        }
        let Ok(raw) = (unsafe { range.GetText(-1) }) else {
            continue;
        };
        let part = raw.to_string();
        if part.trim().is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&part);
        if let Ok(psa) = unsafe { range.GetBoundingRectangles() }
            && !psa.is_null()
        {
            if let Some(rect) = unsafe { parse_rects(psa) } {
                bounds = Some(match bounds {
                    Some((l, t, r, b)) => (l.min(rect.0), t.min(rect.1), r.max(rect.2), b.max(rect.3)),
                    None => rect,
                });
            }
            unsafe {
                let _ = SafeArrayDestroy(psa);
            }
        }
    }
    let text = text.trim().to_string();
    if text.is_empty() {
        return None;
    }
    let rect = bounds.and_then(|(l, t, r, b)| {
        let (l, t, r, b) = (l.floor() as i32, t.floor() as i32, r.ceil() as i32, b.ceil() as i32);
        (r > l && b > t).then_some((l, t, r - l, b - t))
    });
    Some((text, rect))
}

/// 解析 UIA `GetBoundingRectangles`：每 4 个 f64 为 (left, top, width, height)。
unsafe fn parse_rects(psa: *mut windows::Win32::System::Com::SAFEARRAY) -> Option<(f64, f64, f64, f64)> {
    unsafe {
        let lb = SafeArrayGetLBound(psa, 1).ok()?;
        let ub = SafeArrayGetUBound(psa, 1).ok()?;
        let n = (ub - lb + 1).max(0) as usize;
        if n < 4 {
            return None;
        }
        let mut data: *mut c_void = std::ptr::null_mut();
        SafeArrayAccessData(psa, &mut data).ok()?;
        let values = std::slice::from_raw_parts(data as *const f64, n);
        let mut out: Option<(f64, f64, f64, f64)> = None;
        for chunk in values.chunks_exact(4) {
            let (x, y, w, h) = (chunk[0], chunk[1], chunk[2], chunk[3]);
            if !(w > 0.0 && h > 0.0) || !x.is_finite() || !y.is_finite() {
                continue;
            }
            out = Some(match out {
                Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x + w), b.max(y + h)),
                None => (x, y, x + w, y + h),
            });
        }
        let _ = SafeArrayUnaccessData(psa);
        let _ = size_of::<f64>();
        out
    }
}

/// 当前窗口是否属于本进程（小蓝点 / 结果窗口自身不触发划词）。
pub(super) fn own_process(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid == std::process::id()
}

// SPDX-License-Identifier: GPL-3.0-only
//! WebView2 单实例宿主封装（ADR 0072）：创建 Environment / Controller / 本地页面，
//! 注册消息、权限与进程失败回调；不做重试与状态机（由 `host` 驱动）。

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, NavigationCompletedEventHandler, PermissionRequestedEventHandler,
    ProcessFailedEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::core::{BOOL, Interface, PCWSTR, PWSTR, w};

/// 受信任本地源（虚拟主机映射）。
pub const TRUSTED_ORIGIN: &str = "https://airsnip.speech.local/";
/// 页面地址。
pub const PAGE_URL: &str = "https://airsnip.speech.local/index.html";
/// 附加浏览器参数：关闭 GPU 进程与内置 PDF/WebOOUI 等无关功能，压缩常驻进程组内存。
const BROWSER_ARGS: &str = "--disable-gpu --in-process-gpu --disable-software-rasterizer --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,AudioServiceOutOfProcess";

/// 浏览器线程内异步事件队列（回调只入队，由宿主消息循环统一处理）。
#[derive(Debug)]
pub enum BrowserEvent {
    /// 页面 WebMessage 原始 JSON 文本。
    Message(String),
    /// WebView2 进程失败（崩溃等）。
    ProcessFailed { kind: i32 },
    /// 权限请求已由宿主处理。
    Permission { kind: i32, uri: String, allowed: bool },
    /// 页面导航完成；`ok == false` 表示失败。
    Navigation { ok: bool, status: i32 },
}

pub type EventQueue = Rc<RefCell<Vec<BrowserEvent>>>;

/// 持有唯一 Environment / Controller / WebView。
pub struct WebView2 {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    env: ICoreWebView2Environment,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl WebView2 {
    /// 创建整套（仅用于初始化与崩溃恢复）：环境 → 控制器（可见，供隐藏启动）→ 加载本地页面。
    pub fn create(hwnd: HWND, profile_dir: &Path, web_dir: &Path, queue: EventQueue) -> Result<Self, String> {
        let _ = std::fs::create_dir_all(profile_dir);
        let profile_w = wide(&profile_dir.to_string_lossy());
        // 纯 CPU 渲染场景：关闭 GPU 进程（不用于本机任何绘制），减少进程组内存；
        // 只启动本地单页所需的最小功能（ADR 0072 内存目标，真实数据见验证报告）。
        let options_struct = CoreWebView2EnvironmentOptions::default();
        unsafe {
            options_struct.set_additional_browser_arguments(BROWSER_ARGS.to_string());
        }
        let options: ICoreWebView2EnvironmentOptions = options_struct.into();
        let env = {
            let (tx, rx) = std::sync::mpsc::channel();
            CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| unsafe {
                    CreateCoreWebView2EnvironmentWithOptions(
                        PCWSTR::null(),
                        PCWSTR(profile_w.as_ptr()),
                        &options,
                        &handler,
                    )
                    .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |hr, env| {
                    hr?;
                    let _ = tx.send(env.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                    Ok(())
                }),
            )
            .map_err(|e| format!("CreateEnvironment: {e}"))?;
            rx.recv()
                .map_err(|e| format!("env channel: {e}"))?
                .map_err(|e| format!("Environment: {e:?}"))?
        };
        let controller = {
            let (tx, rx) = std::sync::mpsc::channel();
            let env2 = env.clone();
            CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| unsafe {
                    env2.CreateCoreWebView2Controller(hwnd, &handler)
                        .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |hr, controller| {
                    hr?;
                    let _ = tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                    Ok(())
                }),
            )
            .map_err(|e| format!("CreateController: {e}"))?;
            rx.recv()
                .map_err(|e| format!("controller channel: {e}"))?
                .map_err(|e| format!("Controller: {e:?}"))?
        };
        // 宿主窗口全程不显示，控制器保持可见（Phase 0 实测：隐藏控制器或宿主窗口会导致识别静默失败）。
        unsafe {
            controller
                .SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: 16,
                    bottom: 16,
                })
                .map_err(|e| format!("SetBounds: {e:?}"))?;
            controller
                .SetIsVisible(true)
                .map_err(|e| format!("SetIsVisible: {e:?}"))?;
        }
        let webview = unsafe { controller.CoreWebView2().map_err(|e| format!("CoreWebView2: {e:?}"))? };
        register_handlers(&webview, &queue)?;
        let web_w = wide(&web_dir.to_string_lossy());
        let url_w = wide(PAGE_URL);
        unsafe {
            let webview3: ICoreWebView2_3 = webview.cast().map_err(|e| format!("cast ICoreWebView2_3: {e:?}"))?;
            webview3
                .SetVirtualHostNameToFolderMapping(
                    w!("airsnip.speech.local"),
                    PCWSTR(web_w.as_ptr()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
                )
                .map_err(|e| format!("SetVirtualHostNameToFolderMapping: {e:?}"))?;
            webview
                .Navigate(PCWSTR(url_w.as_ptr()))
                .map_err(|e| format!("Navigate: {e:?}"))?;
        }
        Ok(Self {
            controller,
            webview,
            env,
        })
    }

    /// 向页面发送 JSON 文本（WebMessage）。
    pub fn post_json(&self, json: &str) -> Result<(), String> {
        let w = wide(json);
        unsafe {
            self.webview
                .PostWebMessageAsJson(PCWSTR(w.as_ptr()))
                .map_err(|e| format!("PostWebMessageAsJson: {e:?}"))
        }
    }

    /// 显示 / 隐藏控制器（隐藏时保留页面与识别对象，不销毁实例）。
    pub fn set_visible(&self, visible: bool) -> Result<(), String> {
        unsafe { self.controller.SetIsVisible(visible) }.map_err(|e| format!("SetIsVisible({visible}): {e:?}"))
    }

    pub fn env(&self) -> &ICoreWebView2Environment {
        &self.env
    }

    /// 关闭控制器并释放全部 COM 引用。
    pub fn close(self) {
        let _ = unsafe { self.controller.Close() };
        drop(self.controller);
        drop(self.webview);
        drop(self.env);
    }
}

fn register_handlers(webview: &ICoreWebView2, queue: &EventQueue) -> Result<(), String> {
    let q = queue.clone();
    let message_handler = WebMessageReceivedEventHandler::create(Box::new(move |_wv, args| {
        let Some(args) = args else { return Ok(()) };
        let mut raw = PWSTR::null();
        if unsafe { args.WebMessageAsJson(&mut raw) }.is_ok() {
            q.borrow_mut().push(BrowserEvent::Message(take_pwstr(raw)));
        }
        Ok(())
    }));
    let q = queue.clone();
    let permission_handler = PermissionRequestedEventHandler::create(Box::new(move |_wv, args| {
        let Some(args) = args else { return Ok(()) };
        let mut kind = COREWEBVIEW2_PERMISSION_KIND(0);
        let _ = unsafe { args.PermissionKind(&mut kind) };
        let mut raw = PWSTR::null();
        let uri = if unsafe { args.Uri(&mut raw) }.is_ok() {
            take_pwstr(raw)
        } else {
            String::new()
        };
        // 仅允许受信任本地页面的麦克风权限；其它权限、其它来源一律拒绝。
        let allowed = kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE && uri.starts_with(TRUSTED_ORIGIN);
        let state = if allowed {
            COREWEBVIEW2_PERMISSION_STATE_ALLOW
        } else {
            COREWEBVIEW2_PERMISSION_STATE_DENY
        };
        let _ = unsafe { args.SetState(state) };
        q.borrow_mut().push(BrowserEvent::Permission {
            kind: kind.0,
            uri,
            allowed,
        });
        Ok(())
    }));
    let q = queue.clone();
    let failed_handler = ProcessFailedEventHandler::create(Box::new(move |_wv, args| {
        let kind = args
            .as_ref()
            .map(|a| unsafe {
                let mut k = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
                let _ = a.ProcessFailedKind(&mut k);
                k.0
            })
            .unwrap_or(-1);
        q.borrow_mut().push(BrowserEvent::ProcessFailed { kind });
        Ok(())
    }));
    let q = queue.clone();
    let nav_handler = NavigationCompletedEventHandler::create(Box::new(move |_wv, args| {
        let (ok, status) = match args {
            Some(a) => unsafe {
                let mut success = BOOL(0);
                let _ = a.IsSuccess(&mut success);
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                let _ = a.WebErrorStatus(&mut status);
                (success.as_bool(), status.0)
            },
            None => (false, 0),
        };
        q.borrow_mut().push(BrowserEvent::Navigation { ok, status });
        Ok(())
    }));
    unsafe {
        let mut token = 0i64;
        webview
            .add_WebMessageReceived(&message_handler, &mut token)
            .map_err(|e| format!("add_WebMessageReceived: {e:?}"))?;
        let mut token = 0i64;
        webview
            .add_PermissionRequested(&permission_handler, &mut token)
            .map_err(|e| format!("add_PermissionRequested: {e:?}"))?;
        let mut token = 0i64;
        webview
            .add_ProcessFailed(&failed_handler, &mut token)
            .map_err(|e| format!("add_ProcessFailed: {e:?}"))?;
        let mut token = 0i64;
        webview
            .add_NavigationCompleted(&nav_handler, &mut token)
            .map_err(|e| format!("add_NavigationCompleted: {e:?}"))?;
    }
    Ok(())
}

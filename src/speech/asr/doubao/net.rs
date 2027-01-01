// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-004/005：WinHTTP HTTPS/WebSocket（Schannel 校验），句柄受会话取消与总超时约束。

use super::interrupt::{Handle, Interrupt};
use crate::speech::asr::AsrError;
use std::ffi::c_void;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{PCWSTR, w};

pub const MAX_RESPONSE: usize = 256 * 1024;

pub struct Request {
    request: Handle,
    _connect: Handle,
    _session: Handle,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

impl Request {
    pub fn new(url: &str, post: bool, interrupt: &Interrupt) -> Result<Self, AsrError> {
        let parsed = url::Url::parse(url).map_err(|_| AsrError::network("invalid endpoint"))?;
        if !matches!(parsed.scheme(), "https" | "wss") {
            return Err(AsrError::network("insecure endpoint rejected"));
        }
        let host = wide(parsed.host_str().ok_or_else(|| AsrError::network("missing host"))?);
        let mut path = parsed.path().to_string();
        if let Some(query) = parsed.query() {
            path.push('?');
            path.push_str(query);
        }
        let path = wide(&path);
        unsafe {
            let session = interrupt.track(WinHttpOpen(
                w!("airsnip-asr"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))?;
            let connect = interrupt.track(WinHttpConnect(session.raw(), PCWSTR(host.as_ptr()), 443, 0))?;
            let request = interrupt.track(WinHttpOpenRequest(
                connect.raw(),
                if post { w!("POST") } else { w!("GET") },
                PCWSTR(path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes();
            WinHttpSetOption(Some(request.raw()), WINHTTP_OPTION_REDIRECT_POLICY, Some(&never))
                .map_err(|_| network_error())?;
            Ok(Self {
                request,
                _connect: connect,
                _session: session,
            })
        }
    }

    fn send(&self, headers: &str, body: &[u8]) -> Result<u32, AsrError> {
        let headers: Vec<u16> = headers.encode_utf16().collect();
        unsafe {
            WinHttpSendRequest(
                self.request.raw(),
                Some(&headers),
                if body.is_empty() {
                    None
                } else {
                    Some(body.as_ptr() as *const c_void)
                },
                body.len() as u32,
                body.len() as u32,
                0,
            )
            .map_err(|_| network_error())?;
            WinHttpReceiveResponse(self.request.raw(), std::ptr::null_mut()).map_err(|_| network_error())?;
            let mut status = 0u32;
            let mut size = 4u32;
            WinHttpQueryHeaders(
                self.request.raw(),
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut status as *mut u32).cast()),
                &mut size,
                std::ptr::null_mut(),
            )
            .map_err(|_| network_error())?;
            Ok(status)
        }
    }

    pub fn post(&self, headers: &str, body: &[u8]) -> Result<Vec<u8>, AsrError> {
        let status = self.send(headers, body)?;
        if status != 200 {
            return Err(AsrError::new("token", format!("token HTTP {status}")));
        }
        let mut response = Vec::new();
        loop {
            let mut buffer = [0u8; 4096];
            let mut read = 0u32;
            unsafe {
                WinHttpReadData(
                    self.request.raw(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut read,
                )
                .map_err(|_| network_error())?;
            }
            if read == 0 {
                return Ok(response);
            }
            if response.len() + read as usize > MAX_RESPONSE {
                return Err(AsrError::protocol("token response too large"));
            }
            response.extend_from_slice(&buffer[..read as usize]);
        }
    }

    pub fn upgrade(&self, headers: &str, interrupt: &Interrupt) -> Result<Handle, AsrError> {
        unsafe {
            WinHttpSetOption(Some(self.request.raw()), WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, None)
                .map_err(|_| network_error())?;
        }
        let status = self.send(headers, &[])?;
        if status != 101 {
            return Err(AsrError::network(format!("websocket HTTP {status}")));
        }
        let socket = interrupt.track(unsafe { WinHttpWebSocketCompleteUpgrade(self.request.raw(), None) })?;
        Ok(socket)
    }
}

pub fn send(socket: &Handle, data: &[u8]) -> Result<(), AsrError> {
    let status =
        unsafe { WinHttpWebSocketSend(socket.raw(), WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE, Some(data)) };
    if status == 0 {
        Ok(())
    } else {
        Err(AsrError::network(format!("websocket send error {status}")))
    }
}

pub fn receive(raw: usize) -> Result<Vec<u8>, AsrError> {
    let mut response = Vec::new();
    loop {
        let mut buffer = [0u8; 4096];
        let mut read = 0;
        let mut kind = WINHTTP_WEB_SOCKET_BUFFER_TYPE::default();
        let status = unsafe {
            WinHttpWebSocketReceive(
                raw as *const c_void,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
                &mut kind,
            )
        };
        if status != 0 {
            return Err(AsrError::network(format!("websocket receive error {status}")));
        }
        if kind == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
            return Err(AsrError::new("service_ended", "websocket closed"));
        }
        if response.len() + read as usize > MAX_RESPONSE {
            return Err(AsrError::protocol("websocket response too large"));
        }
        response.extend_from_slice(&buffer[..read as usize]);
        if kind == WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE {
            return Ok(response);
        }
        if kind == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE {
            if response == b"pong" {
                response.clear();
            } else {
                return Err(AsrError::protocol("unexpected text response"));
            }
        }
    }
}

fn network_error() -> AsrError {
    AsrError::network(format!("WinHTTP error {}", unsafe {
        windows::Win32::Foundation::GetLastError().0
    }))
}

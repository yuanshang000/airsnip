// SPDX-License-Identifier: GPL-3.0-only
//! vivo ASR 同步 WebSocket 连接（ADR 0080）：基于 tungstenite + native-tls（Windows 走 Schannel），
//! 自建带超时的 TCP 连接；读超时用于在单工作线程内兼顾音频发送与结果接收。
//! 错误映射会剥离可能包含鉴权 Query 的原始 URL，避免签名进入日志。

use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use native_tls::TlsConnector;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Connector, HandshakeError, Message, WebSocket};

use super::error::AsrError;

/// 工作线程读取服务端消息的轮询粒度（由底层 socket 超时实现，不额外起线程）。
pub const READ_POLL: Duration = Duration::from_millis(30);
const MAX_MESSAGE_BYTES: usize = 256 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

pub struct VivoConnection {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
}

impl VivoConnection {
    pub fn connect(url: &str, timeout: Duration) -> Result<Self, AsrError> {
        let parsed = url::Url::parse(url).map_err(|_| AsrError::new("network", "invalid endpoint"))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| AsrError::new("network", "endpoint without host"))?;
        let port = parsed
            .port_or_known_default()
            .ok_or_else(|| AsrError::new("network", "endpoint without port"))?;
        let addrs: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|e| AsrError::network(format!("dns: {:?}", e.kind())))?
            .collect();
        if addrs.is_empty() {
            return Err(AsrError::network("dns: no address"));
        }
        let deadline = Instant::now() + timeout;
        let mut stream = None;
        let mut timed_out = false;
        let mut last_kind = None;
        for addr in addrs {
            let now = Instant::now();
            if now >= deadline {
                timed_out = true;
                break;
            }
            match TcpStream::connect_timeout(&addr, deadline.saturating_duration_since(now)) {
                Ok(s) => {
                    stream = Some(s);
                    break;
                }
                Err(e) => {
                    if e.kind() == ErrorKind::TimedOut {
                        timed_out = true;
                    }
                    last_kind = Some(e.kind());
                }
            }
        }
        let Some(stream) = stream else {
            return if timed_out {
                Err(AsrError::new("connect_timeout", "tcp connect timeout"))
            } else {
                Err(AsrError::network(format!("tcp connect: {last_kind:?}")))
            };
        };
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));

        let connector = TlsConnector::builder()
            .build()
            .map_err(|e| AsrError::new("tls", format!("tls init: {e}")))?;
        let config = WebSocketConfig::default()
            .read_buffer_size(4096)
            .write_buffer_size(0)
            .max_message_size(Some(MAX_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MESSAGE_BYTES));
        let (mut ws, _response) =
            tungstenite::client_tls_with_config(url, stream, Some(config), Some(Connector::NativeTls(connector)))
                .map_err(|e| match e {
                    HandshakeError::Failure(e) => map_ws_error(e),
                    HandshakeError::Interrupted(_) => AsrError::network("handshake interrupted"),
                })?;
        set_tcp_read_timeout(ws.get_mut(), Some(READ_POLL));
        Ok(Self { ws })
    }

    pub fn send_text(&mut self, text: &str) -> Result<(), AsrError> {
        self.ws
            .send(Message::Text(text.to_owned().into()))
            .map_err(ws_send_error)
    }

    pub fn send_binary(&mut self, data: &[u8]) -> Result<(), AsrError> {
        self.ws
            .send(Message::Binary(data.to_vec().into()))
            .map_err(ws_send_error)
    }

    /// 协议要求的 BINARY 结束标记（不是 TEXT 帧）。
    pub fn send_end(&mut self) -> Result<(), AsrError> {
        self.send_binary(b"--end--")
    }

    /// 协议可选的 BINARY 关闭标记。
    pub fn send_close_marker(&mut self) -> Result<(), AsrError> {
        self.send_binary(b"--close--")
    }

    /// 读一条消息；读超时返回 `Ok(None)`，调用方可继续处理音频队列或取消信号。
    pub fn read(&mut self) -> Result<Option<Message>, AsrError> {
        match self.ws.read() {
            Ok(msg) => Ok(Some(msg)),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                Ok(None)
            }
            Err(e) => Err(map_ws_error(e)),
        }
    }

    /// 尽力发送 WebSocket Close 帧；调用方应已完成业务层 `--close--`。
    pub fn close(&mut self) {
        if self.ws.can_write() {
            let _ = self.ws.close(None);
        }
    }
}

fn set_tcp_read_timeout(stream: &mut MaybeTlsStream<TcpStream>, timeout: Option<Duration>) {
    match stream {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(timeout);
        }
        MaybeTlsStream::NativeTls(s) => {
            let _ = s.get_mut().set_read_timeout(timeout);
        }
        _ => {}
    }
}

fn ws_send_error(e: tungstenite::Error) -> AsrError {
    match e {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
            AsrError::new("service_ended", "connection closed while sending")
        }
        other => map_ws_error(other),
    }
}

/// 把 tungstenite 错误映射为内部错误；绝不拼接可能带 Query 的 URL。
pub fn map_ws_error(e: tungstenite::Error) -> AsrError {
    match e {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
            AsrError::new("service_ended", "connection closed")
        }
        tungstenite::Error::Io(io) => AsrError::network(format!("io: {:?}", io.kind())),
        tungstenite::Error::Tls(tls) => AsrError::new("tls", format!("tls handshake: {tls}")),
        tungstenite::Error::Url(_) => AsrError::network("endpoint url rejected"),
        tungstenite::Error::Http(resp) => AsrError::network(format!("http {}", resp.status().as_u16())),
        tungstenite::Error::Protocol(p) => AsrError::protocol(format!("ws protocol: {p}")),
        tungstenite::Error::Capacity(_) => AsrError::protocol("ws frame too large"),
        tungstenite::Error::WriteBufferFull(_) => AsrError::network("ws write buffer full"),
        tungstenite::Error::Utf8(_) => AsrError::protocol("ws invalid utf8"),
        tungstenite::Error::AttackAttempt => AsrError::protocol("ws attack attempt"),
        tungstenite::Error::HttpFormat(_) => AsrError::network("ws http format"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tungstenite::error::{ProtocolError, UrlError};

    #[test]
    fn ws_error_mapping_never_leaks_auth_url() {
        let secret = "wss://aispeech.vivo.com.cn/asr/v2?user_id=abc&sign=deadbeef";
        let err = map_ws_error(tungstenite::Error::Url(UrlError::UnableToConnect(secret.into())));
        assert_eq!(err.code, "network");
        assert!(!err.detail.contains("deadbeef"));
        assert!(!err.detail.contains("user_id"));
    }

    #[test]
    fn timeout_and_protocol_errors_keep_semantic_codes() {
        let err = map_ws_error(tungstenite::Error::Io(std::io::Error::new(ErrorKind::TimedOut, "x")));
        assert_eq!(err.code, "network");
        let err = map_ws_error(tungstenite::Error::Protocol(
            ProtocolError::ResetWithoutClosingHandshake,
        ));
        assert_eq!(err.code, "protocol");
    }
}

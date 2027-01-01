// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-004/005：豆包方案 B 原生客户端，有界接收队列及仅会话内的阻塞读取线程。

pub mod encode;
pub mod interrupt;
mod net;
mod options;
#[cfg(test)]
mod tests;
mod token;
pub mod transcript;
pub mod wire;

use crate::speech::{asr::AsrError, config::task_id};
use interrupt::{Handle, Interrupt, SendWatch};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

const APP_KEY: &str = "OrnqKvSSrs";

pub struct DoubaoClient {
    socket: Option<Handle>,
    receiver: Option<Receiver<Result<Vec<u8>, AsrError>>>,
    reader: Option<JoinHandle<()>>,
    _request: net::Request,
    token: String,
    task: String,
    sequence: u64,
    ended: bool,
    send_watch: SendWatch,
}

impl DoubaoClient {
    pub fn token(did: &str, interrupt: &Interrupt) -> Result<String, AsrError> {
        token::get(did, interrupt)
    }

    pub fn open(did: &str, token: String, interrupt: &Interrupt) -> Result<Self, AsrError> {
        let request = net::Request::new(&options::url(did)?, false, interrupt)?;
        let socket = request.upgrade(options::HEADERS, interrupt)?;
        let task = task_id()?;
        let raw = socket.raw() as usize;
        let (sender, receiver) = sync_channel(16);
        let reader = std::thread::Builder::new()
            .name("airsnip-doubao-recv".into())
            .spawn(move || {
                loop {
                    let result = net::receive(raw);
                    let failed = result.is_err();
                    if sender.try_send(result).is_err() || failed {
                        break;
                    }
                }
            })
            .map_err(|_| AsrError::new("start_failed", "receive thread unavailable"))?;
        let mut client = Self {
            socket: Some(socket),
            receiver: Some(receiver),
            reader: Some(reader),
            _request: request,
            token,
            task,
            sequence: 0,
            ended: false,
            send_watch: interrupt.send_watch(),
        };
        client.send_event("StartTask", None)?;
        client.send_event("StartSession", Some(&options::session(did)))?;
        client.send(b"ping")?;
        Ok(client)
    }

    fn send(&self, data: &[u8]) -> Result<(), AsrError> {
        let _limit = self.send_watch.limit()?;
        net::send(
            self.socket
                .as_ref()
                .ok_or_else(|| AsrError::network("socket released"))?,
            data,
        )
    }

    fn send_event(&mut self, event: &str, payload: Option<&str>) -> Result<(), AsrError> {
        self.send(&wire::frame(&self.token, &self.task, event, payload, None))
    }

    pub fn send_audio(&mut self, packet: &[u8; 80]) -> Result<(), AsrError> {
        if self.ended {
            return Err(AsrError::protocol("audio after FinishSession"));
        }
        self.sequence += 1;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| AsrError::protocol("invalid system clock"))?
            .as_millis();
        let payload = format!("{{\"timestamp_ms\":{timestamp}}}");
        self.send(&wire::frame(
            "",
            &self.task,
            "TaskRequest",
            Some(&payload),
            Some((packet, self.sequence)),
        ))
    }

    pub fn finish_audio(&mut self) -> Result<(), AsrError> {
        if !self.ended {
            self.send_event("FinishSession", None)?;
            self.ended = true;
        }
        Ok(())
    }

    pub fn read(&mut self) -> Result<Option<wire::Response>, AsrError> {
        let bytes = match self
            .receiver
            .as_ref()
            .ok_or_else(|| AsrError::network("receiver released"))?
            .try_recv()
        {
            Ok(result) => result?,
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => {
                return Err(AsrError::network("response reader ended or queue overflow"));
            }
        };
        if bytes == b"pong" {
            return Ok(None);
        }
        let response = wire::parse(&bytes)?;
        #[cfg(test)]
        tests::diagnostic(&response, response.task == self.task);
        if response.task.is_empty() {
            return Err(AsrError::protocol("response without task identity"));
        }
        if response.task != self.task {
            return Ok(None);
        }
        if !response.namespace.is_empty() && response.namespace != "ASR" {
            return Err(AsrError::protocol("unexpected namespace"));
        }
        if response.code != 0 && response.code != 20_000_000 {
            return Err(AsrError::new(
                format!("doubao_{}", response.code),
                format!("doubao service code {}", response.code),
            ));
        }
        if response.event == "SessionFailed" {
            return Err(AsrError::new("service_ended", "doubao session failed"));
        }
        if response.event == "SessionStarted" {
            if response.code != 20_000_000 || response.response_id.is_empty() {
                return Err(AsrError::protocol("invalid session acknowledgement"));
            }
        }
        Ok(Some(response))
    }
}

impl Drop for DoubaoClient {
    fn drop(&mut self) {
        self.receiver.take();
        self.socket.take();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

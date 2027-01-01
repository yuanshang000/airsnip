// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-005：方案 B protobuf 子集，严格校验长度/varint，未知标量字段安全跳过。

use super::{APP_KEY, net::MAX_RESPONSE};
use crate::speech::asr::AsrError;

#[derive(Default, Debug)]
pub struct Response {
    pub task: String,
    pub response_id: String,
    pub namespace: String,
    pub event: String,
    pub code: u64,
    pub payload: Vec<u8>,
    pub sequence: u64,
}

fn varint(output: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        output.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    output.push(value as u8);
}

fn bytes(output: &mut Vec<u8>, field: u64, value: &[u8]) {
    varint(output, (field << 3) | 2);
    varint(output, value.len() as u64);
    output.extend_from_slice(value);
}

pub fn frame(token: &str, task: &str, event: &str, payload: Option<&str>, audio: Option<(&[u8], u64)>) -> Vec<u8> {
    let mut output = Vec::new();
    if audio.is_none() {
        bytes(&mut output, 1, token.as_bytes());
        bytes(&mut output, 2, APP_KEY.as_bytes());
    }
    bytes(&mut output, 3, b"ASR");
    bytes(&mut output, 5, event.as_bytes());
    if let Some(payload) = payload {
        bytes(&mut output, 6, payload.as_bytes());
    }
    if let Some((audio, _)) = audio {
        bytes(&mut output, 7, audio);
    }
    bytes(&mut output, 8, task.as_bytes());
    if let Some((_, sequence)) = audio {
        varint(&mut output, 9 << 3);
        varint(&mut output, sequence);
    }
    output
}

fn read_varint(input: &[u8], position: &mut usize) -> Result<u64, AsrError> {
    let mut result = 0;
    for shift in (0..70).step_by(7) {
        let byte = *input.get(*position).ok_or_else(invalid)?;
        *position += 1;
        if shift == 63 && byte > 1 {
            return Err(invalid());
        }
        result |= ((byte & 127) as u64) << shift;
        if byte & 128 == 0 {
            return Ok(result);
        }
    }
    Err(invalid())
}

fn take<'input>(input: &'input [u8], position: &mut usize, length: usize) -> Result<&'input [u8], AsrError> {
    let end = position.checked_add(length).ok_or_else(invalid)?;
    let found = input.get(*position..end).ok_or_else(invalid)?;
    *position = end;
    Ok(found)
}

fn invalid() -> AsrError {
    AsrError::protocol("invalid binary response")
}

pub fn parse(input: &[u8]) -> Result<Response, AsrError> {
    if input.len() > MAX_RESPONSE {
        return Err(invalid());
    }
    let mut response = Response::default();
    let mut position = 0;
    while position < input.len() {
        let key = read_varint(input, &mut position)?;
        let field = key >> 3;
        if field == 0 {
            return Err(invalid());
        }
        match key & 7 {
            0 => {
                let value = read_varint(input, &mut position)?;
                match field {
                    5 => response.code = value,
                    9 => response.sequence = value,
                    _ => {}
                }
            }
            2 => {
                let length = usize::try_from(read_varint(input, &mut position)?).map_err(|_| invalid())?;
                let value = take(input, &mut position, length)?;
                match field {
                    1..=4 => {
                        let text = std::str::from_utf8(value).map_err(|_| invalid())?.to_string();
                        match field {
                            1 => response.task = text,
                            2 => response.response_id = text,
                            3 => response.namespace = text,
                            4 => response.event = text,
                            _ => {}
                        }
                    }
                    7 => response.payload = value.to_vec(),
                    _ => {}
                }
            }
            1 => {
                take(input, &mut position, 8)?;
            }
            5 => {
                take(input, &mut position, 4)?;
            }
            _ => return Err(invalid()),
        }
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_schema_parses_and_skips_unknown_fields() {
        let mut input = vec![10, 1, b't', 18, 1, b's', 26, 3, b'A', b'S', b'R'];
        bytes(&mut input, 4, b"SessionStarted");
        varint(&mut input, 5 << 3);
        varint(&mut input, 20_000_000);
        bytes(&mut input, 99, b"ignored");
        let response = parse(&input).unwrap();
        assert_eq!(response.task, "t");
        assert_eq!(response.response_id, "s");
        assert_eq!(response.event, "SessionStarted");
        assert_eq!(response.code, 20_000_000);
    }

    #[test]
    fn malformed_lengths_and_varints_fail_without_panicking() {
        for input in [
            vec![10, 20, 1],
            vec![8; 1],
            vec![128; 11],
            vec![0],
            vec![13, 1],
            vec![9, 1],
            vec![10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 2],
        ] {
            assert!(parse(&input).is_err());
        }
    }

    #[test]
    fn finish_has_no_audio_and_audio_omits_credentials() {
        assert_eq!(
            frame("T", "x", "FinishSession", None, None),
            [
                vec![10, 1, b'T', 18, 10],
                APP_KEY.as_bytes().to_vec(),
                vec![26, 3, b'A', b'S', b'R', 42, 13],
                b"FinishSession".to_vec(),
                vec![66, 1, b'x']
            ]
            .concat()
        );
        let audio = frame("secret", "x", "TaskRequest", Some("{}"), Some((&[0; 80], 1)));
        assert!(!audio.windows(6).any(|chunk| chunk == b"secret"));
        assert_eq!(&audio[audio.len() - 2..], &[72, 1]);
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-006：16 kHz mono PCM16LE → 40 ms/16 kbps CBR/VoIP 裸 Opus。

use crate::speech::asr::AsrError;
use opus::{Application, Bitrate, Channels, Encoder, Signal};

pub struct AudioEncoder(Encoder);

fn error(_: opus::Error) -> AsrError {
    AsrError::new("encoding", "Opus encoder configuration or frame error")
}

impl AudioEncoder {
    pub fn new() -> Result<Self, AsrError> {
        let mut encoder = Encoder::new(16_000, Channels::Mono, Application::Voip).map_err(error)?;
        encoder.set_bitrate(Bitrate::Bits(16_000)).map_err(error)?;
        encoder.set_vbr(false).map_err(error)?;
        encoder.set_signal(Signal::Voice).map_err(error)?;
        Ok(Self(encoder))
    }

    pub fn encode(&mut self, pcm: &[u8]) -> Result<[u8; 80], AsrError> {
        if pcm.is_empty() || pcm.len() > 1280 || pcm.len() % 2 != 0 {
            return Err(AsrError::new("encoding", "invalid PCM frame size"));
        }
        let mut samples = [0i16; 640];
        for (sample, bytes) in samples.iter_mut().zip(pcm.chunks_exact(2)) {
            *sample = i16::from_le_bytes([bytes[0], bytes[1]]);
        }
        let mut packet = [0u8; 1276];
        let length = self.0.encode(&samples, &mut packet).map_err(error)?;
        if length == 0 || length > 80 {
            return Err(AsrError::new("encoding", "Opus packet exceeds 80 bytes"));
        }
        let mut output = [0u8; 80];
        output[..length].copy_from_slice(&packet[..length]);
        Ok(output)
    }

    pub fn flush(&mut self) -> Result<[u8; 80], AsrError> {
        self.encode(&[0; 1280])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_cbr_packets_decode_as_forty_ms_including_tail() {
        let mut encoder = AudioEncoder::new().unwrap();
        let mut decoder = opus::Decoder::new(16_000, Channels::Mono).unwrap();
        let mut samples = [0i16; 640];
        for length in [1280, 1280, 1280, 120, 2] {
            let pcm: Vec<u8> = (0..length / 2)
                .flat_map(|index| (((index as f32 * 0.17).sin() * 10000.0) as i16).to_le_bytes())
                .collect();
            let packet = encoder.encode(&pcm).unwrap();
            assert_eq!(packet.len(), 80);
            assert!(!packet.starts_with(b"OggS"));
            assert_eq!(decoder.decode(&packet, &mut samples, false).unwrap(), 640);
        }
        assert!(encoder.encode(&[0; 1282]).is_err());
        assert!(encoder.encode(&[0]).is_err());
    }
}

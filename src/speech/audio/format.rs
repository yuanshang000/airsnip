// SPDX-License-Identifier: GPL-3.0-only
//! PCM 统一格式（ADR 0080）：16kHz / 单声道 / signed 16-bit little-endian，40ms 一块 = 1280 字节。
//! 最后不足 1280 字节的尾部必须保留，不得丢弃。

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
pub const TARGET_CHANNELS: u16 = 1;
pub const BYTES_PER_SAMPLE: usize = 2;
/// 16000 samples/s × 0.04 s × 1 ch × 2 bytes = 1280 bytes。
pub const CHUNK_BYTES: usize = 1_280;
pub const CHUNK_SAMPLES: usize = CHUNK_BYTES / BYTES_PER_SAMPLE;

/// f32 [-1, 1] → s16 量化并钳位。
pub fn to_i16(sample: f32) -> i16 {
    if sample.is_nan() {
        return 0;
    }
    let x = sample.clamp(-1.0, 1.0);
    let scaled = if x < 0.0 { x * 32768.0 } else { x * 32767.0 };
    scaled.round().clamp(-32768.0, 32767.0) as i16
}

/// 累积 s16le 样本并按 1280 字节切块；不足一块的尾部由 `take_tail` 在停止录音时取出。
#[derive(Debug, Default)]
pub struct PcmChunker {
    pending: Vec<u8>,
}

impl PcmChunker {
    pub fn new() -> Self {
        Self {
            pending: Vec::with_capacity(CHUNK_BYTES + 64),
        }
    }

    pub fn push_i16(&mut self, sample: i16, mut on_chunk: impl FnMut(Vec<u8>)) {
        self.pending.extend_from_slice(&sample.to_le_bytes());
        while self.pending.len() >= CHUNK_BYTES {
            let rest = self.pending.split_off(CHUNK_BYTES);
            let chunk = std::mem::replace(&mut self.pending, rest);
            on_chunk(chunk);
        }
    }

    /// 取出不足 1280 字节的最后一帧（若恰好整块则为 None）。
    pub fn take_tail(&mut self) -> Option<Vec<u8>> {
        if self.pending.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.pending))
        }
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_format_matches_protocol() {
        assert_eq!(TARGET_SAMPLE_RATE, 16_000);
        assert_eq!(TARGET_CHANNELS, 1);
        assert_eq!(BYTES_PER_SAMPLE, 2);
        assert_eq!(CHUNK_BYTES, 1280);
        assert_eq!(CHUNK_SAMPLES, 640);
    }

    #[test]
    fn quantization_clamps_and_handles_nan() {
        assert_eq!(to_i16(0.0), 0);
        assert_eq!(to_i16(1.0), 32767);
        assert_eq!(to_i16(-1.0), -32768);
        assert_eq!(to_i16(9.0), 32767);
        assert_eq!(to_i16(-9.0), -32768);
        assert_eq!(to_i16(f32::NAN), 0);
    }

    #[test]
    fn chunker_emits_full_chunks_and_preserves_tail() {
        let mut chunker = PcmChunker::new();
        let mut chunks = Vec::new();
        for i in 0..(CHUNK_SAMPLES * 2 + 7) {
            chunker.push_i16(i as i16, |c| chunks.push(c));
        }
        assert_eq!(chunks.len(), 2);
        assert!(chunks.iter().all(|c| c.len() == CHUNK_BYTES));
        let tail = chunker.take_tail().expect("尾部不得丢弃");
        assert_eq!(tail.len(), 7 * 2);
        assert_eq!(&tail[..2], &((CHUNK_SAMPLES * 2) as i16).to_le_bytes());
        assert!(chunker.take_tail().is_none());
        assert_eq!(chunker.pending_len(), 0);
    }

    #[test]
    fn exact_multiple_leaves_no_tail() {
        let mut chunker = PcmChunker::new();
        let mut n = 0;
        for _ in 0..CHUNK_SAMPLES {
            chunker.push_i16(1, |_| n += 1);
        }
        assert_eq!(n, 1);
        assert!(chunker.take_tail().is_none());
    }
}

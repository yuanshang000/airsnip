// SPDX-License-Identifier: GPL-3.0-only
//! 轻量流式重采样（ADR 0080）：线性插值，零额外线程、复用调用方缓冲；把常见麦克风采样率
//! （44.1k / 48k / 96k 等）转换到 16kHz。输入/输出同采样率时等价直通。

#[derive(Debug, Clone)]
pub struct Resampler {
    step: f64,
    next_out: f64,
    index: u64,
    prev: f32,
    has_prev: bool,
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32) -> Self {
        let in_rate = in_rate.max(1) as f64;
        let out_rate = out_rate.max(1) as f64;
        Self {
            step: in_rate / out_rate,
            next_out: 0.0,
            index: 0,
            prev: 0.0,
            has_prev: false,
        }
    }

    /// 送入一个源采样，按需回调 0..N 个重采样后的采样。
    pub fn push(&mut self, sample: f32, mut emit: impl FnMut(f32)) {
        if !self.has_prev {
            self.has_prev = true;
            self.prev = sample;
            self.index = 0;
            emit(sample);
            self.next_out = self.step;
            return;
        }
        self.index += 1;
        let cur_index = self.index as f64;
        while self.next_out <= cur_index {
            let t = (self.next_out - (cur_index - 1.0)) as f32;
            emit(self.prev + (sample - self.prev) * t);
            self.next_out += self.step;
        }
        self.prev = sample;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rate: u32, samples: &[f32]) -> Vec<f32> {
        let mut r = Resampler::new(rate, 16_000);
        let mut out = Vec::new();
        for &s in samples {
            r.push(s, |v| out.push(v));
        }
        out
    }

    #[test]
    fn same_rate_is_passthrough() {
        let input: Vec<f32> = (0..10).map(|i| i as f32 * 0.1).collect();
        assert_eq!(run(16_000, &input), input);
    }

    #[test]
    fn decimates_48k_to_16k_by_three() {
        let input: Vec<f32> = (0..7).map(|i| i as f32).collect();
        assert_eq!(run(48_000, &input), vec![0.0, 3.0, 6.0]);
    }

    #[test]
    fn upsamples_8k_to_16k_by_two() {
        let input = [0.0, 1.0, 2.0];
        assert_eq!(run(8_000, &input), vec![0.0, 0.5, 1.0, 1.5, 2.0]);
    }

    #[test]
    fn downsampled_sine_keeps_frequency_and_amplitude() {
        let in_rate = 48_000u32;
        let freq = 1_000.0f32;
        let frames = 4_800usize;
        let input: Vec<f32> = (0..frames)
            .map(|i| (std::f32::consts::TAU * freq * i as f32 / in_rate as f32).sin())
            .collect();
        let out = run(in_rate, &input);
        assert!((out.len() as isize - 1600).abs() <= 2, "4.8k@48k → ~1.6k@16k");
        // 统计过零点估算频率：1kHz 在 0.1s 内应有约 200 次过零。
        let crossings = out.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        assert!((190..=210).contains(&crossings), "过零次数 {crossings}");
        let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(peak > 0.95, "线性插值峰值不应明显衰减: {peak}");
    }
}

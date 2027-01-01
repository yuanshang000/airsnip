// SPDX-License-Identifier: GPL-3.0-only
//! cpal WASAPI 麦克风采集（ADR 0080）：按需打开默认或指定输入设备，回调内完成
//! 单声道混合 → 16kHz 重采样 → s16le 量化 → 1280 字节分块 → 有界队列。
//! 队列满时丢弃新块并计数，绝不无限缓存；停止时返回不足 1280 字节的尾部。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};

use super::format::{PcmChunker, TARGET_SAMPLE_RATE, to_i16};
use super::resample::Resampler;
use crate::speech::asr::AsrError;

/// 音频有界队列容量（64 × 1280 B = 80 KB，约 2.56 秒语音）。
pub const AUDIO_QUEUE_CHUNKS: usize = 64;

/// 回调侧发送端；需要 `Clone` 供 cpal 回调持有。
#[derive(Clone)]
pub struct AudioSink {
    tx: SyncSender<Vec<u8>>,
    dropped: Arc<AtomicU64>,
}

impl AudioSink {
    fn push(&self, chunk: Vec<u8>) {
        if self.tx.try_send(chunk).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// 工作线程侧接收端。队列满时生产者只丢块并计数，接收端可随时查看。
pub struct AudioSource {
    rx: Receiver<Vec<u8>>,
    dropped: Arc<AtomicU64>,
}

impl AudioSource {
    pub fn try_recv(&self) -> Option<Vec<u8>> {
        self.rx.try_recv().ok()
    }

    pub fn dropped_chunks(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

pub fn bounded_queue() -> (AudioSink, AudioSource) {
    let (tx, rx) = sync_channel(AUDIO_QUEUE_CHUNKS);
    let dropped = Arc::new(AtomicU64::new(0));
    (
        AudioSink {
            tx,
            dropped: dropped.clone(),
        },
        AudioSource { rx, dropped },
    )
}

struct PcmPipeline {
    channels: usize,
    resampler: Resampler,
    chunker: PcmChunker,
    sink: AudioSink,
}

impl PcmPipeline {
    fn new(sample_rate: u32, channels: u16, sink: AudioSink) -> Self {
        Self {
            channels: channels.max(1) as usize,
            resampler: Resampler::new(sample_rate, TARGET_SAMPLE_RATE),
            chunker: PcmChunker::new(),
            sink,
        }
    }

    fn push_samples<T>(&mut self, data: &[T])
    where
        T: Sample + Copy,
        f32: FromSample<T>,
    {
        let Self {
            channels,
            resampler,
            chunker,
            sink,
        } = self;
        for frame in data.chunks_exact(*channels) {
            let mut sum = 0.0f32;
            for sample in frame {
                sum += f32::from_sample(*sample);
            }
            let mono = sum / *channels as f32;
            resampler.push(mono, |value| {
                chunker.push_i16(to_i16(value), |chunk| sink.push(chunk));
            });
        }
    }

    fn take_tail(&mut self) -> Option<Vec<u8>> {
        self.chunker.take_tail()
    }
}

/// 一次识别会话的采集句柄；`finish` 释放设备并返回最后不足一块的 PCM。
pub struct AudioCapture {
    stream: Option<Stream>,
    pipeline: Arc<Mutex<PcmPipeline>>,
    errors: Arc<Mutex<Option<String>>>,
    summary: String,
}

impl AudioCapture {
    pub fn start(device_name: &str, sink: AudioSink) -> Result<Self, AsrError> {
        let host = cpal::default_host();
        let device = select_device(&host, device_name)?;
        let supported = device.default_input_config().map_err(|e| map_cpal_error(&e))?;
        let config: StreamConfig = supported.config();
        let sample_format = supported.sample_format();
        let summary = format!(
            "device={} rate={} channels={} format={sample_format}",
            device, config.sample_rate, config.channels
        );
        let pipeline = Arc::new(Mutex::new(PcmPipeline::new(config.sample_rate, config.channels, sink)));
        let errors: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let stream = build_stream(&device, &config, sample_format, &pipeline, &errors)?;
        stream.play().map_err(|e| map_cpal_error(&e))?;
        Ok(Self {
            stream: Some(stream),
            pipeline,
            errors,
            summary,
        })
    }

    pub fn summary(&self) -> &str {
        &self.summary
    }

    pub fn take_error(&self) -> Option<String> {
        self.errors.lock().ok().and_then(|mut g| g.take())
    }

    /// 停止并释放麦克风，返回最后不足 1280 字节的尾部 PCM（若有）。
    pub fn finish(mut self) -> Option<Vec<u8>> {
        if self.stream.take().is_some() {
            crate::speech::diag::log("audio", "device released");
        }
        let mut pipeline = self.pipeline.lock().unwrap_or_else(|e| e.into_inner());
        pipeline.take_tail()
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        if self.stream.take().is_some() {
            crate::speech::diag::log("audio", "device released");
        }
    }
}

fn select_device(host: &cpal::Host, wanted: &str) -> Result<cpal::Device, AsrError> {
    let wanted = wanted.trim();
    if wanted.is_empty() {
        return host
            .default_input_device()
            .ok_or_else(|| AsrError::audio("no default input device"));
    }
    let devices = host.input_devices().map_err(|e| map_cpal_error(&e))?;
    let mut case_insensitive = None;
    for device in devices {
        let name = device.to_string();
        let id = device.id().map(|id| id.to_string()).unwrap_or_default();
        if id == wanted || name == wanted {
            return Ok(device);
        }
        if id.eq_ignore_ascii_case(wanted) || name.eq_ignore_ascii_case(wanted) {
            case_insensitive = Some(device);
            break;
        }
    }
    case_insensitive.ok_or_else(|| AsrError::audio("selected input device not found"))
}

fn map_cpal_error(e: &cpal::Error) -> AsrError {
    use cpal::ErrorKind;
    let code = match e.kind() {
        ErrorKind::PermissionDenied => "not_allowed",
        _ => "audio_capture",
    };
    AsrError::new(code, format!("audio {:?}", e.kind()))
}

fn build_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    format: SampleFormat,
    pipeline: &Arc<Mutex<PcmPipeline>>,
    errors: &Arc<Mutex<Option<String>>>,
) -> Result<Stream, AsrError> {
    fn build<T>(
        device: &cpal::Device,
        config: &StreamConfig,
        pipeline: &Arc<Mutex<PcmPipeline>>,
        errors: &Arc<Mutex<Option<String>>>,
    ) -> Result<Stream, AsrError>
    where
        T: SizedSample + Copy,
        f32: FromSample<T>,
    {
        let p = pipeline.clone();
        let errs = errors.clone();
        let on_data = move |data: &[T], _: &_| {
            let mut guard = p.lock().unwrap_or_else(|e| e.into_inner());
            guard.push_samples(data);
        };
        let on_err = move |err: cpal::Error| {
            let mut guard = errs.lock().unwrap_or_else(|e| e.into_inner());
            if guard.is_none() {
                *guard = Some(format!("stream {:?}", err.kind()));
            }
        };
        device
            .build_input_stream::<T, _, _>(config.clone(), on_data, on_err, None)
            .map_err(|e| map_cpal_error(&e))
    }

    match format {
        SampleFormat::I8 => build::<i8>(device, config, pipeline, errors),
        SampleFormat::I16 => build::<i16>(device, config, pipeline, errors),
        SampleFormat::I32 => build::<i32>(device, config, pipeline, errors),
        SampleFormat::I64 => build::<i64>(device, config, pipeline, errors),
        SampleFormat::U8 => build::<u8>(device, config, pipeline, errors),
        SampleFormat::U16 => build::<u16>(device, config, pipeline, errors),
        SampleFormat::U32 => build::<u32>(device, config, pipeline, errors),
        SampleFormat::U64 => build::<u64>(device, config, pipeline, errors),
        SampleFormat::F32 => build::<f32>(device, config, pipeline, errors),
        SampleFormat::F64 => build::<f64>(device, config, pipeline, errors),
        other => Err(AsrError::audio(format!("unsupported sample format {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::audio::format::{CHUNK_BYTES, CHUNK_SAMPLES, TARGET_CHANNELS};

    #[test]
    fn stereo_48k_f32_to_mono_16k_s16le() {
        let (sink, source) = bounded_queue();
        let mut p = PcmPipeline::new(48_000, 2, sink);
        // 4800 帧 = 0.1s → 1600 个 16kHz 单声道采样 → 2 个完整块 + 320 样本尾。
        let input: Vec<f32> = (0..4800)
            .flat_map(|i| {
                let v = (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.5;
                [v, v]
            })
            .collect();
        p.push_samples(&input);
        let mut chunks = Vec::new();
        while let Some(c) = source.try_recv() {
            chunks.push(c);
        }
        assert_eq!(chunks.len(), 2);
        assert!(chunks.iter().all(|c| c.len() == CHUNK_BYTES));
        let tail = p.take_tail().expect("尾部必须保留");
        assert_eq!(tail.len(), (1600 - CHUNK_SAMPLES * 2) * 2);
        assert_eq!(source.dropped_chunks(), 0);
    }

    #[test]
    fn full_queue_drops_new_chunks_without_growing() {
        let (sink, source) = bounded_queue();
        for _ in 0..AUDIO_QUEUE_CHUNKS + 5 {
            sink.push(vec![0u8; CHUNK_BYTES]);
        }
        assert_eq!(source.dropped_chunks(), 5);
        let mut got = 0;
        while source.try_recv().is_some() {
            got += 1;
        }
        assert_eq!(got, AUDIO_QUEUE_CHUNKS);
        assert_eq!(TARGET_CHANNELS, 1);
    }

    #[test]
    fn missing_selected_device_is_an_audio_error() {
        let host = cpal::default_host();
        let err = select_device(&host, "__airsnip_missing_device__").unwrap_err();
        assert_eq!(err.code, "audio_capture");
    }

    /// 真实默认输入设备冒烟测试（需本机麦克风或虚拟输入设备）：
    /// `cargo test audio_real_input_captures_chunks -- --ignored --nocapture`
    #[test]
    #[ignore = "requires a real or virtual default input device"]
    fn audio_real_input_captures_chunks() {
        let ms: u64 = std::env::var("AIRSNIP_AUDIO_TEST_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1000);
        let (sink, source) = bounded_queue();
        let cap = AudioCapture::start("", sink).expect("open default input device");
        eprintln!("[audio-test] {}", cap.summary());
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let tail = cap.finish();
        let mut chunks = 0usize;
        let mut bytes = 0usize;
        while let Some(c) = source.try_recv() {
            chunks += 1;
            bytes += c.len();
        }
        let tail_bytes = tail.as_ref().map(Vec::len).unwrap_or(0);
        eprintln!(
            "[audio-test] chunks={chunks} bytes={} tail={tail_bytes} dropped={}",
            bytes,
            source.dropped_chunks()
        );
        assert!(chunks > 0 || tail_bytes > 0, "采集期间必须收到音频数据");
        assert!(chunks == 0 || bytes % 1280 == 0);
    }
}

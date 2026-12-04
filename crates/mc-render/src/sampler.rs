//! 离线采样器：把音色库里的 32 kHz MP3 采样解码成声音，按音高变速移调。
//!
//! 语义与 Music Composer Ⅱ 的 `sampler.py` 一致：
//! * 选样：鼓固定按 pitch 60 就近，等距取较低音高，跳过近静音采样；
//! * 变速：ratio = 采样率/输出率 × 2^((音高 − 采样音高)/12)；
//! * 织体：`one_shot` / 鼓放完整采样；`decay` 截到音符时长；`sustain` 在 25%–75% 区间交叉淡化循环；
//! * 首尾：3 ms 起音淡入，释放 15 ms（鼓）/ 70 ms（有音高）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use mc_core::timbres::{Bank, Timbre};

/// 解码后的一段音频（立体声 f32，原采样率）
pub struct DecodedSample {
    pub rate: u32,
    pub frames: Vec<[f32; 2]>,
}

impl DecodedSample {
    pub fn seconds(&self) -> f64 {
        self.frames.len() as f64 / self.rate.max(1) as f64
    }
}

/// 音色库 + 解码缓存
pub struct SampleBank {
    bank: &'static Bank,
    cache: Mutex<HashMap<String, Arc<DecodedSample>>>,
}

impl SampleBank {
    pub fn new(bank: &'static Bank) -> SampleBank {
        SampleBank { bank, cache: Mutex::new(HashMap::new()) }
    }

    pub fn bank(&self) -> &'static Bank {
        self.bank
    }

    pub fn has(&self, id: &str) -> bool {
        self.bank.get(id).is_some()
    }

    /// 解码（带缓存）；只按音色库内的相对路径取文件
    pub fn load(&self, file: &str) -> Result<Arc<DecodedSample>, String> {
        if let Some(s) = self.cache.lock().ok().and_then(|c| c.get(file).cloned()) {
            return Ok(s);
        }
        let timbre_sample = mc_core::timbres::TimbreSample { file: file.to_string(), ..Default::default() };
        let path = self.bank.sample_path(&timbre_sample)?;
        // MP3 走 symphonia；用户导入的 WAV 走自带解析器
        let sample = Arc::new(crate::import::decode_file(&path)?);
        if let Ok(mut c) = self.cache.lock() {
            // 简单容量控制：超过 240 个文件就清空重新积累
            if c.len() > 240 {
                c.clear();
            }
            c.insert(file.to_string(), sample.clone());
        }
        Ok(sample)
    }

    /// 生成一段声音：按音高与时长取样、变速、加包络；返回 44.1 kHz 立体声
    pub fn voice(&self, timbre: &Timbre, pitch: f64, seconds: f64, out_rate: f64) -> Result<Vec<[f32; 2]>, String> {
        let zone = timbre.select_sample(pitch).ok_or_else(|| format!("音色 {} 没有可用采样", timbre.id))?;
        let sample = self.load(&zone.file)?;
        let ratio = if timbre.is_drum {
            sample.rate as f64 / out_rate
        } else {
            (sample.rate as f64 / out_rate) * 2f64.powf((pitch - zone.pitch as f64) / 12.0)
        };
        let src_len = sample.frames.len();
        if src_len < 2 {
            return Ok(Vec::new());
        }
        let natural = (src_len as f64 / ratio).ceil().max(2.0) as usize;
        let one_shot = timbre.is_drum || timbre.envelope == "one_shot";
        let target = if one_shot { natural } else { (seconds.max(0.02) * out_rate).round().max(2.0) as usize };

        // 线性插值重采样
        let resample = |frames: usize| -> Vec<[f32; 2]> {
            let mut out = Vec::with_capacity(frames);
            for i in 0..frames {
                let pos = i as f64 * ratio;
                let idx = pos.floor() as usize;
                if idx + 1 >= src_len {
                    out.push([0.0, 0.0]);
                    continue;
                }
                let frac = (pos - idx as f64) as f32;
                let a = sample.frames[idx];
                let b = sample.frames[idx + 1];
                out.push([a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac]);
            }
            out
        };

        let mut sound = resample(natural.min(target).max(2));
        if timbre.envelope == "sustain" && !one_shot && target > sound.len() && src_len > 128 {
            // 25%–75% 区间交叉淡化循环，填满到目标时长
            sound = resample(natural);
            let start = sound.len() / 4;
            let end = sound.len() * 3 / 4;
            let segment: Vec<[f32; 2]> = sound[start..end].to_vec();
            let overlap = ((out_rate * 0.025) as usize).min(segment.len() / 4).max(1);
            let mut out = vec![[0f32; 2]; target];
            let head = end.min(sound.len());
            out[..head].copy_from_slice(&sound[..head]);
            let mut pos = head;
            while pos < target {
                let from = pos.saturating_sub(overlap);
                for k in 0..overlap.min(pos - from) {
                    let w = k as f32 / overlap as f32;
                    out[from + k][0] = out[from + k][0] * (1.0 - w) + segment[k][0] * w;
                    out[from + k][1] = out[from + k][1] * (1.0 - w) + segment[k][1] * w;
                }
                let count = (segment.len() - overlap).min(target - pos);
                if count == 0 {
                    break;
                }
                out[pos..pos + count].copy_from_slice(&segment[overlap..overlap + count]);
                pos += count;
            }
            sound = out;
        } else if sound.len() < target {
            let mut v = sound;
            v.resize(target, [0.0, 0.0]);
            sound = v;
        }

        // 起音 / 释音淡入淡出
        let attack = ((out_rate * 0.003) as usize).min(sound.len() / 2).max(1);
        for (i, f) in sound.iter_mut().enumerate().take(attack) {
            let w = i as f32 / attack as f32;
            f[0] *= w;
            f[1] *= w;
        }
        let release_s = if timbre.is_drum { 0.015 } else { 0.07 };
        let release = ((out_rate * release_s) as usize).min(sound.len() / 2).max(1);
        let n = sound.len();
        for i in 0..release {
            let w = i as f32 / release as f32;
            let f = &mut sound[n - 1 - i];
            f[0] *= w;
            f[1] *= w;
        }
        Ok(sound)
    }
}

/// 用 symphonia 解码 MP3 → 立体声 f32
pub fn decode_mp3(path: &std::path::Path) -> Result<DecodedSample, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("打开采样失败：{e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("采样格式无法识别：{e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or_else(|| "采样没有音轨".to_string())?;
    let track_id = track.id;
    let codec_params = track.codec_params.clone();
    let mut decoder = symphonia::default::get_codecs().make(&codec_params, &DecoderOptions::default()).map_err(|e| format!("采样解码器不可用：{e}"))?;
    let mut rate = codec_params.sample_rate.unwrap_or(32_000);
    let mut frames: Vec<[f32; 2]> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let spec = *decoded.spec();
        rate = spec.rate;
        let channels = spec.channels.count().max(1);
        let buf = sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        buf.copy_interleaved_ref(decoded);
        for chunk in buf.samples().chunks(channels) {
            let l = chunk[0];
            let r = if channels > 1 { chunk[1] } else { chunk[0] };
            if l.is_finite() && r.is_finite() {
                frames.push([l, r]);
            } else {
                frames.push([0.0, 0.0]);
            }
        }
    }
    if frames.is_empty() {
        return Err("采样解码为空".into());
    }
    Ok(DecodedSample { rate, frames })
}

/// 供测试：把一段声音的 RMS 与峰值算出来（不引入额外依赖）
pub fn stats(sound: &[[f32; 2]]) -> (f32, f32) {
    let mut peak = 0f32;
    let mut sum = 0f64;
    for f in sound {
        peak = peak.max(f[0].abs()).max(f[1].abs());
        sum += (f[0] as f64).powi(2) + (f[1] as f64).powi(2);
    }
    let rms = if sound.is_empty() { 0.0 } else { (sum / (sound.len() * 2) as f64).sqrt() as f32 };
    (peak, rms)
}

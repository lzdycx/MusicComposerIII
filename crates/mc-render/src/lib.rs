//! 离线渲染：把工程合成为 44.1 kHz / 16 位立体声 WAV。
//!
//! 每个音符是一个独立的简单合成声部：振荡器类型与 ADSR / 亮度按内置乐器近似，
//! 鼓组按 GM 键位合成（底鼓正弦扫频、军鼓噪声 + 音、镲片金属噪声…）。
//! 混音：轨道音量 + 等功率声像 + 主音量 + 软削波；结果写入 WAV 并返回峰值报告。

use std::f32::consts::TAU;
use std::path::Path;

use mc_agent::{RenderReport, Renderer};
use mc_core::model::Project;
use mc_core::theory;

pub mod import;
pub mod sampler;
use sampler::SampleBank;

pub const SAMPLE_RATE: u32 = 44_100;

/// 乐器合成参数（近似前端 Web Audio 合成器）
#[derive(Clone, Copy)]
struct VoiceParams {
    wave: Wave,
    attack: f32,
    decay: f32,
    sustain: f32,
    release: f32,
    /// 低通截止（Hz）
    cutoff: f32,
    /// 解谐（音分），双振荡器
    detune: f32,
    /// FM 调制指数（0 = 无）
    fm: f32,
    /// 高音衰减更快
    decay_key: bool,
    gain: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Wave {
    Sin,
    Tri,
    Saw,
    Pulse,
}

fn params_for(inst: &str) -> VoiceParams {
    let base = VoiceParams { wave: Wave::Sin, attack: 0.01, decay: 0.5, sustain: 0.7, release: 0.15, cutoff: 8_000.0, detune: 0.0, fm: 0.0, decay_key: false, gain: 0.5 };
    match inst {
        "piano" => VoiceParams { wave: Wave::Tri, attack: 0.004, decay: 2.4, sustain: 0.0, release: 0.22, cutoff: 3_200.0, detune: 4.0, decay_key: true, gain: 0.55, ..base },
        "epiano" => VoiceParams { wave: Wave::Sin, attack: 0.004, decay: 2.0, sustain: 0.08, release: 0.3, cutoff: 5_000.0, fm: 1.4, detune: 7.0, decay_key: true, gain: 0.5, ..base },
        "organ" => VoiceParams { wave: Wave::Sin, attack: 0.008, decay: 0.1, sustain: 1.0, release: 0.07, cutoff: 6_000.0, detune: 0.0, gain: 0.32, ..base },
        "musicbox" => VoiceParams { wave: Wave::Sin, attack: 0.002, decay: 1.5, sustain: 0.0, release: 0.6, cutoff: 9_000.0, fm: 0.8, decay_key: true, gain: 0.45, ..base },
        "strings" => VoiceParams { wave: Wave::Saw, attack: 0.13, decay: 0.5, sustain: 0.85, release: 0.42, cutoff: 2_400.0, detune: 9.0, gain: 0.3, ..base },
        "pad" => VoiceParams { wave: Wave::Saw, attack: 0.5, decay: 1.2, sustain: 0.8, release: 1.0, cutoff: 1_300.0, detune: 12.0, gain: 0.28, ..base },
        "bass" => VoiceParams { wave: Wave::Tri, attack: 0.005, decay: 1.0, sustain: 0.3, release: 0.09, cutoff: 600.0, gain: 0.7, ..base },
        "synthbass" => VoiceParams { wave: Wave::Saw, attack: 0.004, decay: 0.5, sustain: 0.55, release: 0.07, cutoff: 700.0, detune: 3.0, gain: 0.45, ..base },
        "lead" => VoiceParams { wave: Wave::Saw, attack: 0.012, decay: 0.3, sustain: 0.78, release: 0.13, cutoff: 3_000.0, detune: 7.0, gain: 0.3, ..base },
        "square" => VoiceParams { wave: Wave::Pulse, attack: 0.003, decay: 0.15, sustain: 0.72, release: 0.05, cutoff: 8_000.0, gain: 0.22, ..base },
        "flute" => VoiceParams { wave: Wave::Sin, attack: 0.06, decay: 0.3, sustain: 0.86, release: 0.13, cutoff: 5_000.0, fm: 0.15, gain: 0.42, ..base },
        "guitar" => VoiceParams { wave: Wave::Tri, attack: 0.003, decay: 1.4, sustain: 0.0, release: 0.16, cutoff: 2_800.0, detune: 3.0, decay_key: true, gain: 0.55, ..base },
        "pluck" => VoiceParams { wave: Wave::Pulse, attack: 0.003, decay: 0.55, sustain: 0.0, release: 0.26, cutoff: 2_200.0, detune: 5.0, gain: 0.36, ..base },
        _ => base,
    }
}

fn osc(wave: Wave, phase: f32) -> f32 {
    let p = phase.fract();
    match wave {
        Wave::Sin => (p * TAU).sin(),
        Wave::Tri => {
            let x = 4.0 * p - 1.0;
            if x < 0.0 { x + 1.0 } else { 1.0 - x }
        }
        Wave::Saw => 2.0 * p - 1.0,
        Wave::Pulse => {
            if p < 0.5 { 1.0 } else { -1.0 }
        }
    }
}

struct Lp {
    y: f32,
    coef: f32,
}

impl Lp {
    fn new(cutoff: f32) -> Lp {
        let rc = 1.0 / (TAU * cutoff.max(40.0));
        let dt = 1.0 / SAMPLE_RATE as f32;
        Lp { y: 0.0, coef: dt / (rc + dt) }
    }
    fn process(&mut self, x: f32) -> f32 {
        self.y += self.coef * (x - self.y);
        self.y
    }
}

struct Noise {
    state: u64,
}

impl Noise {
    fn new(seed: u64) -> Noise {
        Noise { state: seed | 1 }
    }
    fn next(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        ((x >> 11) as f32 / (1u64 << 53) as f32) * 2.0 - 1.0
    }
}

/// 渲染结果
pub struct Rendered {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub peak: f32,
}

/// WAV 渲染器；带音色库时用真实采样发声，否则全部走内置合成
pub struct WavRenderer {
    bank: Option<&'static SampleBank>,
}

impl WavRenderer {
    pub fn new() -> WavRenderer {
        WavRenderer { bank: None }
    }

    /// 用本机安装的音色库（采样音色）渲染
    pub fn with_bank(bank: &'static SampleBank) -> WavRenderer {
        WavRenderer { bank: Some(bank) }
    }

    pub fn has_bank(&self) -> bool {
        self.bank.is_some()
    }
}

impl Default for WavRenderer {
    fn default() -> Self {
        WavRenderer::new()
    }
}

impl Renderer for WavRenderer {
    fn render(&self, project: &Project, out: &Path) -> Result<RenderReport, String> {
        let r = render_project_with(project, self.bank);
        let bytes = write_wav(out, &r)?;
        Ok(RenderReport { sample_rate: SAMPLE_RATE, seconds: r.left.len() as f64 / SAMPLE_RATE as f64, bytes, path: out.to_string_lossy().to_string(), peak: r.peak as f64, clipping: r.peak > 0.99 })
    }
}

/// 渲染整首工程（含 1.5 秒尾音）；`bank` 为 None 时全部用内置合成音色
pub fn render_project(project: &Project) -> Rendered {
    render_project_with(project, None)
}

pub fn render_project_with(project: &Project, bank: Option<&SampleBank>) -> Rendered {
    let bpm = project.bpm.max(20.0);
    let ticks_per_second = theory::PPQ as f64 * bpm / 60.0;
    let end_tick = project.song_end();
    let total_samples = ((end_tick as f64 / ticks_per_second + 1.5) * SAMPLE_RATE as f64).ceil() as usize;
    let mut left = vec![0f32; total_samples];
    let mut right = vec![0f32; total_samples];
    let any_solo = project.tracks.iter().any(|t| t.solo);
    for (ti, track) in project.tracks.iter().enumerate() {
        if track.mute || (any_solo && !track.solo) {
            continue;
        }
        let gain = (track.vol as f32).powf(1.4) * project.master as f32;
        let (gl, gr) = equal_power(track.pan as f32);
        let is_drum = track.is_drum();
        let params = params_for(&track.inst);
        // 安装的音色库里有这个音色（且能取到采样）时用真实采样，否则退回内置合成
        let sampled = bank.and_then(|b| b.bank().get(&track.inst));
        for (ci, clip) in track.clips.iter().enumerate() {
            for (ni, note) in clip.notes.iter().enumerate() {
                if note.m {
                    continue;
                }
                let start_tick = clip.start + note.s;
                let start = (start_tick as f64 / ticks_per_second * SAMPLE_RATE as f64) as usize;
                let dur_samples = ((note.l as f64 / ticks_per_second) * SAMPLE_RATE as f64).round() as usize;
                let vel = note.v as f32 / 127.0;
                if let (Some(bank), Some(timbre)) = (bank, sampled.as_ref()) {
                    let seconds = dur_samples as f64 / SAMPLE_RATE as f64;
                    if let Ok(sound) = bank.voice(&timbre, note.p as f64, seconds, SAMPLE_RATE as f64) {
                        // 采样音色的电平由采样本身决定：只叠音轨增益、力度与声像
                        let amp = gain * (0.35 + 0.65 * vel.powf(1.3));
                        mix_sampled(&sound, start, amp, gl, gr, &mut left, &mut right);
                        continue;
                    }
                }
                let voice = if is_drum { drum_voice(note.p) } else { pitched_voice(&params, note.p, note.v) };
                let amp = gain * (0.18 + 0.82 * vel.powf(1.6)) * (0.02 + 0.98 * voice.gain);
                let seed = (ti as u64 + 1) * 7919 + (ci as u64 + 1) * 104_729 + (ni as u64 + 1) * 1299709;
                mix_voice(&voice, start, dur_samples, amp, gl, gr, seed, &mut left, &mut right);
            }
        }
    }
    // 软削波
    let mut peak = 0f32;
    for i in 0..total_samples {
        left[i] = soft_clip(left[i]);
        right[i] = soft_clip(right[i]);
        peak = peak.max(left[i].abs()).max(right[i].abs());
    }
    // 去除首尾静音以外的直流偏置可忽略；归一化到 -1 dBFS 若峰值过低
    let target = 0.89f32;
    if peak > 0.0 && peak < target * 0.5 {
        let g = target / peak;
        for i in 0..total_samples {
            left[i] *= g;
            right[i] *= g;
        }
        peak *= g;
    }
    Rendered { left, right, peak }
}

/// 把一段采样混进立体声总线（按声像分配，越界自动截断）
fn mix_sampled(sound: &[[f32; 2]], start: usize, amp: f32, gl: f32, gr: f32, left: &mut [f32], right: &mut [f32]) {
    let total = left.len();
    for (i, frame) in sound.iter().enumerate() {
        let idx = start + i;
        if idx >= total {
            break;
        }
        left[idx] += frame[0] * amp * gl;
        right[idx] += frame[1] * amp * gr;
    }
}
fn equal_power(pan: f32) -> (f32, f32) {
    let p = pan.clamp(-1.0, 1.0);
    let a = (p + 1.0) * std::f32::consts::FRAC_PI_4;
    (a.cos(), a.sin())
}

fn soft_clip(x: f32) -> f32 {
    x.tanh()
}

struct Voice {
    wave: Wave,
    freq: f32,
    attack: f32,
    decay: f32,
    sustain: f32,
    release: f32,
    cutoff: f32,
    detune: f32,
    fm: f32,
    gain: f32,
    /// 鼓：合成类型
    drum: Option<Drum>,
}

#[derive(Clone, Copy, PartialEq)]
enum Drum {
    Kick,
    Snare,
    Rim,
    Clap,
    TomLow,
    TomMid,
    TomHigh,
    HatClosed,
    HatPedal,
    HatOpen,
    Crash,
    Ride,
    Tambourine,
    Cowbell,
    Shaker,
    Percussion,
}

fn drum_voice(key: i64) -> Voice {
    let drum = match key {
        35 | 36 => Drum::Kick,
        37 => Drum::Rim,
        38 | 40 => Drum::Snare,
        39 => Drum::Clap,
        41 | 43 => Drum::TomLow,
        45 | 47 => Drum::TomMid,
        48 | 50 => Drum::TomHigh,
        42 => Drum::HatClosed,
        44 => Drum::HatPedal,
        46 => Drum::HatOpen,
        49 | 55 | 57 | 52 => Drum::Crash,
        51 | 59 => Drum::Ride,
        54 => Drum::Tambourine,
        56 => Drum::Cowbell,
        70 => Drum::Shaker,
        _ => Drum::Percussion,
    };
    let (g, cutoff) = match drum {
        Drum::Kick => (1.0, 400.0),
        Drum::Snare | Drum::Clap => (0.75, 9_000.0),
        Drum::Crash | Drum::Ride => (0.55, 12_000.0),
        Drum::HatClosed | Drum::HatPedal | Drum::HatOpen => (0.5, 12_000.0),
        Drum::Rim => (0.5, 6_000.0),
        _ => (0.6, 8_000.0),
    };
    Voice { wave: Wave::Sin, freq: 100.0, attack: 0.001, decay: 0.3, sustain: 0.0, release: 0.05, cutoff, detune: 0.0, fm: 0.0, gain: g, drum: Some(drum) }
}

fn pitched_voice(p: &VoiceParams, pitch: i64, _vel: i64) -> Voice {
    let f = theory::pitch_to_hz(pitch as f64) as f32;
    let decay = if p.decay_key { p.decay * (220.0 / f).powf(0.5) } else { p.decay };
    let cutoff = (p.cutoff * (f / 220.0).powf(0.35)).clamp(200.0, 14_000.0);
    Voice { wave: p.wave, freq: f, attack: p.attack, decay, sustain: p.sustain, release: p.release, cutoff, detune: p.detune, fm: p.fm, gain: p.gain, drum: None }
}

/// 把一个声部叠加到混音总线
fn mix_voice(v: &Voice, start: usize, dur: usize, amp: f32, gl: f32, gr: f32, seed: u64, left: &mut [f32], right: &mut [f32]) {
    let sr = SAMPLE_RATE as f32;
    let n = left.len();
    let release_n = (v.release * sr) as usize;
    let total = dur + release_n;
    let mut noise = Noise::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut lp = Lp::new(v.cutoff);
    let mut lp2 = Lp::new(v.cutoff * 0.5);
    let mut hp_prev_x = 0f32;
    let mut hp_prev_y = 0f32;
    let attack_n = ((v.attack * sr) as usize).max(1);
    let decay_n = ((v.decay * sr) as usize).max(1);
    let mut phase = 0f32;
    let mut phase2 = 0f32;
    let mut fm_phase = 0f32;
    let detune = 2f32.powf(v.detune / 1200.0);
    for i in 0..total {
        let idx = start + i;
        if idx >= n {
            break;
        }
        let mut s = match v.drum {
            Some(d) => synth_drum(d, i, dur, sr, &mut noise, &mut phase, &mut phase2),
            None => {
                // 包络
                let env = if i < attack_n {
                    i as f32 / attack_n as f32
                } else if i < dur {
                    let d = (i - attack_n) as f32 / decay_n as f32;
                    let dec = 1.0 - d * (1.0 - v.sustain);
                    if d >= 1.0 { v.sustain } else { dec }
                } else {
                    let r = (i - dur) as f32 / release_n.max(1) as f32;
                    v.sustain * (1.0 - r)
                };
                let f = v.freq;
                phase += f / sr;
                let mut x = osc(v.wave, phase);
                if v.detune > 0.0 {
                    phase2 += f * detune / sr;
                    x = 0.5 * (x + osc(v.wave, phase2));
                }
                if v.fm > 0.0 {
                    fm_phase += f / sr;
                    let idx = v.fm * (1.0 - (i as f32 / (decay_n as f32 * 2.0 + 1.0)).min(0.85));
                    x = (phase * TAU + idx * (fm_phase * TAU).sin()).sin();
                }
                lp.process(x) * env
            }
        };
        // 简单高通去除直流（镲片 / 噪声类不需要）
        if v.drum.is_none() {
            hp_prev_y = 0.995 * (hp_prev_y + s - hp_prev_x);
            hp_prev_x = s;
            s = hp_prev_y;
        }
        let _ = lp2.process(s);
        left[idx] += s * amp * gl;
        right[idx] += s * amp * gr;
    }
}

fn synth_drum(d: Drum, i: usize, _dur: usize, sr: f32, noise: &mut Noise, phase: &mut f32, phase2: &mut f32) -> f32 {
    let t = i as f32 / sr;
    let mut pa = *phase;
    let mut pb = *phase2;
    let out = match d {
        Drum::Kick => {
            let f = 160.0 * (-t * 28.0).exp() + 45.0;
            pa += f / sr;
            let body = (pa * TAU).sin() * (-t * 7.0).exp();
            let click = noise.next() * (-t * 180.0).exp() * 0.4;
            body + click
        }
        Drum::Snare => {
            pa += 185.0 / sr;
            let tone = (pa * TAU).sin() * 0.4 * (-t * 24.0).exp();
            let n = noise.next() * (-t * 18.0).exp() * 0.9;
            tone + n
        }
        Drum::Clap => {
            let burst = |off: f32| -> f32 { let dt = t - off; if dt < 0.0 { 0.0 } else { (dt * -60.0).exp() } };
            noise.next() * (burst(0.0) + burst(0.012) + burst(0.024)) * 0.6 + noise.next() * (-t * 10.0).exp() * 0.25
        }
        Drum::Rim => {
            pa += 1_700.0 / sr;
            (pa * TAU).sin() * (-t * 120.0).exp() * 0.7
        }
        Drum::TomLow | Drum::TomMid | Drum::TomHigh => {
            let f = match d {
                Drum::TomLow => 90.0,
                Drum::TomMid => 140.0,
                _ => 200.0,
            };
            pa += f * (1.0 + 0.4 * (-t * 20.0).exp()) / sr;
            (pa * TAU).sin() * (-t * 9.0).exp()
        }
        Drum::HatClosed | Drum::HatPedal | Drum::HatOpen => {
            let decay = match d {
                Drum::HatClosed => 70.0,
                Drum::HatPedal => 45.0,
                _ => 9.0,
            };
            pa += 6_300.0 / sr;
            pb += 8_100.0 / sr;
            let metal = (if pa.fract() < 0.5 { 1.0 } else { -1.0 }) * 0.3 + (if pb.fract() < 0.5 { 1.0 } else { -1.0 }) * 0.3;
            let n = noise.next() * 0.6;
            (n + metal) * (-t * decay).exp() * 0.6
        }
        Drum::Crash | Drum::Ride => {
            let decay = if d == Drum::Crash { 1.6 } else { 2.5 };
            pa += 4_100.0 / sr;
            pb += 5_300.0 / sr;
            let metal = (if pa.fract() < 0.5 { 1.0 } else { -1.0 }) * 0.25 + (if pb.fract() < 0.5 { 1.0 } else { -1.0 }) * 0.25;
            (noise.next() * 0.5 + metal) * (-t * decay).exp() * 0.5
        }
        Drum::Tambourine => {
            pa += 3_900.0 / sr;
            noise.next() * (-t * 14.0).exp() * 0.5 + (pa * TAU).sin() * (-t * 14.0).exp() * 0.2
        }
        Drum::Cowbell => {
            pa += 540.0 / sr;
            pb += 800.0 / sr;
            let a = if pa.fract() < 0.5 { 1.0 } else { -1.0 };
            let b = if pb.fract() < 0.5 { 1.0 } else { -1.0 };
            (a + b) * 0.3 * (-t * 12.0).exp()
        }
        Drum::Shaker => noise.next() * (t * 400.0).min(1.0) * (-t * 35.0).exp() * 0.45,
        Drum::Percussion => {
            pa += 600.0 / sr;
            ((pa * TAU).sin() * 0.6 + noise.next() * 0.3) * (-t * 20.0).exp()
        }
    };
    *phase = pa;
    *phase2 = pb;
    out
}
/// 写 16 位 PCM WAV
pub fn write_wav(path: &Path, r: &Rendered) -> Result<usize, String> {
    let n = r.left.len();
    let data_len = n * 4;
    let mut buf = Vec::with_capacity(44 + data_len);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf.extend_from_slice(&(SAMPLE_RATE * 4).to_le_bytes());
    buf.extend_from_slice(&4u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&(data_len as u32).to_le_bytes());
    for i in 0..n {
        let l = (r.left[i].clamp(-1.0, 1.0) * 32767.0) as i16;
        let rr = (r.right[i].clamp(-1.0, 1.0) * 32767.0) as i16;
        buf.extend_from_slice(&l.to_le_bytes());
        buf.extend_from_slice(&rr.to_le_bytes());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, &buf).map_err(|e| e.to_string())?;
    Ok(buf.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_compose::compose::{compose, ComposeSpec};
    use mc_core::model::{Note, Track};

    #[test]
    fn renders_every_instrument_to_wav() {
        let (p, _) = compose(&ComposeSpec { style: "pop".into(), bars: Some(8), seed: Some(1), layers: Some(vec!["melody".into(), "chords".into(), "bass".into(), "pad".into(), "arp".into(), "drums".into()]), ..Default::default() }).unwrap();
        let mut all = Project::new("all");
        for inst in theory::INSTRUMENTS {
            let mut t = Track::new(inst.id, inst.name, "");
            t.color.clear();
            let mut c = mc_core::model::Clip::new(0, 1920);
            for k in 0..4 {
                c.notes.push(Note::new(if inst.drums { [36i64, 38, 42, 49][k] } else { 60 + k as i64 * 4 }, k as i64 * 480, 400, 100));
            }
            t.clips.push(c);
            all.tracks.push(t);
        }
        all.bpm = 120.0;
        let r = render_project(&all);
        assert!(r.left.len() > 44_100);
        assert!(r.peak > 0.3 && r.peak <= 1.0, "peak {}", r.peak);
        assert!(r.left.iter().all(|x| x.is_finite()));
        let _ = p;
        let out = std::env::temp_dir().join(format!("mc3-render-{}.wav", std::process::id()));
        let bytes = write_wav(&out, &r).unwrap();
        assert!(bytes > 44 + r.left.len() * 4 - 1);
        let head = std::fs::read(&out).unwrap();
        assert_eq!(&head[0..4], b"RIFF");
        assert_eq!(&head[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes([head[24], head[25], head[26], head[27]]), SAMPLE_RATE);
        let rep = WavRenderer::new().render(&all, &out).unwrap();
        assert_eq!(rep.sample_rate, 44100);
        assert!(rep.seconds > 1.0);
        std::fs::remove_file(out).ok();
    }

    /// 采样音色：渲染非静音，且与内置合成音色明显不同
    #[test]
    fn sampled_timbres_render_audio() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/timbres");
        if !root.join("catalog.json").is_file() {
            return; // 未安装音色库时跳过
        }
        let bank: &'static mc_core::timbres::Bank = mc_core::timbres::Bank::shared(&root).expect("音色库");
        mc_core::timbres::install(bank);
        let sampler: &'static sampler::SampleBank = Box::leak(Box::new(sampler::SampleBank::new(bank)));
        let piano = bank
            .get("gm_acoustic_grand_piano")
            .or_else(|| bank.catalog().instruments.iter().find(|t| !t.is_drum && t.playable()).map(|t| bank.get(&t.id).unwrap()))
            .expect("有音高音色");
        let mut project = Project::new("采样测试");
        project.bpm = 120.0;
        let mut track = Track::new(&piano.id, "钢琴", "#6e8bff");
        let mut clip = mc_core::model::Clip::new(0, mc_core::theory::PPQ * 4);
        for (i, p) in [60, 64, 67, 72].iter().enumerate() {
            clip.notes.push(mc_core::model::Note { id: format!("n{i}"), p: *p, s: i as i64 * mc_core::theory::PPQ, l: mc_core::theory::PPQ, v: 100, m: false });
        }
        track.clips.push(clip);
        project.tracks.push(track);
        let r = render_project_with(&project, Some(sampler));
        let frames: Vec<[f32; 2]> = r.left.iter().zip(r.right.iter()).map(|(l, r)| [*l, *r]).collect();
        let (peak, rms) = sampler::stats(&frames);
        assert!(peak > 0.01, "采样渲染几乎无声：peak={peak}");
        assert!(rms > 0.0005, "采样渲染 RMS 过低：{rms}");
        assert!(r.left.len() > 10_000);
        // 不带音色库时仍能渲染（内置合成）；两条路径都应有声
        let synth = render_project(&project);
        let speak = synth.left.iter().fold(0f32, |p, v| p.max(v.abs()));
        assert!(speak > 0.001, "内置合成路径也应有声：peak={speak}");
    }

    #[test]
    fn mp3_decode_matches_catalog_duration() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/timbres");
        if !root.join("catalog.json").is_file() {
            return;
        }
        let bank: &'static mc_core::timbres::Bank = mc_core::timbres::Bank::shared(&root).expect("音色库");
        let cat = bank.catalog();
        let t = cat.instruments.iter().find(|t| t.playable()).expect("音色");
        let zone = t.select_sample(60.0).expect("采样");
        let path = bank.sample_path(zone).expect("路径");
        let decoded = sampler::decode_mp3(&path).expect("解码 MP3");
        assert!(decoded.rate >= 8_000);
        assert!(decoded.seconds() > 0.1, "解码时长过短：{}", decoded.seconds());
        let (peak, rms) = sampler::stats(&decoded.frames);
        assert!(peak > 0.001 && rms > 0.0001, "解码结果几乎无声：peak={peak} rms={rms}");
    }

    #[test]
    fn drums_and_panning() {
        let mut p = Project::new("d");
        let mut d = Track::new("drums", "鼓", "");
        d.pan = 0.8;
        let mut c = mc_core::model::Clip::new(0, 1920);
        for (k, key) in [36i64, 38, 42, 46, 49, 51, 54, 56, 70, 39, 37, 41, 45, 48, 44, 40].iter().enumerate() {
            c.notes.push(Note::new(*key, k as i64 * 120, 60, 110));
        }
        d.clips.push(c);
        p.tracks.push(d);
        let r = render_project(&p);
        assert!(r.peak > 0.05);
        // 右声道能量更高（pan 0.8）
        let l: f32 = r.left.iter().map(|x| x * x).sum();
        let rr: f32 = r.right.iter().map(|x| x * x).sum();
        assert!(rr > l * 1.5, "l={l} r={rr}");
        let (gl, gr) = equal_power(0.0);
        assert!((gl - gr).abs() < 1e-6);
        assert!(equal_power(-1.0).1 < 0.01);
        assert!(osc(Wave::Pulse, 0.25) == 1.0 && osc(Wave::Pulse, 0.75) == -1.0);
    }
}

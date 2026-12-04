//! 导入音色：分析用户提供的音频文件（MP3 / WAV），生成音色库条目需要的元数据。
//!
//! * [`decode_file`]：按扩展名分派——MP3 走 symphonia，WAV 走自带的 RIFF 解析器；
//! * [`probe`]：时长、峰值、声道，并用自相关估计根音（打击乐 / 噪声会得到 `None`）；
//! * [`pitch_from_name`]：从文件名里认出音名（`C4` / `A#2` / `p60` / `067.wav`），
//!   一组带音名的文件会被合成一个多采样音色。

use std::path::{Path, PathBuf};

use crate::sampler::{decode_mp3, DecodedSample};

/// 支持导入的音频扩展名（小写，不带点）
pub const AUDIO_EXTS: &[&str] = &["mp3", "wav"];

pub fn is_audio(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).map(|e| { let e = e.to_ascii_lowercase(); AUDIO_EXTS.contains(&e.as_str()) }).unwrap_or(false)
}

/// 按扩展名解码一个音频文件 → 立体声 f32（原采样率）
pub fn decode_file(path: &Path) -> Result<DecodedSample, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "mp3" => decode_mp3(path),
        "wav" => decode_wav(path),
        _ => Err(format!("不支持的采样格式：.{ext}（目前支持 MP3 / WAV）")),
    }
}

/// 一个文件的探测结果
#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub seconds: f64,
    pub peak: f64,
    pub rate: u32,
    pub channels: u32,
    /// 估计的根音（MIDI）；打击乐 / 噪声为 None
    pub root_pitch: Option<i64>,
    /// 根音估计的置信度 0–1
    pub confidence: f64,
}

/// 解码并分析一个音频文件
pub fn probe(path: &Path) -> Result<Probe, String> {
    let decoded = decode_file(path)?;
    let frames = &decoded.frames;
    let n = frames.len();
    let rate = decoded.rate.max(1);
    let mut peak = 0f32;
    let mut mono = Vec::with_capacity(n);
    for f in frames {
        peak = peak.max(f[0].abs()).max(f[1].abs());
        mono.push((f[0] + f[1]) * 0.5);
    }
    let (root_pitch, confidence) = detect_pitch(&mono, rate).map(|(p, c)| (Some(p), c)).unwrap_or((None, 0.0));
    Ok(Probe { seconds: n as f64 / rate as f64, peak: peak as f64, rate, channels: if n > 0 && frames[0][0] != frames[0][1] { 2 } else { 1 }, root_pitch, confidence })
}

/// 估计基频 → (MIDI 音高, 置信度)。
///
/// 取采样里靠前的最多 3 帧（每帧 2048 点）分别估计，至少两帧一致才认为有音高。
/// 每帧用 YIN 的累积均值归一化差值（CMNDF）找第一个显著谷：对低频平滑信号与谐波丰富的信号都稳健，
/// 不会把短滞后处接近 1 的自相关当成周期。
pub fn detect_pitch(mono: &[f32], rate: u32) -> Option<(i64, f64)> {
    const WIN: usize = 2048;
    if mono.len() < WIN / 2 || rate == 0 {
        return None;
    }
    let win = WIN.min(mono.len());
    // 取样靠前的位置（钢琴 / 拨弦类采样尾部很弱），最多 3 帧
    let starts: Vec<usize> = if mono.len() <= win {
        vec![0]
    } else {
        let span = mono.len() - win;
        [0usize, span / 4, span / 2].into_iter().filter(|s| *s + win <= mono.len()).collect()
    };
    let min_lag = ((rate as f64 / 2500.0).ceil() as usize).max(2);
    let max_lag = ((rate as f64 / 40.0).floor() as usize).min(win / 2);
    if max_lag <= min_lag {
        return None;
    }
    let mut votes: Vec<(i64, f64)> = Vec::new();
    for &start in &starts {
        if let Some(v) = yin_frame(&mono[start..start + win], rate, min_lag, max_lag) {
            votes.push(v);
        }
    }
    if votes.is_empty() {
        return None;
    }
    // 至少两帧一致（相差 ≤ 1 半音）；只有一帧有效时要求置信度较高
    votes.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    let (p0, c0) = votes[0];
    let agree = votes.iter().filter(|(p, _)| (p - p0).abs() <= 1).count();
    if !(agree >= 2 || c0 >= 0.75) {
        return None;
    }
    let agree: Vec<(i64, f64)> = votes.iter().filter(|(p, _)| (p - p0).abs() <= 1).copied().collect();
    let avg = agree.iter().map(|(p, _)| *p as f64).sum::<f64>() / agree.len() as f64;
    let conf = agree.iter().map(|(_, c)| *c).sum::<f64>() / agree.len() as f64;
    Some((avg.round() as i64, conf.min(1.0)))
}

/// 一帧的 YIN：d(τ) = Σ(x[i] − x[i+τ])²，累积均值归一化 d'(τ) = d(τ)·τ / Σ_{1..τ} d(j)；
/// 取第一个低于阈值的谷（再走到局部最小），抛物线插值；返回 (MIDI 音高, 置信度 0–1)
fn yin_frame(seg: &[f32], rate: u32, min_lag: usize, max_lag: usize) -> Option<(i64, f64)> {
    let win = seg.len();
    let mean = seg.iter().map(|x| *x as f64).sum::<f64>() / win as f64;
    let x: Vec<f64> = seg.iter().map(|s| *s as f64 - mean).collect();
    let half = win / 2;
    let e0: f64 = x[..half].iter().map(|v| v * v).sum();
    if (e0 / half as f64) < 1e-8 {
        return None;
    }
    // d(τ) = e0 + e1(τ) − 2·Σ x[i]x[i+τ]
    let mut d = vec![0f64; max_lag + 2];
    for lag in 0..=max_lag + 1 {
        let mut s = 0f64;
        for i in 0..half {
            s += x[i] * x[i + lag];
        }
        let e1: f64 = x[lag..lag + half].iter().map(|v| v * v).sum();
        d[lag] = (e0 + e1 - 2.0 * s) / e0;
    }
    // 累积均值归一化
    let mut cmndf = vec![1f64; max_lag + 2];
    let mut running = 0f64;
    for lag in 1..=max_lag + 1 {
        running += d[lag];
        cmndf[lag] = if running > 1e-12 { d[lag] * lag as f64 / running } else { 1.0 };
    }
    const THRESHOLD: f64 = 0.15;
    let mut tau = min_lag;
    while tau <= max_lag && cmndf[tau] >= THRESHOLD {
        tau += 1;
    }
    if tau > max_lag {
        // 没有低于阈值的谷：取全局最小，但要求足够低（否则是噪声 / 打击乐）
        let (best_tau, best) = (min_lag..=max_lag).map(|t| (t, cmndf[t])).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())?;
        if best > 0.3 {
            return None;
        }
        tau = best_tau;
    }
    // 走到局部最小
    while tau + 1 <= max_lag && cmndf[tau + 1] < cmndf[tau] {
        tau += 1;
    }
    // 抛物线插值细化
    let better = if tau > 0 && tau + 1 < cmndf.len() {
        let (y0, y1, y2) = (cmndf[tau - 1], cmndf[tau], cmndf[tau + 1]);
        let denom = y0 - 2.0 * y1 + y2;
        let delta = if denom.abs() > 1e-12 { 0.5 * (y0 - y2) / denom } else { 0.0 };
        tau as f64 + delta.clamp(-1.0, 1.0)
    } else {
        tau as f64
    };
    let f0 = rate as f64 / better;
    if !f0.is_finite() || f0 < 25.0 || f0 > 4200.0 {
        return None;
    }
    let midi = (69.0 + 12.0 * (f0 / 440.0).log2()).round() as i64;
    if !(12..=108).contains(&midi) {
        return None;
    }
    Some((midi, (1.0 - cmndf[tau]).clamp(0.0, 1.0)))
}

/// 从文件名里认出音名：`C4` / `A#2` / `Bb3` / `F#3 - soft` / `p60` / `067.wav`（MIDI 号）
pub fn pitch_from_name(name: &str) -> Option<i64> {
    let stem = Path::new(name).file_stem()?.to_str()?.to_ascii_lowercase();
    let bytes: Vec<char> = stem.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(pc) = match c {
            'c' => Some(0),
            'd' => Some(2),
            'e' => Some(4),
            'f' => Some(5),
            'g' => Some(7),
            'a' => Some(9),
            'b' => Some(11),
            _ => None,
        } {
            // 前一个字符不能是字母（避免把 "pad" 里的 a 当音名）
            if i > 0 && bytes[i - 1].is_ascii_alphabetic() {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            let mut acc = 0i64;
            if j < bytes.len() && bytes[j] == '#' {
                acc = 1;
                j += 1;
            } else if j < bytes.len() && bytes[j] == 'b' && j + 1 < bytes.len() && bytes[j + 1].is_ascii_digit() {
                acc = -1;
                j += 1;
            }
            let mut oct = String::new();
            while j < bytes.len() && (bytes[j].is_ascii_digit() || (oct.is_empty() && bytes[j] == '-')) {
                oct.push(bytes[j]);
                j += 1;
            }
            let oct: i64 = oct.parse().ok()?;
            let p = 12 * (oct + 1) + pc + acc;
            return if (0..=127).contains(&p) { Some(p) } else { None };
        }
        i += 1;
    }
    // 纯数字（或 p60 / note_060）：当作 MIDI 号
    let digits: String = stem.chars().filter(|c| c.is_ascii_digit() || *c == '_').collect::<String>().rsplit('_').next().unwrap_or("").to_string();
    if !digits.is_empty() && digits.len() <= 3 {
        if let Ok(p) = digits.parse::<i64>() {
            if (12..=108).contains(&p) {
                return Some(p);
            }
        }
    }
    None
}

/// 一条待写入音色库的导入结果：音色条目 + 采样来源（源文件 → 音色库内相对路径 `user/…`）
#[derive(Debug, Clone)]
pub struct ImportItem {
    pub timbre: mc_core::timbres::Timbre,
    pub sources: Vec<(PathBuf, String)>,
}

/// 导入选项
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// 强制按打击乐（无音高）导入；None = 按根音检测结果自动判断
    pub is_drum: Option<bool>,
    /// 强制指定根音（MIDI）；None = 自动检测
    pub root: Option<i64>,
    /// 音色名（单文件时用；文件夹默认用文件夹名）
    pub name: Option<String>,
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut last_underscore = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_underscore = false;
        } else if !last_underscore && !out.is_empty() {
            out.push('_');
            last_underscore = true;
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() { "sample".into() } else { out.chars().take(40).collect() }
}

/// 从文件名猜鼓件类别
pub fn guess_drum_class(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    let hit = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if hit(&["kick", "bd", "底鼓", "sub"]) { Some("kick") }
    else if hit(&["snare", "sd", "rim", "军鼓"]) { Some("snare") }
    else if hit(&["hat", "hh", "镲", "shaker", "沙锤", "tamb"]) { Some("hat") }
    else if hit(&["crash", "ride", "cymbal", "吊镲", "镲片"]) { Some("cymbal") }
    else if hit(&["tom", "嗵鼓", "conga", "bongo", "djembe"]) { Some("tom") }
    else if hit(&["clap", "拍手", "cowbell", "牛铃", "bell", "铃", "perc", "fx", " Impact".trim()]) { Some("unknown_percussion") }
    else { Some("unknown_percussion") }
}

fn envelope_for(is_drum: bool, seconds: f64) -> &'static str {
    if is_drum { "one_shot" } else if seconds > 1.2 { "sustain" } else { "decay" }
}

/// 扫描一个文件夹（或单个文件），生成音色库条目。
///
/// * 文件名带音名（`C4.wav` / `A#2.mp3` / `p60.wav`）的文件 ≥ 2 个时合成一个多采样音色；
/// * 其它情况每个文件一个音色：检测到根音 → 有音高（建议范围 ±7 半音），否则按打击单件导入；
/// * `taken` 用来避开已占用的 id（基础音色库里的 id 不能撞）。
pub fn scan(path: &Path, opts: &ImportOptions, taken: impl Fn(&str) -> bool) -> Result<Vec<ImportItem>, String> {
    let mut files: Vec<PathBuf> = Vec::new();
    if path.is_file() {
        files.push(path.to_path_buf());
    } else if path.is_dir() {
        collect_audio(path, 0, &mut files);
        files.sort();
    } else {
        return Err(format!("路径不存在：{}", path.display()));
    }
    files.retain(|f| is_audio(f));
    if files.is_empty() {
        return Err(format!("{} 里没有 MP3 / WAV 文件", path.display()));
    }
    let unique_id = |base: &str, taken: &dyn Fn(&str) -> bool| -> String {
        let mut id = format!("{}_{base}", mc_core::timbres::USER_BANK);
        let mut k = 2;
        while taken(&id) {
            id = format!("{}_{base}_{k}", mc_core::timbres::USER_BANK);
            k += 1;
        }
        id
    };
    let ext_of = |p: &Path| p.extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
    let stem_of = |p: &Path| p.file_stem().and_then(|s| s.to_str()).unwrap_or("sample").to_string();

    // ---- 多采样：大多数文件都带音名 ----
    let named: Vec<(PathBuf, i64)> = files.iter().filter_map(|f| pitch_from_name(&f.file_name().unwrap_or_default().to_string_lossy()).map(|p| (f.clone(), p))).collect();
    if named.len() >= 2 && named.len() * 2 >= files.len() && opts.root.is_none() {
        let base_name = opts.name.clone().or_else(|| path.file_name().map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| "导入音色".into());
        let id = unique_id(&slug(&base_name), &taken);
        let mut samples = Vec::new();
        let mut sources = Vec::new();
        let mut seconds = 0.0;
        let mut unpitched = 0usize;
        for (f, p) in &named {
            let pr = probe(f)?;
            if pr.root_pitch.is_none() {
                unpitched += 1;
            }
            seconds += pr.seconds;
            let rel = format!("{}/{}/{}", mc_core::timbres::USER_FILE_PREFIX.trim_end_matches('/'), id, f.file_name().unwrap().to_string_lossy());
            if samples.iter().any(|s: &mc_core::timbres::TimbreSample| s.pitch == *p) {
                continue;
            }
            let bytes = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
            samples.push(mc_core::timbres::TimbreSample { pitch: *p, file: rel.clone(), duration_seconds: (pr.seconds * 10_000.0).round() / 10_000.0, peak: (pr.peak.max(0.0001) * 10_000.0).round() / 10_000.0, bytes, sha256: String::new() });
            sources.push((f.clone(), rel));
        }
        if samples.len() >= 2 {
            samples.sort_by_key(|s| s.pitch);
            let lo = samples.first().unwrap().pitch;
            let hi = samples.last().unwrap().pitch;
            let is_drum = opts.is_drum.unwrap_or(false);
            let avg = seconds / named.len() as f64;
            let description = format!(
                "从 {} 导入的多采样音色：{} 个采样覆盖 {}–{}{}。",
                path.display(),
                samples.len(),
                mc_core::theory::note_name(lo as f64),
                mc_core::theory::note_name(hi as f64),
                if unpitched > 0 { format!("（{unpitched} 个文件没有检测到明确音高，按文件名音名放置）") } else { String::new() }
            );
            let timbre = mc_core::timbres::Timbre {
                id,
                name: base_name,
                source_name: path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                category: if is_drum { "导入鼓组" } else { "导入乐器" }.into(),
                description,
                caution: if is_drum { "不同琴键对应不同鼓件，音高无意义".into() } else { String::new() },
                genres: vec!["user".into()],
                is_drum,
                drum: if is_drum { Some("unknown_percussion".into()) } else { None },
                vocal: false,
                envelope: envelope_for(is_drum, avg).into(),
                recommended_range: vec![lo, hi],
                license: "user-import".into(),
                license_url: String::new(),
                attribution: "用户自行导入".into(),
                source_url: String::new(),
                modifications: String::new(),
                source_kind: "user".into(),
                role: if is_drum { "drums".into() } else { "lead".into() },
                tags: vec!["imported".into()],
                samples,
            };
            return Ok(vec![ImportItem { timbre, sources }]);
        }
    }

    // ---- 每个文件一个音色 ----
    let single = files.len() == 1;
    let mut out = Vec::new();
    for f in files {
        let pr = probe(&f)?;
        let stem = stem_of(&f);
        let ext = ext_of(&f);
        let is_drum = opts.is_drum.unwrap_or(pr.root_pitch.is_none());
        let detected = pr.root_pitch;
        let root = opts.root.or(detected).unwrap_or(60).clamp(0, 127);
        let id = unique_id(&slug(if single { opts.name.as_deref().unwrap_or(&stem) } else { &stem }), &taken);
        let rel = format!("{}{}.{}", mc_core::timbres::USER_FILE_PREFIX, id, ext);
        let bytes = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
        let name = if single { opts.name.clone().unwrap_or(stem.clone()) } else { stem.clone() };
        let description = format!(
            "从 {} 导入：{}，{} 秒{}。",
            f.display(),
            if is_drum { "打击单件（无音高）".to_string() } else { format!("根音 {}", mc_core::theory::note_name(root as f64)) },
            format!("{:.2}", pr.seconds),
            match (opts.root, detected) {
                (Some(_), _) => "（根音由用户指定）".to_string(),
                (None, Some(_)) => "（根音自动检测）".to_string(),
                (None, None) if !is_drum => "（未检测到音高，按默认 C4 处理）".to_string(),
                _ => String::new(),
            }
        );
        let timbre = mc_core::timbres::Timbre {
            id,
            name,
            source_name: f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            category: if is_drum { "导入打击乐" } else { "导入乐器" }.into(),
            description,
            caution: if is_drum { "所有琴键播放同一声音，音高无意义".into() } else { String::new() },
            genres: vec!["user".into()],
            is_drum,
            drum: if is_drum { guess_drum_class(&stem).map(str::to_string) } else { None },
            vocal: false,
            envelope: envelope_for(is_drum, pr.seconds).into(),
            recommended_range: if is_drum { vec![root, root] } else { vec![(root - 7).max(0), (root + 7).min(127)] },
            license: "user-import".into(),
            license_url: String::new(),
            attribution: "用户自行导入".into(),
            source_url: String::new(),
            modifications: String::new(),
            source_kind: "user".into(),
            role: if is_drum { "drums".into() } else { "lead".into() },
            tags: vec!["imported".into()],
            samples: vec![mc_core::timbres::TimbreSample { pitch: root, file: rel.clone(), duration_seconds: (pr.seconds * 10_000.0).round() / 10_000.0, peak: (pr.peak.max(0.0001) * 10_000.0).round() / 10_000.0, bytes, sha256: String::new() }],
        };
        out.push(ImportItem { timbre, sources: vec![(f, rel)] });
    }
    Ok(out)
}

/// 递归收集音频文件（最多 3 层）
fn collect_audio(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 3 {
                collect_audio(&p, depth + 1, out);
            }
        } else if is_audio(&p) {
            out.push(p);
        }
    }
}

/// 自带的 RIFF/WAVE 解析器（PCM 8/16/24/32 位、IEEE float 32/64 位，1–2 声道）→ 立体声 f32
pub fn decode_wav(path: &Path) -> Result<DecodedSample, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("打开采样失败：{e}"))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("不是 WAV 文件（缺少 RIFF/WAVE 头）".into());
    }
    let mut pos = 12usize;
    let mut rate = 0u32;
    let mut channels = 0u32;
    let mut bits = 0u16;
    let mut format = 0u16;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        let body = pos + 8;
        if body + size > bytes.len() {
            break;
        }
        let chunk = &bytes[body..body + size];
        match id {
            b"fmt " if chunk.len() >= 16 => {
                format = u16::from_le_bytes([chunk[0], chunk[1]]);
                channels = u16::from_le_bytes([chunk[2], chunk[3]]) as u32;
                rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                bits = u16::from_le_bytes([chunk[14], chunk[15]]);
            }
            b"data" => data = Some(chunk),
            _ => {}
        }
        pos = body + size + (size & 1);
    }
    let data = data.ok_or("WAV 缺少 data 块")?;
    if rate == 0 || channels == 0 || channels > 2 {
        return Err(format!("WAV 头无效：{channels} 声道 {rate} Hz"));
    }
    // WAVE_FORMAT_EXTENSIBLE（0xFFFE）：按位深判断整型 / 浮点
    let is_float = matches!(format, 3 | 65534) && matches!(bits, 32 | 64);
    let bytes_per_sample = (bits / 8).max(1) as usize;
    let frame_bytes = bytes_per_sample * channels as usize;
    if frame_bytes == 0 || bits == 0 || (bits % 8 != 0) {
        return Err(format!("WAV 位深不支持：{bits} 位"));
    }
    let mut frames = Vec::with_capacity(data.len() / frame_bytes.max(1));
    let read_int = |b: &[u8]| -> f32 {
        match b.len() {
            1 => (b[0] as f32 - 128.0) / 128.0,
            2 => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
            3 => {
                let v = ((b[2] as i32) << 16 | (b[1] as i32) << 8 | b[0] as i32) << 8 >> 8;
                v as f32 / 8388608.0
            }
            4 => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2147483648.0,
            _ => 0.0,
        }
    };
    let read_float = |b: &[u8]| -> f32 {
        match b.len() {
            4 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            8 => f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32,
            _ => 0.0,
        }
    };
    let mut f = data.chunks_exact(frame_bytes);
    while let Some(frame) = f.next() {
        let s0 = &frame[..bytes_per_sample];
        let l = if is_float { read_float(s0) } else { read_int(s0) };
        let r = if channels == 2 { let s1 = &frame[bytes_per_sample..2 * bytes_per_sample]; if is_float { read_float(s1) } else { read_int(s1) } } else { l };
        frames.push([if l.is_finite() { l } else { 0.0 }, if r.is_finite() { r } else { 0.0 }]);
    }
    if frames.is_empty() {
        return Err("WAV 没有音频数据".into());
    }
    Ok(DecodedSample { rate, frames })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_from_names() {
        assert_eq!(pitch_from_name("C4.mp3"), Some(60));
        assert_eq!(pitch_from_name("A#2.wav"), Some(46));
        assert_eq!(pitch_from_name("Bb3 - soft.wav"), Some(58));
        assert_eq!(pitch_from_name("F#3.wav"), Some(54));
        assert_eq!(pitch_from_name("p60.wav"), Some(60));
        assert_eq!(pitch_from_name("067.wav"), Some(67));
        assert_eq!(pitch_from_name("kick.mp3"), None);
        assert_eq!(pitch_from_name("pad_2.wav"), None, "pad 里的 a 不是音名");
        assert_eq!(pitch_from_name("snare.wav"), None);
    }

    #[test]
    fn detects_sine_pitch_and_rejects_noise() {
        let rate = 32_000u32;
        for &(midi, name) in &[(48i64, "C3"), (69, "A4"), (84, "C6")] {
            let f = 440.0 * 2f64.powf((midi - 69) as f64 / 12.0);
            let n = (rate as f64 * 0.6) as usize;
            let mono: Vec<f32> = (0..n).map(|i| (2.0 * std::f64::consts::PI * f * i as f64 / rate as f64).sin() as f32 * 0.5).collect();
            let (p, c) = detect_pitch(&mono, rate).unwrap_or_else(|| panic!("{name} 应检测到音高"));
            assert!((p - midi).abs() <= 1, "{name}: 得到 {p}（置信 {c:.2}）");
        }
        // 白噪声：没有周期性
        let mut seed = 12345u64;
        let noise: Vec<f32> = (0..40_000)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((seed >> 33) as f32 / 2f32.powi(31)) - 1.0
            })
            .collect();
        assert!(detect_pitch(&noise, rate).is_none(), "噪声不应有音高");
    }

    #[test]
    fn detects_pitch_on_real_catalog_samples() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/timbres");
        if !root.join("catalog.json").is_file() {
            return;
        }
        let bank = mc_core::timbres::Bank::open(&root).expect("音色库");
        let cat = bank.catalog();
        // 有音高的钢琴采样：检测值应与目录标注的音高一致（±1 半音）
        let piano = cat.get("gm_acoustic_grand_piano").or_else(|| cat.instruments.iter().find(|t| !t.is_drum && t.samples.len() > 8).map(|t| cat.get(&t.id).unwrap())).expect("多采样钢琴");
        let mut checked = 0;
        for zone in piano.samples.iter().filter(|s| (48..=84).contains(&s.pitch)).take(4) {
            let path = bank.sample_path(zone).expect("采样路径");
            let p = probe(&path).expect("探测");
            let got = p.root_pitch.unwrap_or_else(|| panic!("{} 应检测到音高", zone.file));
            assert!((got - zone.pitch).abs() <= 1, "{} 标注 {} 检测到 {}（置信 {:.2}）", zone.file, zone.pitch, got, p.confidence);
            checked += 1;
        }
        assert!(checked >= 2, "钢琴采样数量不足");
        // 鼓件（底鼓 / 军鼓）：不应检测到音高
        let mut drums = 0;
        for t in cat.instruments.iter().filter(|t| t.is_drum && matches!(t.drum.as_deref(), Some("kick") | Some("snare") | Some("hat"))).take(6) {
            let Some(zone) = t.samples.first() else { continue };
            let path = bank.sample_path(zone).expect("鼓采样路径");
            let p = probe(&path).expect("探测鼓");
            assert!(p.root_pitch.is_none(), "鼓件 {} 不该有音高，却检测到 {:?}（置信 {:.2}）", t.id, p.root_pitch, p.confidence);
            drums += 1;
        }
        assert!(drums >= 3, "鼓件数量不足");
    }

    #[test]
    fn wav_decoder_roundtrip() {
        // 手工拼一个 16 位单声道 WAV：440 Hz，0.2 秒
        let rate = 32_000u32;
        let n = (rate as usize) / 5;
        let mut data = Vec::new();
        for i in 0..n {
            let v = (2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64).sin() * 8000.0;
            data.extend_from_slice(&(v as i16).to_le_bytes());
        }
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let dir = std::env::temp_dir().join(format!("mc3-wav-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("A4.wav");
        std::fs::write(&path, &wav).unwrap();
        let decoded = decode_wav(&path).expect("解码 WAV");
        assert_eq!(decoded.rate, rate);
        assert!((decoded.seconds() - 0.2).abs() < 0.01);
        let p = probe(&path).expect("探测");
        assert!((p.peak - 0.24).abs() < 0.02, "peak={}", p.peak);
        assert_eq!(p.root_pitch, Some(69), "根音应为 A4");
        assert_eq!(pitch_from_name("A4.wav"), Some(69));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(decode_wav(Path::new("不存在的文件.wav")).is_err());
    }
}

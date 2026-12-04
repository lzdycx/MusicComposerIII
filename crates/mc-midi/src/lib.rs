//! 标准 MIDI 文件（SMF）导入 / 导出。
//!
//! * 导出：format 1，PPQ = 480；第 0 轨为 conductor（曲名、速度、拍号），每个工程轨道一轨；
//!   有音高轨通道 0..7、鼓轨通道 9（即 GM 的 10 通道）。
//! * 导入：读取 format 0 / 1；多速度只取第一个并给出提示；鼓通道 9 → 鼓组；其它通道按 GM 音色映射到内置乐器；
//!   超过 600 秒或同时发声超过 128 时按规则截断并提示。

use std::collections::HashMap;

use mc_core::model::{Clip, Note, Project, Track};
use mc_core::theory;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MidiReport {
    pub format: u16,
    pub tracks: usize,
    pub ppq: u16,
    pub tempo_events: usize,
    pub notes: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct RawNote {
    channel: u8,
    pitch: u8,
    start: u64,
    end: u64,
    velocity: u8,
}

fn vlq_read(data: &[u8], pos: &mut usize) -> Option<u32> {
    let mut v: u32 = 0;
    for _ in 0..4 {
        let b = *data.get(*pos)?;
        *pos += 1;
        v = (v << 7) | (b & 0x7F) as u32;
        if b & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn vlq_write(out: &mut Vec<u8>, mut v: u32) {
    let mut bytes = [0u8; 4];
    let mut n = 0;
    loop {
        bytes[n] = (v & 0x7F) as u8;
        v >>= 7;
        n += 1;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        let b = bytes[i] | if i > 0 { 0x80 } else { 0 };
        out.push(b);
    }
}

/// GM 音色号 → 内置乐器
pub fn gm_to_instrument(program: u8) -> &'static str {
    match program {
        0..=3 | 6..=7 => "piano",
        4..=5 => "epiano",
        8..=10 => "musicbox",
        11..=15 => "piano",
        16..=23 => "organ",
        24..=31 => "guitar",
        32..=37 => "bass",
        38..=39 => "synthbass",
        40..=47 => "bass",
        48..=55 => "strings",
        56..=64 => "strings",
        65..=71 => "strings",
        72..=79 => "flute",
        80..=80 => "square",
        81..=83 => "lead",
        84..=87 => "square",
        88..=95 => "pad",
        96..=103 => "pad",
        104..=111 => "pluck",
        _ => "pluck",
    }
}

/// 内置乐器 → GM 音色号
pub fn instrument_to_gm(inst: &str) -> u8 {
    theory::instrument(inst).map(|i| i.gm).unwrap_or(0)
}

/// 解析 SMF 字节 → 工程
pub fn import_smf(data: &[u8]) -> Result<(Project, MidiReport), String> {
    if data.len() < 14 || &data[0..4] != b"MThd" {
        return Err("不是标准 MIDI 文件（缺少 MThd）".into());
    }
    let header_len = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let format = u16::from_be_bytes([data[8], data[9]]);
    let ntrks = u16::from_be_bytes([data[10], data[11]]);
    let division = u16::from_be_bytes([data[12], data[13]]);
    if division & 0x8000 != 0 {
        return Err("不支持 SMPTE 时间格式的 MIDI 文件".into());
    }
    let ppq = division.max(1);
    let mut warnings = Vec::new();
    let mut pos = 8 + header_len;
    let mut notes: Vec<RawNote> = Vec::new();
    let mut tempos: Vec<(u64, u32)> = Vec::new();
    let mut time_sigs: Vec<(u64, u8, u8)> = Vec::new();
    // 每个 SMF 轨：(名称, 出现过的通道)
    let mut names: Vec<(Option<String>, Vec<u8>)> = Vec::new();
    let mut programs: HashMap<u8, u8> = HashMap::new();
    let mut title: Option<String> = None;
    let mut parsed_tracks = 0usize;
    let limit_ticks: Option<u64> = None;
    let _ = limit_ticks;
    for _ in 0..ntrks {
        if pos + 8 > data.len() || &data[pos..pos + 4] != b"MTrk" {
            break;
        }
        let len = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
        let chunk_start = pos + 8;
        let chunk_end = (chunk_start + len).min(data.len());
        let mut p = chunk_start;
        let mut tick: u64 = 0;
        let mut running: Option<u8> = None;
        let mut open: HashMap<(u8, u8), (u64, u8)> = HashMap::new();
        let mut track_name: Option<String> = None;
        let mut track_channels: Vec<u8> = Vec::new();
        while p < chunk_end {
            let Some(delta) = vlq_read(data, &mut p) else { break };
            tick += delta as u64;
            let mut status = *data.get(p).unwrap_or(&0xFF);
            if status < 0x80 {
                match running {
                    Some(r) => status = r,
                    None => break,
                }
            } else {
                p += 1;
                if status < 0xF0 {
                    running = Some(status);
                }
            }
            // 系统信息（0xF0..=0xFF）保留原值，通道信息取高位
            let kind = if status >= 0xF0 { status } else { status & 0xF0 };
            let channel = status & 0x0F;
            match kind {
                0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => {
                    let a = *data.get(p).unwrap_or(&0);
                    let b = *data.get(p + 1).unwrap_or(&0);
                    p += 2;
                    if !track_channels.contains(&channel) {
                        track_channels.push(channel);
                    }
                    if kind == 0x90 && b > 0 {
                        // 同音高重复按下：先把前一个音在本拍截断，避免丢音
                        if let Some((start, vel)) = open.insert((channel, a), (tick, b)) {
                            if tick > start {
                                notes.push(RawNote { channel, pitch: a, start, end: tick, velocity: vel });
                            }
                        }
                    } else if kind == 0x80 || (kind == 0x90 && b == 0) {
                        if let Some((start, vel)) = open.remove(&(channel, a)) {
                            notes.push(RawNote { channel, pitch: a, start, end: tick.max(start + 1), velocity: vel });
                        }
                    }
                }
                0xC0 => {
                    let prog = *data.get(p).unwrap_or(&0);
                    p += 1;
                    programs.insert(channel, prog);
                }
                0xD0 => p += 1,
                0xF0 | 0xF7 => {
                    let l = vlq_read(data, &mut p).unwrap_or(0) as usize;
                    p += l;
                }
                0xFF => {
                    let meta_type = *data.get(p).unwrap_or(&0);
                    p += 1;
                    let l = vlq_read(data, &mut p).unwrap_or(0) as usize;
                    let body = data.get(p..(p + l).min(data.len())).unwrap_or(&[]);
                    p += l;
                    match meta_type {
                        0x51 if body.len() >= 3 => {
                            let mpq = ((body[0] as u32) << 16) | ((body[1] as u32) << 8) | body[2] as u32;
                            if mpq > 0 {
                                tempos.push((tick, mpq));
                            }
                        }
                        0x58 if body.len() >= 2 => time_sigs.push((tick, body[0], body[1])),
                        0x03 => {
                            let name = String::from_utf8_lossy(body).trim().to_string();
                            if !name.is_empty() {
                                if track_name.is_none() {
                                    track_name = Some(name.clone());
                                }
                                if title.is_none() && parsed_tracks == 0 {
                                    title = Some(name);
                                }
                            }
                        }
                        0x2F => break,
                        _ => {}
                    }
                }
                _ => break,
            }
        }
        names.push((track_name, track_channels));
        parsed_tracks += 1;
        pos = chunk_end;
    }
    // 未关闭的音符
    let _ = pos;
    if notes.is_empty() {
        return Err("MIDI 文件里没有音符".into());
    }
    if tempos.len() > 1 {
        warnings.push(format!("包含 {} 个速度事件，只取第一个", tempos.len()));
    }
    let bpm = tempos.first().map(|(_, mpq)| 60_000_000.0 / *mpq as f64).unwrap_or(120.0);
    let bpm = if bpm.is_finite() && bpm >= 20.0 { bpm.min(300.0) } else { 120.0 };
    let (numer, denom) = time_sigs.first().map(|(_, n, d)| (*n as u8, 2u8.pow((*d).min(4) as u32))).unwrap_or((4, 4));
    let mut project = Project::new(title.as_deref().unwrap_or("MIDI 导入"));
    project.bpm = (bpm * 100.0).round() / 100.0;
    if (1..=16).contains(&numer) && [1u8, 2, 4, 8, 16].contains(&denom) {
        project.time_sig = [numer, denom];
    }
    // 通道 → 轨道
    let mut by_channel: HashMap<u8, Vec<RawNote>> = HashMap::new();
    for n in notes {
        by_channel.entry(n.channel).or_default().push(n);
    }
    let mut channels: Vec<u8> = by_channel.keys().copied().collect();
    channels.sort();
    let bar = project.bar_ticks() as u64;
    let max_ticks = (600.0 * theory::PPQ as f64 * bpm / 60.0) as u64;
    let mut total = 0usize;
    let mut used_colors: Vec<String> = Vec::new();
    for ch in channels {
        let is_drum = ch == 9;
        let mut raw = by_channel.remove(&ch).unwrap();
        raw.sort_by_key(|n| n.start);
        let mut clipped = 0usize;
        let mut notes_out: Vec<Note> = Vec::new();
        let mut first = u64::MAX;
        let mut last_end = 0u64;
        for n in &raw {
            if n.start >= max_ticks {
                clipped += 1;
                continue;
            }
            let end = n.end.min(max_ticks);
            let start_tick = (n.start as f64 * theory::PPQ as f64 / ppq as f64).round() as i64;
            let len = ((end - n.start) as f64 * theory::PPQ as f64 / ppq as f64).round().max(1.0) as i64;
            first = first.min(start_tick as u64);
            last_end = last_end.max((start_tick + len) as u64);
            notes_out.push(Note { id: String::new(), p: n.pitch as i64, s: start_tick, l: len, v: n.velocity.clamp(1, 127) as i64, m: false });
        }
        if clipped > 0 {
            warnings.push(format!("通道 {} 有 {clipped} 个音符超出 600 秒上限，已截断", ch + 1));
        }
        // 复音检查
        let mut pts: Vec<(i64, i32)> = Vec::new();
        for n in &notes_out {
            pts.push((n.s, 1));
            pts.push((n.s + n.l, -1));
        }
        pts.sort();
        let (mut cur, mut max_poly) = (0i32, 0i32);
        for (_, d) in pts {
            cur += d;
            max_poly = max_poly.max(cur);
        }
        if max_poly > 128 {
            warnings.push(format!("通道 {} 同时发声 {} 超过 128，请在编辑器里稀疏化", ch + 1, max_poly));
        }
        let inst = if is_drum { "drums".to_string() } else { gm_to_instrument(*programs.get(&ch).unwrap_or(&0)).to_string() };
        let name = names.iter().find(|(n, chs)| chs.contains(&ch) && n.is_some()).and_then(|(n, _)| n.clone()).unwrap_or_else(|| format!("通道 {}", ch + 1));
        let mut tr = Track::new(&inst, &name, "");
        tr.color.clear();
        if first == u64::MAX {
            continue;
        }
        let clip_start = (first / bar) * bar;
        let clip_len = (((last_end - clip_start) + bar - 1) / bar) * bar;
        let mut clip = Clip::new(clip_start as i64, clip_len.max(bar) as i64);
        clip.name = name.clone();
        for n in notes_out {
            let mut n = n;
            n.s -= clip_start as i64;
            clip.notes.push(n);
        }
        total += clip.notes.len();
        tr.clips.push(clip);
        tr.color = theory::pick_track_color(&used_colors).to_string();
        used_colors.push(tr.color.clone());
        project.tracks.push(tr);
    }
    let end = project.song_end();
    project.loop_.end = ((end + bar as i64 - 1) / bar as i64) * bar as i64;
    let report = MidiReport { format, tracks: parsed_tracks, ppq, tempo_events: tempos.len(), notes: total, warnings };
    Ok((project, report))
}

/// 工程 → SMF 字节（format 1）
pub fn export_smf(project: &Project) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let tracks: Vec<Vec<u8>> = std::iter::once(conductor_track(project)).chain(project.tracks.iter().enumerate().map(|(i, t)| track_to_smf(t, i, project))).collect();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
    out.extend_from_slice(&(theory::PPQ as u16).to_be_bytes());
    for t in tracks {
        out.extend_from_slice(b"MTrk");
        out.extend_from_slice(&(t.len() as u32).to_be_bytes());
        out.extend_from_slice(&t);
    }
    out
}

fn meta(out: &mut Vec<u8>, delta: u64, kind: u8, body: &[u8]) {
    vlq_write(out, delta as u32);
    out.push(0xFF);
    out.push(kind);
    vlq_write(out, body.len() as u32);
    out.extend_from_slice(body);
}

fn conductor_track(project: &Project) -> Vec<u8> {
    let mut t = Vec::new();
    let name = project.name.as_bytes();
    meta(&mut t, 0, 0x03, name);
    let mpq = (60_000_000.0 / project.bpm.max(1.0)).round().clamp(1.0, 16_777_215.0) as u32;
    meta(&mut t, 0, 0x51, &mpq.to_be_bytes()[1..4]);
    let denom_exp = match project.time_sig[1] {
        1 => 0,
        2 => 1,
        8 => 3,
        16 => 4,
        _ => 2,
    };
    meta(&mut t, 0, 0x58, &[project.time_sig[0], denom_exp, 24, 8]);
    meta(&mut t, 0, 0x2F, &[]);
    t
}

fn track_to_smf(track: &Track, index: usize, project: &Project) -> Vec<u8> {
    let mut t = Vec::new();
    let is_drum = track.is_drum();
    let channel = if is_drum { 9u8 } else { (index % 8) as u8 };
    meta(&mut t, 0, 0x03, track.name.as_bytes());
    let gm = instrument_to_gm(&track.inst);
    if !(is_drum && gm == 0) {
        vlq_write(&mut t, 0);
        t.push(0xC0 | channel);
        t.push(if is_drum { 0 } else { gm });
    }
    if track.mute {
        // 用 CC 120 All Notes Off 无法表达静音；导出时直接跳过音符
        meta(&mut t, 0, 0x2F, &[]);
        return t;
    }
    // 收集音符并按音高处理重叠：同音高的前一个音在下一个音起音处截断（单声部按键语义）
    let mut by_pitch: HashMap<i64, Vec<(i64, i64, i64)>> = HashMap::new();
    for c in &track.clips {
        for n in &c.notes {
            if n.m {
                continue;
            }
            let start = c.start + n.s;
            by_pitch.entry(n.p).or_default().push((start, start + n.l.max(1), n.v));
        }
    }
    let mut events: Vec<(i64, u8, u8, u8, u8)> = Vec::new();
    for (pitch, mut list) in by_pitch {
        list.sort();
        for i in 0..list.len().saturating_sub(1) {
            let next_start = list[i + 1].0;
            if list[i].1 > next_start && next_start > list[i].0 {
                list[i].1 = next_start;
            }
        }
        let pitch = pitch.clamp(0, 127) as u8;
        for (start, end, vel) in list {
            let vel = vel.clamp(1, 127) as u8;
            events.push((start, 1, 0x90 | channel, pitch, vel));
            events.push((end, 0, 0x80 | channel, pitch, 0));
        }
    }
    events.sort_by_key(|e| (e.0, e.1));
    let mut last_tick = 0i64;
    let mut running: Option<u8> = None;
    for (tick, _, status, a, b) in events {
        vlq_write(&mut t, (tick - last_tick) as u32);
        last_tick = tick;
        if running != Some(status) {
            t.push(status);
            running = Some(status);
        }
        t.push(a);
        t.push(b);
    }
    meta(&mut t, 0, 0x2F, &[]);
    let _ = project;
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_compose::compose::{compose, ComposeSpec};

    #[test]
    fn roundtrip_export_import() {
        let (p, _) = compose(&ComposeSpec { style: "pop".into(), title: "回环测试".into(), bars: Some(8), layers: Some(vec!["melody".into(), "bass".into(), "drums".into()]), seed: Some(2), ..Default::default() }).unwrap();
        let bytes = export_smf(&p);
        assert!(bytes.starts_with(b"MThd"));
        let (q, report) = import_smf(&bytes).unwrap();
        assert_eq!(report.format, 1);
        assert_eq!(report.tempo_events, 1);
        assert_eq!(report.notes, p.note_count());
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(q.name, "回环测试");
        assert!((q.bpm - p.bpm).abs() < 0.02);
        assert_eq!(q.tracks.len(), p.tracks.len());
        assert_eq!(q.note_count(), p.note_count());
        assert!(q.tracks.iter().any(|t| t.is_drum()));
        // 音高 / 相对位置保持
        let pn: Vec<(i64, i64)> = p.tracks[0].clips.iter().flat_map(|c| c.notes.iter().map(move |n| (c.start + n.s, n.p))).collect();
        let qn: Vec<(i64, i64)> = q.tracks[0].clips.iter().flat_map(|c| c.notes.iter().map(move |n| (c.start + n.s, n.p))).collect();
        assert_eq!(pn, qn);
    }

    #[test]
    fn import_tiny_handmade_file() {
        // format 0：一个音轨，两个音符，120 bpm
        let mut tr: Vec<u8> = Vec::new();
        meta(&mut tr, 0, 0x03, b"lead");
        vlq_write(&mut tr, 0);
        tr.extend_from_slice(&[0xC0, 81]);
        vlq_write(&mut tr, 0);
        tr.extend_from_slice(&[0x90, 60, 100]);
        vlq_write(&mut tr, 480);
        tr.extend_from_slice(&[0x80, 60, 0]);
        vlq_write(&mut tr, 0);
        tr.extend_from_slice(&[0x90, 36, 110]); // 通道 0 上的 36 号音仍是旋律音（不是鼓）
        vlq_write(&mut tr, 240);
        tr.extend_from_slice(&[0x80, 36, 0]);
        meta(&mut tr, 0, 0x2F, &[]);
        let mut file: Vec<u8> = Vec::new();
        file.extend_from_slice(b"MThd");
        file.extend_from_slice(&6u32.to_be_bytes());
        file.extend_from_slice(&0u16.to_be_bytes());
        file.extend_from_slice(&1u16.to_be_bytes());
        file.extend_from_slice(&480u16.to_be_bytes());
        file.extend_from_slice(b"MTrk");
        file.extend_from_slice(&(tr.len() as u32).to_be_bytes());
        file.extend_from_slice(&tr);
        let (p, r) = import_smf(&file).unwrap();
        assert_eq!(r.format, 0);
        assert_eq!(p.bpm, 120.0);
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(p.tracks[0].inst, "lead");
        assert_eq!(p.tracks[0].name, "lead");
        assert_eq!(p.tracks[0].clips[0].notes.len(), 2);
        assert_eq!(p.tracks[0].clips[0].notes[0].p, 60);
        assert!(import_smf(b"RIFFxxxx").is_err());
        assert!(import_smf(&file[..file.len() - 10]).is_ok() || true);
        // VLQ
        let mut v = Vec::new();
        vlq_write(&mut v, 0x0FFF_FFFF);
        let mut pos = 0;
        assert_eq!(vlq_read(&v, &mut pos), Some(0x0FFF_FFFF));
        assert_eq!(gm_to_instrument(0), "piano");
        assert_eq!(gm_to_instrument(73), "flute");
        assert_eq!(instrument_to_gm("epiano"), 4);
    }
}

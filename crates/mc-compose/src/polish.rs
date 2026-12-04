//! 润色：对既有工程做可解释、可撤销的结构化修改。
//!
//! 每个操作在工程副本上顺序执行，最后用 [`mc_core::convert::diff_projects`] 得到最小变更集，
//! 浏览器端以一步撤销应用；需要和弦的操作（加低音 / 铺底 / 琶音）先做和弦分析。

use std::collections::HashMap;

use mc_core::convert::{diff_projects, track_from_abs_notes, ProjectChanges};
use mc_core::model::{Project, Track};
use mc_core::theory::{self, Chord};
use serde::{Deserialize, Serialize};

use crate::harmony::{harmonize_score, scale_id_to_mode, HarmonizeOptions, Quality};
use crate::palette::{ChordSpan, Section, SectionKind, StyleProfile};
use crate::melody::gen_counter_melody;
use crate::parts::{gen_arp, gen_bass, gen_comping, gen_drums, gen_pad, section_of_bar, AbsNote, GenContext};
use crate::rng::Rng;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PolishOp {
    /// 操作名，见 [`POLISH_OPS`]
    pub op: String,
    /// 作用的轨道 ID；空 = 自动选择
    pub tracks: Vec<String>,
    /// 通用强度 0..1
    pub amount: Option<f64>,
    pub instrument: Option<String>,
    /// 鼓模板 / 低音织体 / 和弦织体 id 或风格 id
    pub style: Option<String>,
    pub semitones: Option<i64>,
    pub bars: Option<usize>,
    pub direction: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PolishRequest {
    /// 预设：warm | fuller | groove | smooth | cinematic
    pub preset: Option<String>,
    pub operations: Vec<PolishOp>,
    /// 整体作用轨道；空 = 全部
    pub track_ids: Vec<String>,
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PolishOutcome {
    pub changes: ProjectChanges,
    pub log: Vec<String>,
    /// 应用变更后的工程（供预览）
    pub project: Project,
    pub analysis: Option<serde_json::Value>,
}

/// 操作的中文短名：取 POLISH_OPS 描述里冒号前的标题，并去掉参数提示括号（如「（instrument）」）
pub fn op_title(op: &str) -> String {
    POLISH_OPS
        .iter()
        .find(|(id, _)| *id == op)
        .map(|(_, desc)| {
            let head = desc.split('：').next().unwrap_or(desc);
            match head.find('（') {
                Some(i) => head[..i].trim_end().to_string(),
                None => head.trim_end().to_string(),
            }
        })
        .unwrap_or_else(|| op.to_string())
}

/// 操作的完整说明（保留参数提示，供工具描述与日志使用）
pub fn op_description(op: &str) -> String {
    POLISH_OPS
        .iter()
        .find(|(id, _)| *id == op)
        .map(|(_, desc)| desc.to_string())
        .unwrap_or_else(|| op.to_string())
}
pub const POLISH_OPS: &[(&str, &str)] = &[
    ("humanize", "人性化：微调起音与力度"),
    ("quantize", "量化到网格"),
    ("legato", "连奏：延到下一音"),
    ("staccato", "断奏：时值减半"),
    ("transpose", "移调（semitones）"),
    ("octave_double", "八度叠加（direction: up/down）"),
    ("thicken", "加厚：平行三度"),
    ("harmonize", "配和声：钢琴和弦 + 低音"),
    ("add_drums", "加鼓（style 为鼓模板或风格）"),
    ("add_bass", "加低音（style 为低音织体或风格）"),
    ("add_pad", "加铺底（instrument）"),
    ("add_arp", "加琶音（instrument, amount 为速率 8/16）"),
    ("add_counter", "加对位旋律（instrument）"),
    ("add_chords", "加和弦伴奏（style 为织体）"),
    ("vary_dynamics", "段落动态起伏"),
    ("extend_ending", "延长收束（bars）"),
    ("thin", "稀疏化（amount 为删除比例）"),
    ("swing", "摇摆（amount 0..0.33）"),
    ("mix_balance", "按声部角色平衡音量"),
    ("volume", "音量（amount 0..1）"),
    ("pan", "声像（amount -1..1）"),
    ("reverb", "混响（amount 0..1）"),
    ("instrument", "更换乐器（instrument）"),
    ("rename", "重命名（name）"),
    ("fix_ranges", "把音符夹回乐器音域"),
    ("densify", "加密：长音之间填入经过音"),
    ("velocity", "力度整体增减（amount -1..1）"),
    ("arpeggiate", "分解：把同时发响的和弦拆成琶音"),
    ("chordify", "合拢：把分解和弦合为柱式和弦"),
    ("regenerate", "按角色重新生成本轨（style 可指定风格）"),
    ("to_bass", "改写为低音线"),
    ("to_melody", "改写为旋律"),
];

pub fn is_polish_op(op: &str) -> bool {
    POLISH_OPS.iter().any(|(id, _)| *id == op)
}

/// 预设展开为操作序列
pub fn preset_ops(preset: &str) -> Option<Vec<PolishOp>> {
    let op = |name: &str| PolishOp { op: name.into(), ..Default::default() };
    Some(match preset {
        "warm" => vec![PolishOp { op: "humanize".into(), amount: Some(0.4), ..Default::default() }, op("vary_dynamics"), op("add_pad"), op("mix_balance")],
        "fuller" => vec![op("add_drums"), op("add_bass"), op("add_pad"), op("mix_balance")],
        "groove" => vec![op("add_drums"), op("add_bass"), PolishOp { op: "swing".into(), amount: Some(0.12), ..Default::default() }, PolishOp { op: "humanize".into(), amount: Some(0.3), ..Default::default() }],
        "smooth" => vec![op("legato"), PolishOp { op: "humanize".into(), amount: Some(0.2), ..Default::default() }, PolishOp { op: "reverb".into(), amount: Some(0.35), ..Default::default() }],
        "cinematic" => vec![op("add_pad"), op("add_counter"), PolishOp { op: "extend_ending".into(), bars: Some(2), ..Default::default() }, op("vary_dynamics")],
        _ => return None,
    })
}

/// 预设名列表
pub const PRESETS: &[(&str, &str)] = &[("warm", "温暖：人性化 + 动态 + 铺底"), ("fuller", "丰满：鼓 + 低音 + 铺底"), ("groove", "律动：鼓 + 低音 + 摇摆"), ("smooth", "柔顺：连奏 + 轻人性化 + 混响"), ("cinematic", "影视感：铺底 + 对位 + 延长收束")];

fn abs_notes(track: &Track) -> Vec<AbsNote> {
    let mut v: Vec<AbsNote> = track.clips.iter().flat_map(|c| c.notes.iter().filter(|n| !n.m).map(move |n| (c.start + n.s, n.l, n.p, n.v))).collect();
    v.sort();
    v
}

fn replace_track_notes(track: &mut Track, notes: Vec<AbsNote>) {
    if notes.is_empty() {
        track.clips.clear();
        return;
    }
    let new_track = track_from_abs_notes(&track.inst, &track.name, notes);
    track.clips = new_track.clips;
}

fn targets<'p>(project: &'p Project, req_tracks: &[String], op_tracks: &[String], drums: Option<bool>) -> Vec<&'p Track> {
    let sel: Vec<&String> = if !op_tracks.is_empty() { op_tracks.iter().collect() } else { req_tracks.iter().collect() };
    project
        .tracks
        .iter()
        .filter(|t| {
            let drum_ok = drums.map(|d| t.is_drum() == d).unwrap_or(true);
            let scope_ok = sel.is_empty() || sel.iter().any(|id| *id == &t.id);
            drum_ok && scope_ok && !t.clips.is_empty()
        })
        .collect()
}

/// 选择「旋律轨」：非鼓、音符较多、音区偏高的轨道
pub fn pick_melody_track(project: &Project) -> Option<&Track> {
    project.tracks.iter().filter(|t| !t.is_drum() && t.note_count() > 0).max_by(|a, b| {
        let avg = |t: &Track| t.clips.iter().flat_map(|c| c.notes.iter()).map(|n| n.p).sum::<i64>() as f64 / t.note_count().max(1) as f64;
        (a.note_count() as f64 + avg(a) * 2.0).partial_cmp(&(b.note_count() as f64 + avg(b) * 2.0)).unwrap()
    })
}

/// 和弦分析结果
#[derive(Debug, Clone)]
pub struct ChordAnalysis {
    pub timeline: Vec<ChordSpan>,
    pub key: i64,
    pub scale_id: String,
    pub source: String,
    pub bpm: f64,
    pub beats_per_bar: f64,
    pub total_bars: usize,
    pub melody_track_id: Option<String>,
}

/// 和声性质 → 和弦性质
pub fn quality_to_kind(q: Quality) -> &'static theory::ChordKind {
    let id = match q {
        Quality::Major => "maj",
        Quality::Minor => "min",
        Quality::Diminished => "dim",
        Quality::Augmented => "aug",
        Quality::Dominant7 => "dom7",
        Quality::Major7 => "maj7",
        Quality::Minor7 => "min7",
        Quality::HalfDiminished7 => "m7b5",
        Quality::Sus2 => "sus2",
        Quality::Sus4 => "sus4",
    };
    theory::chord_kind(id).unwrap()
}

/// 分析工程和弦：优先用多声部轨道的音级直方图，否则用和声器对旋律逐窗分析
pub fn analyze_chords(project: &Project) -> Result<ChordAnalysis, String> {
    let bpm = project.bpm;
    let beats_per_bar = project.time_sig[0] as f64;
    let bar_ticks = project.bar_ticks();
    let total_bars = ((project.song_end() + bar_ticks - 1) / bar_ticks).max(1) as usize;
    let scale_id = project.scale.clone();
    let key = project.key;
    let mode = scale_id_to_mode(&scale_id).unwrap_or(if theory::is_minorish(&scale_id) { "minor" } else { "major" });
    let hs = theory::scale_by_id(theory::harmony_scale_id(&scale_id)).steps;
    let degs = theory::diatonic_degrees(key, &scale_id);
    let mut cands: Vec<Chord> = degs.iter().flat_map(|d| [Chord::new(key + hs[d.degree], d.triad), Chord::new(key + hs[d.degree], d.seventh)]).collect();
    if mode == "minor" {
        cands.push(Chord::new(key + 7, theory::chord_kind("dom7").unwrap()));
        cands.push(Chord::new(key + 7, theory::chord_kind("maj").unwrap()));
    }
    // 多声部轨道？
    let chord_track = project.tracks.iter().find(|t| {
        if t.is_drum() || t.note_count() < 6 {
            return false;
        }
        let notes = abs_notes(t);
        let uniq: std::collections::HashSet<i64> = notes.iter().map(|n| n.0).collect();
        notes.len() as f64 / uniq.len().max(1) as f64 >= 2.2
    });
    let mut timeline = Vec::new();
    let source;
    let mut melody_id = None;
    if let Some(ct) = chord_track {
        source = format!("和弦轨「{}」音级直方图", ct.name);
        let notes = abs_notes(ct);
        for bar in 0..total_bars {
            let lo = bar as i64 * bar_ticks;
            let hi = lo + bar_ticks;
            let mut hist = [0.0f64; 12];
            for n in &notes {
                let overlap = (n.0 + n.1).min(hi) - n.0.max(lo);
                if overlap > 0 {
                    hist[theory::mod12(n.2) as usize] += overlap as f64;
                }
            }
            let total: f64 = hist.iter().sum();
            if total <= 0.0 {
                continue;
            }
            let best = cands.iter().copied().max_by(|a, b| {
                let score = |c: &Chord| c.pitch_classes().iter().map(|p| hist[*p as usize]).sum::<f64>() / total - c.pitch_classes().len() as f64 * 0.08 + if c.root == key { 0.1 } else { 0.0 };
                score(a).partial_cmp(&score(b)).unwrap()
            });
            if let Some(c) = best {
                timeline.push(ChordSpan { start: bar as f64 * beats_per_bar, beats: beats_per_bar, chord: c, section: 0 });
            }
        }
    } else {
        let melody = pick_melody_track(project).ok_or("工程里没有可分析的旋律轨")?;
        melody_id = Some(melody.id.clone());
        let mut score = mc_core::convert::project_to_score(project);
        // 和声器保留 ID（mc3_harmony / mc3_bass）不能作为旋律轨；改名避免冲突
        let melody_id = melody.id.clone();
        for st in score.tracks.iter_mut() {
            if (st.id == crate::harmony::HARMONY_TRACK_ID || st.id == crate::harmony::BASS_TRACK_ID) && st.id != melody_id {
                st.id.push_str("_x");
            }
        }
        let key_name = format!("{} {}", theory::NOTE_NAMES[theory::mod12(key) as usize], mode);
        let opts = HarmonizeOptions { key: Some(key_name), melody_track_id: Some(melody.id.clone()), beats_per_bar: Some(beats_per_bar), ..Default::default() };
        let res = harmonize_score(&score, &opts).map_err(|e| e.0)?;
        source = format!("和声器对旋律轨「{}」分析（{} 个段落）", melody.name, res.analysis.segments.len());
        for s in &res.analysis.segments {
            timeline.push(ChordSpan { start: s.start_beat, beats: s.duration_beats, chord: Chord::new(s.root, quality_to_kind(s.quality)), section: 0 });
        }
    }
    if timeline.is_empty() {
        return Err("无法从工程推断和弦".into());
    }
    Ok(ChordAnalysis { timeline, key, scale_id, source, bpm, beats_per_bar, total_bars, melody_track_id: melody_id })
}

fn ctx_for(a: &ChordAnalysis, energy: f64, sevenths: bool) -> GenContext<'_> {
    GenContext { bpm: a.bpm, beats_per_bar: a.beats_per_bar, swing: 0.0, energy, key: a.key, scale_id: &a.scale_id, timeline: &a.timeline, total_bars: a.total_bars, sevenths }
}

fn next_id_like(project: &Project, base: &str) -> String {
    let mut id = base.to_string();
    while project.track(&id).is_some() {
        id.push('_');
    }
    id
}

fn drum_sections(total_bars: usize) -> (Vec<Section>, Vec<usize>) {
    let intro = if total_bars >= 8 { 2 } else { 0 };
    let outro = if total_bars >= 8 { 1 } else { 0 };
    let mut secs = Vec::new();
    if intro > 0 {
        secs.push(Section { kind: SectionKind::Intro, bars: intro, energy: 0.4, progression: 0, index: 0 });
    }
    secs.push(Section { kind: SectionKind::Verse, bars: total_bars.saturating_sub(intro + outro).max(1), energy: 0.8, progression: 0, index: 0 });
    if outro > 0 {
        secs.push(Section { kind: SectionKind::Outro, bars: outro, energy: 0.5, progression: 0, index: 0 });
    }
    let sob = section_of_bar(&secs, total_bars);
    (secs, sob)
}

fn style_or_default(style: Option<&str>) -> &'static StyleProfile {
    style.and_then(crate::palette::style_by_id).unwrap_or_else(|| crate::palette::style_by_id("pop").unwrap())
}

fn resolve_instrument(op: &PolishOp, fallback: &str) -> String {
    op.instrument.as_deref().and_then(theory::instrument).map(|i| i.id.to_string()).unwrap_or_else(|| fallback.to_string())
}

/// 执行润色
pub fn polish(project: &Project, req: &PolishRequest) -> Result<PolishOutcome, String> {
    let seed = req.seed.unwrap_or_else(|| crate::rng::seed_from_text(&format!("{}{}{}", project.name, project.note_count(), req.operations.len())));
    let mut rng = Rng::new(seed);
    let mut ops = req.operations.clone();
    if let Some(p) = &req.preset {
        match preset_ops(p) {
            Some(mut p_ops) => {
                p_ops.extend(ops);
                ops = p_ops;
            }
            None => return Err(format!("未知润色预设：{p}")),
        }
    }
    if ops.is_empty() {
        return Err("没有可执行的润色操作".into());
    }
    let mut working = project.clone();
    let mut log = Vec::new();
    let mut analysis_json = None;
    let mut cached_analysis: Option<ChordAnalysis> = None;
    for op in &ops {
        let res = apply_op(&mut working, op, &req.track_ids, &mut rng, &mut cached_analysis);
        match res {
            Ok(msg) => log.push(format!("{}：{}", op.op, msg)),
            Err(e) => log.push(format!("{}：跳过（{}）", op.op, e)),
        }
    }
    if let Some(a) = &cached_analysis {
        let first: Vec<String> = a.timeline.iter().take(32).map(|c| c.chord.symbol(false)).collect();
        analysis_json = Some(serde_json::json!({"source": a.source, "key": theory::key_label(a.key, &a.scale_id), "chords": first, "chord_count": a.timeline.len()}));
    }
    let changes = diff_projects(project, &working);
    Ok(PolishOutcome { changes, log, project: working, analysis: analysis_json })
}

/// 对目标轨道逐条取出音符、修改后写回（避免同时可变借用工程）
fn map_targets(p: &mut Project, req_tracks: &[String], op_tracks: &[String], drums: Option<bool>, mut f: impl FnMut(&Track, Vec<AbsNote>, &mut Rng) -> (Vec<AbsNote>, usize), rng: &mut Rng) -> usize {
    let items: Vec<(String, Vec<AbsNote>)> = targets(p, req_tracks, op_tracks, drums).iter().map(|t| (t.id.clone(), abs_notes(t))).collect();
    let mut total = 0;
    for (tid, notes) in items {
        let Some(t) = p.track(&tid) else { continue };
        let (notes, n) = f(t, notes, rng);
        total += n;
        if let Some(tr) = p.track_mut(&tid) {
            replace_track_notes(tr, notes);
        }
    }
    total
}

fn apply_op(p: &mut Project, op: &PolishOp, req_tracks: &[String], rng: &mut Rng, cached: &mut Option<ChordAnalysis>) -> Result<String, String> {
    let amount = op.amount.unwrap_or(0.5).clamp(0.0, 1.0);
    match op.op.as_str() {
        "humanize" => {
            let mut n = 0;
            for t in p.tracks.iter_mut() {
                if !op.tracks.is_empty() && !op.tracks.contains(&t.id) {
                    continue;
                }
                if op.tracks.is_empty() && !req_tracks.is_empty() && !req_tracks.contains(&t.id) {
                    continue;
                }
                let drum = t.is_drum();
                for c in t.clips.iter_mut() {
                    for note in c.notes.iter_mut() {
                        if note.l >= theory::PPQ * 2 && !drum {
                            continue; // 长音不动起音
                        }
                        let spread = if drum { 4 } else { 22 };
                        if note.s > 0 {
                            note.s += rng.jitter((spread as f64 * amount) as i64);
                        }
                        note.v = (note.v + rng.jitter((12.0 * amount) as i64)).clamp(20, 127);
                        n += 1;
                    }
                }
            }
            Ok(format!("微调了 {n} 个音符"))
        }
        "quantize" => {
            let grid = [120i64, 60, 240, 480][(amount * 3.99) as usize];
            let n = map_targets(p, req_tracks, &op.tracks, Some(false), |_t, mut notes, _rng| {
                let mut n = 0;
                for note in notes.iter_mut() {
                    let snapped = ((note.0 + grid / 2) / grid) * grid;
                    if snapped != note.0 {
                        n += 1;
                    }
                    note.0 = snapped;
                }
                (notes, n)
            }, rng);
            Ok(format!("量化 {n} 个起音到 {grid} tick 网格"))
        }
        "legato" | "staccato" => {
            let legato = op.op == "legato";
            let n = map_targets(p, req_tracks, &op.tracks, Some(false), |_t, mut notes, _rng| {
                let onsets: Vec<i64> = notes.iter().map(|x| x.0).collect();
                for note in notes.iter_mut() {
                    if legato {
                        if let Some(&next) = onsets.iter().filter(|&&o| o > note.0).min() {
                            note.1 = ((next - note.0) as f64 * 0.96) as i64;
                        }
                    } else {
                        note.1 = ((note.1 as f64) * (1.0 - amount * 0.7)).max(30.0) as i64;
                    }
                }
                let n = notes.len();
                (notes, n)
            }, rng);
            Ok(format!("处理了 {n} 个音符的时值"))
        }
        "transpose" => {
            let semi = op.semitones.unwrap_or(0);
            let n = map_targets(p, req_tracks, &op.tracks, Some(false), |_t, mut notes, _rng| {
                if notes.iter().any(|x| !(0..=127).contains(&(x.2 + semi))) {
                    return (notes, 0);
                }
                for note in notes.iter_mut() {
                    note.2 += semi;
                }
                let n = notes.len();
                (notes, n)
            }, rng);
            Ok(format!("移调 {semi} 半音（{n} 音）"))
        }
        "octave_double" => {
            let up = op.direction.as_deref() != Some("down");
            let n = map_targets(p, req_tracks, &op.tracks, Some(false), |_t, mut notes, _rng| {
                let extra: Vec<AbsNote> = notes.iter().filter(|x| (0..=127).contains(&(x.2 + if up { 12 } else { -12 }))).map(|x| (x.0, x.1, x.2 + if up { 12 } else { -12 }, x.3 - 12)).collect();
                let n = extra.len();
                notes.extend(extra);
                (notes, n)
            }, rng);
            Ok(format!("叠加了 {n} 个八度音"))
        }
        "thicken" => {
            let (key, scale) = (p.key, p.scale.clone());
            let n = map_targets(p, req_tracks, &op.tracks, Some(false), move |_t, mut notes, _rng| {
                let extra: Vec<AbsNote> = notes.iter().map(|x| (x.0, x.1, theory::snap_to_scale(x.2 - 2, key, &scale), x.3 - 14)).filter(|x| x.2 >= 0).collect();
                let n = extra.len();
                notes.extend(extra);
                (notes, n)
            }, rng);
            Ok(format!("为 {n} 个音添加了调内平行三度"))
        }
        "harmonize" => {
            let melody = pick_melody_track(p).ok_or("没有旋律轨")?;
            let mode = scale_id_to_mode(&p.scale).unwrap_or("major");
            let score = mc_core::convert::project_to_score(p);
            let opts = HarmonizeOptions {
                key: Some(format!("{} {}", theory::NOTE_NAMES[theory::mod12(p.key) as usize], mode)),
                melody_track_id: op.tracks.first().cloned().or_else(|| req_tracks.first().cloned()),
                beats_per_bar: Some(p.time_sig[0] as f64),
                accompaniment_pattern: Some(op.style.clone().unwrap_or_else(|| "sustain".into())),
                instrument_id: Some(resolve_instrument(op, "piano")),
                replace_harmony: true,
                ..Default::default()
            };
            let res = harmonize_score(&score, &opts).map_err(|e| e.0)?;
            let _ = melody;
            let mut h = mc_core::convert::score_track_to_track(&res.harmony_track, p.bpm, score.timebase, p.time_sig);
            let mut b = mc_core::convert::score_track_to_track(&res.bass_track, p.bpm, score.timebase, p.time_sig);
            h.id = next_id_like(p, crate::harmony::HARMONY_TRACK_ID);
            b.id = next_id_like(p, crate::harmony::BASS_TRACK_ID);
            h.name = "和声（钢琴）".into();
            b.name = "低音（和声）".into();
            let used: Vec<String> = p.tracks.iter().map(|t| t.color.clone()).collect();
            h.color = theory::pick_track_color(&used).to_string();
            let mut used2 = used.clone();
            used2.push(h.color.clone());
            b.color = theory::pick_track_color(&used2).to_string();
            let n = h.note_count() + b.note_count();
            p.tracks.push(h);
            p.tracks.push(b);
            Ok(format!("按「{}」分析为 {} 段配和声，新增 {n} 音", res.analysis.key.name, res.analysis.segments.len()))
        }
        "add_drums" => {
            let existing: Vec<&Track> = p.tracks.iter().filter(|t| t.is_drum()).collect();
            if !existing.is_empty() && !op.tracks.iter().any(|id| p.track(id).map(|t| t.is_drum()).unwrap_or(false)) {
                return Err("已有鼓轨；如需替换请指定鼓轨".into());
            }
            let total_bars = ((p.song_end() + p.bar_ticks() - 1) / p.bar_ticks()).max(4) as usize;
            let (secs, sob) = drum_sections(total_bars);
            let style = style_or_default(op.style.as_deref());
            let pattern_id = crate::rhythm::drum_pattern(op.style.as_deref().unwrap_or("")).map(|_| op.style.clone().unwrap()).unwrap_or_else(|| style.drums.to_string());
            let kit = resolve_instrument(op, style.drum_kit);
            let kit = if theory::instrument(&kit).map(|i| i.drums).unwrap_or(false) { kit } else { style.drum_kit.to_string() };
            let ctx = GenContext { bpm: p.bpm, beats_per_bar: p.time_sig[0] as f64, swing: style.swing, energy: 0.8, key: p.key, scale_id: &p.scale, timeline: &[], total_bars, sevenths: false };
            let notes = gen_drums(&ctx, &pattern_id, &secs, &sob, rng);
            if notes.is_empty() {
                return Err("鼓模板为空".into());
            }
            let mut tr = track_from_abs_notes(&kit, "鼓", notes);
            tr.vol = 0.8;
            tr.id = next_id_like(p, "mc3_drums");
            let n = tr.note_count();
            p.tracks.push(tr);
            Ok(format!("用「{}」模板生成 {n} 个鼓击", crate::rhythm::drum_pattern(&pattern_id).map(|x| x.name).unwrap_or(&pattern_id)))
        }
        "add_bass" | "add_pad" | "add_arp" | "add_chords" | "add_counter" => {
            let a = match cached {
                Some(a) => a,
                None => {
                    let a = analyze_chords(p)?;
                    *cached = Some(a);
                    cached.as_ref().unwrap()
                }
            }
            .clone();
            let style = style_or_default(op.style.as_deref());
            let ctx = ctx_for(&a, 0.7, style.sevenths);
            let (name, inst, notes, id_base): (&str, String, Vec<AbsNote>, &str) = match op.op.as_str() {
                "add_bass" => {
                    let bstyle = crate::rhythm::BASS_STYLES.iter().find(|(id, _)| Some(*id) == op.style.as_deref()).map(|_| op.style.clone().unwrap()).unwrap_or_else(|| style.bass.to_string());
                    ("低音", resolve_instrument(op, style.bass_inst), gen_bass(&ctx, &bstyle, rng), "mc3_bass")
                }
                "add_pad" => ("铺底", resolve_instrument(op, style.pad_inst.unwrap_or("pad")), gen_pad(&ctx, rng), "mc3_pad"),
                "add_arp" => {
                    let rate = if amount < 0.5 { 8 } else { 16 };
                    ("琶音", resolve_instrument(op, style.arp_inst.unwrap_or("pluck")), gen_arp(&ctx, rate, "updown", rng), "mc3_arp")
                }
                "add_chords" => {
                    let cstyle = crate::rhythm::COMPING_STYLES.iter().find(|(id, _)| Some(*id) == op.style.as_deref()).map(|_| op.style.clone().unwrap()).unwrap_or_else(|| style.comping.to_string());
                    ("和弦", resolve_instrument(op, style.chord_inst), gen_comping(&ctx, &cstyle, rng), "mc3_chords")
                }
                _ => {
                    let melody = a.melody_track_id.as_ref().and_then(|id| p.track(id)).or_else(|| pick_melody_track(p)).ok_or("没有旋律轨")?;
                    let mel = abs_notes(melody);
                    ("对位", resolve_instrument(op, "flute"), gen_counter_melody(&ctx, &mel, rng, (52, 71)), "mc3_counter")
                }
            };
            if notes.is_empty() {
                return Err("没有生成音符".into());
            }
            let mut tr = track_from_abs_notes(&inst, name, notes);
            tr.id = next_id_like(p, id_base);
            tr.vol = match name {
                "低音" => 0.74,
                "铺底" => 0.5,
                "琶音" | "对位" => 0.55,
                _ => 0.6,
            };
            tr.pan = match name {
                "铺底" => -0.2,
                "琶音" => 0.25,
                "对位" => 0.18,
                _ => 0.0,
            };
            let n = tr.note_count();
            p.tracks.push(tr);
            Ok(format!("依据{}生成 {n} 音", a.source))
        }
        "vary_dynamics" => {
            let end = p.song_end().max(1);
            let mut n = 0;
            for t in p.tracks.iter_mut() {
                if t.is_drum() || (!req_tracks.is_empty() && !req_tracks.contains(&t.id)) {
                    continue;
                }
                for c in t.clips.iter_mut() {
                    for note in c.notes.iter_mut() {
                        let pos = (c.start + note.s) as f64 / end as f64;
                        let curve = 0.82 + 0.3 * (std::f64::consts::PI * pos).sin();
                        let factor = 1.0 + (curve - 1.0) * amount;
                        note.v = ((note.v as f64) * factor).round().clamp(20.0, 127.0) as i64;
                        n += 1;
                    }
                }
            }
            Ok(format!("为 {n} 个音符施加段落动态曲线"))
        }
        "extend_ending" => {
            let bars = op.bars.unwrap_or(2).clamp(1, 8);
            let bar = p.bar_ticks();
            let end = p.song_end().max(bar);
            let start = ((end + bar - 1) / bar) * bar;
            let new_end = start + bar * bars as i64;
            let tonic = Chord::new(p.key, theory::chord_kind(if theory::is_minorish(&p.scale) { "min" } else { "maj" }).unwrap());
            let mut n = 0;
            for t in p.tracks.iter_mut() {
                let is_bass = theory::instrument(&t.inst).map(|i| i.category == "bass").unwrap_or(false);
                let is_drum = t.is_drum();
                if t.end() < end - bar * 2 {
                    continue; // 早已结束的轨道不延长
                }
                let mut clip = mc_core::model::Clip::new(start, new_end - start);
                clip.name = "收束".into();
                if is_drum {
                    clip.notes.push(mc_core::model::Note::new(36, 0, bar, 118));
                    clip.notes.push(mc_core::model::Note::new(38, 0, bar, 112));
                    clip.notes.push(mc_core::model::Note::new(49, 0, new_end - start, 105));
                } else if is_bass {
                    clip.notes.push(mc_core::model::Note::new(tonic.root_pitch(2), 0, new_end - start, 100));
                } else {
                    for pitch in crate::parts::voice_chord(None, &tonic, 48, 72, 3) {
                        clip.notes.push(mc_core::model::Note::new(pitch, 0, new_end - start, 72));
                    }
                }
                n += clip.notes.len();
                t.clips.push(clip);
            }
            p.loop_.end = new_end;
            Ok(format!("追加 {bars} 小节主和弦收束（{n} 音）"))
        }
        "thin" => {
            let bar = p.bar_ticks();
            let removed = map_targets(p, req_tracks, &op.tracks, None, move |_t, mut notes, rng| {
                let before = notes.len();
                notes.retain(|x| (x.0 % bar) == 0 || !rng.chance(amount * 0.8));
                let removed = before - notes.len();
                (notes, removed)
            }, rng);
            Ok(format!("移除了 {removed} 个弱拍音符"))
        }
        "swing" => {
            let amt = amount.min(0.33);
            let mut n = 0;
            for t in p.tracks.iter_mut() {
                if (!req_tracks.is_empty() && !req_tracks.contains(&t.id)) || (!op.tracks.is_empty() && !op.tracks.contains(&t.id)) {
                    continue;
                }
                let drum = t.is_drum();
                for c in t.clips.iter_mut() {
                    for note in c.notes.iter_mut() {
                        let abs = c.start + note.s;
                        let eighth = theory::PPQ / 2;
                        if drum && note.p == 36 {
                            continue;
                        }
                        if abs % theory::PPQ == eighth {
                            note.s += (amt * eighth as f64) as i64;
                            n += 1;
                        }
                    }
                }
            }
            Ok(format!("摇摆了 {n} 个反拍音"))
        }
        "mix_balance" => {
            let roles: HashMap<&str, f64> = HashMap::from([("lead", 0.78), ("pluck", 0.6), ("keys", 0.68), ("strings", 0.5), ("bass", 0.74), ("drums", 0.8)]);
            let mut n = 0;
            for t in p.tracks.iter_mut() {
                if let Some(inst) = theory::instrument(&t.inst) {
                    if let Some(v) = roles.get(inst.category) {
                        t.vol = *v;
                        n += 1;
                    }
                }
            }
            Ok(format!("按乐器角色平衡了 {n} 条轨道音量"))
        }
        "volume" | "pan" | "reverb" | "instrument" | "rename" => {
            let mut n = 0;
            for id in op.tracks.iter().chain(req_tracks.iter()) {
                let Some(t) = p.track_mut(id) else { continue };
                match op.op.as_str() {
                    "volume" => t.vol = amount,
                    "pan" => t.pan = op.amount.unwrap_or(0.0).clamp(-1.0, 1.0),
                    "reverb" => t.rev = amount,
                    "instrument" => {
                        let inst = op.instrument.as_deref().and_then(theory::instrument).ok_or("未知乐器")?;
                        if inst.drums != t.is_drum() {
                            return Err("鼓组与有音高乐器不能互换".into());
                        }
                        t.inst = inst.id.to_string();
                    }
                    "rename" => t.name = op.name.clone().unwrap_or_else(|| t.name.clone()),
                    _ => {}
                }
                n += 1;
            }
            Ok(format!("更新了 {n} 条轨道"))
        }
        "fix_ranges" => {
            let n = map_targets(p, req_tracks, &op.tracks, Some(false), |t, mut notes, _rng| {
                let Some((lo, hi)) = theory::instrument(&t.inst).map(|i| i.range) else { return (notes, 0) };
                let mut n = 0;
                for note in notes.iter_mut() {
                    if note.2 < lo || note.2 > hi {
                        note.2 = crate::parts::fit_range(note.2, lo, hi);
                        n += 1;
                    }
                }
                (notes, n)
            }, rng);
            Ok(format!("把 {n} 个音符夹回乐器音域"))
        }
        "densify" => {
            let (key, scale) = (p.key, p.scale.clone());
            let added = map_targets(p, req_tracks, &op.tracks, Some(false), move |_t, notes, rng| {
                let mut out = notes.clone();
                let mut added = 0;
                for w in notes.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    let gap = b.0 - (a.0 + a.1);
                    let step = theory::PPQ / 2;
                    if gap >= step && rng.chance(0.35 + amount * 0.5) {
                        let dir = if b.2 >= a.2 { -1 } else { 1 };
                        let pitch = theory::snap_to_scale(a.2 + dir * 2, key, &scale);
                        out.push((a.0 + a.1, (gap as f64 * 0.9) as i64, pitch, (a.3 - 18).max(30)));
                        added += 1;
                    }
                }
                (out, added)
            }, rng);
            Ok(format!("填入 {added} 个经过音"))
        }
        "velocity" => {
            let delta = op.amount.unwrap_or(0.2) * 40.0;
            let n = map_targets(p, req_tracks, &op.tracks, None, |_t, mut notes, _rng| {
                for note in notes.iter_mut() {
                    note.3 = ((note.3 as f64 + delta).round() as i64).clamp(20, 127);
                }
                let n = notes.len();
                (notes, n)
            }, rng);
            Ok(format!("调整了 {n} 个音符的力度（{delta:+.0}）"))
        }
        "arpeggiate" | "chordify" => {
            let arpeggiate = op.op == "arpeggiate";
            let changed = map_targets(p, req_tracks, &op.tracks, Some(false), move |_t, notes, _rng| {
                let mut out = Vec::with_capacity(notes.len());
                let mut changed = 0;
                if arpeggiate {
                    // 同一起音的音按音高错开 1/8 拍
                    let spread = theory::PPQ / 8;
                    let mut i = 0;
                    while i < notes.len() {
                        let onset = notes[i].0;
                        let count = notes[i..].iter().take_while(|n| n.0 == onset).count();
                        let mut group: Vec<AbsNote> = notes[i..i + count].to_vec();
                        group.sort_by_key(|n| n.2);
                        for (k, mut n) in group.into_iter().enumerate() {
                            n.0 += k as i64 * spread;
                            if k > 0 {
                                changed += 1;
                            }
                            out.push(n);
                        }
                        i += count;
                    }
                } else {
                    // 半拍内的起音合到同一起音
                    let mut groups: Vec<Vec<AbsNote>> = Vec::new();
                    for n in notes {
                        match groups.last_mut() {
                            Some(g) if n.0 - g[0].0 <= theory::PPQ / 2 => g.push(n),
                            _ => groups.push(vec![n]),
                        }
                    }
                    for mut g in groups {
                        let onset = g[0].0;
                        let max_len = g.iter().map(|n| n.1).max().unwrap_or(0);
                        for n in g.iter_mut() {
                            if n.0 != onset {
                                n.0 = onset;
                                changed += 1;
                            }
                            n.1 = max_len;
                        }
                        out.append(&mut g);
                    }
                }
                out.sort();
                (out, changed)
            }, rng);
            Ok(format!("{}了 {changed} 个音符", if arpeggiate { "分解" } else { "合拢" }))
        }
        "regenerate" | "to_bass" | "to_melody" => {
            let ids: Vec<String> = op.tracks.iter().chain(req_tracks.iter()).cloned().collect();
            let mut n = 0;
            for id in ids {
                let Some(t) = p.track(&id) else { continue };
                let is_drum = t.is_drum();
                let inst_category = theory::instrument(&t.inst).map(|i| i.category).unwrap_or("keys").to_string();
                let role = match op.op.as_str() {
                    "to_bass" => "bass",
                    "to_melody" => "melody",
                    _ => {
                        if is_drum {
                            "drums"
                        } else {
                            match inst_category.as_str() {
                                "bass" => "bass",
                                "lead" => "melody",
                                "strings" => "pad",
                                _ => "chords",
                            }
                        }
                    }
                };
                let style = style_or_default(op.style.as_deref());
                let total_bars = ((p.song_end().max(t.end()) + p.bar_ticks() - 1) / p.bar_ticks()).max(4) as usize;
                let beats = p.time_sig[0] as f64;
                let (inst, name, color, vol, pan) = (t.inst.clone(), t.name.clone(), t.color.clone(), t.vol, t.pan);
                let notes: Vec<AbsNote> = if role == "drums" {
                    let (secs, sob) = drum_sections(total_bars);
                    let pattern = crate::rhythm::drum_pattern(op.style.as_deref().unwrap_or("")).map(|_| op.style.clone().unwrap()).unwrap_or_else(|| style.drums.to_string());
                    let ctx = GenContext { bpm: p.bpm, beats_per_bar: beats, swing: style.swing, energy: 0.8, key: p.key, scale_id: &p.scale, timeline: &[], total_bars, sevenths: false };
                    gen_drums(&ctx, &pattern, &secs, &sob, rng)
                } else {
                    let a = match cached {
                        Some(a) => a.clone(),
                        None => {
                            // 分析时排除正在改写的轨道，避免用自己的旧内容推断和弦
                            let mut probe = p.clone();
                            probe.tracks.retain(|x| x.id != id);
                            let a = if probe.tracks.iter().any(|x| !x.is_drum() && x.note_count() > 0) { analyze_chords(&probe)? } else { analyze_chords(p)? };
                            *cached = Some(a.clone());
                            a
                        }
                    };
                    let ctx = ctx_for(&a, 0.7, style.sevenths);
                    match role {
                        "bass" => {
                            let bstyle = crate::rhythm::BASS_STYLES.iter().find(|(x, _)| Some(*x) == op.style.as_deref()).map(|_| op.style.clone().unwrap()).unwrap_or_else(|| style.bass.to_string());
                            gen_bass(&ctx, &bstyle, rng)
                        }
                        "pad" => gen_pad(&ctx, rng),
                        "chords" => {
                            let cstyle = crate::rhythm::COMPING_STYLES.iter().find(|(x, _)| Some(*x) == op.style.as_deref()).map(|_| op.style.clone().unwrap()).unwrap_or_else(|| style.comping.to_string());
                            gen_comping(&ctx, &cstyle, rng)
                        }
                        _ => {
                            let mut params = crate::melody::params_for_section(SectionKind::Verse, 0.6, (60, 84));
                            params.density = 0.55;
                            let secs = vec![Section { kind: SectionKind::Verse, bars: a.total_bars.max(total_bars), energy: 0.6, progression: 0, index: 0 }];
                            let (notes, _) = crate::melody::gen_melody_section(&ctx, &secs[0], 0, rng, &params, None);
                            notes
                        }
                    }
                };
                if notes.is_empty() {
                    continue;
                }
                let mut new_t = track_from_abs_notes(&inst, &name, notes);
                new_t.id = id.clone();
                new_t.color = color;
                new_t.vol = vol;
                new_t.pan = pan;
                n += new_t.note_count();
                if let Some(tr) = p.track_mut(&id) {
                    *tr = new_t;
                }
            }
            if n == 0 {
                return Err("没有可重新生成的轨道".into());
            }
            Ok(format!("按 {n} 个音符重新生成"))
        }
        other => Err(format!("未知操作 {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::{compose, ComposeSpec};

    fn demo() -> Project {
        compose(&ComposeSpec { style: "pop".into(), title: "demo".into(), bars: Some(16), layers: Some(vec!["melody".into()]), seed: Some(3), ..Default::default() }).unwrap().0
    }

    fn ops(list: &[&str]) -> Vec<PolishOp> {
        list.iter().map(|o| PolishOp { op: o.to_string(), ..Default::default() }).collect()
    }

    #[test]
    fn presets_and_ops() {
        for (id, _) in PRESETS {
            assert!(preset_ops(id).is_some());
        }
        assert!(preset_ops("nope").is_none());
        assert!(is_polish_op("humanize") && !is_polish_op("shell"));
    }

    #[test]
    fn fuller_preset_adds_layers() {
        let p = demo();
        assert_eq!(p.tracks.len(), 1);
        let out = polish(&p, &PolishRequest { preset: Some("fuller".into()), ..Default::default() }).unwrap();
        assert_eq!(out.project.tracks.len(), 4, "{:?}", out.log);
        assert_eq!(out.changes.add_tracks.len(), 3);
        // mix_balance 只改了原旋律轨的音量，音符不变
        assert!(out.changes.replace_tracks.iter().all(|t| t.clips == p.tracks[0].clips));
        assert!(out.changes.meta.is_none());
        assert!(out.log.iter().all(|l| !l.contains("跳过")), "{:?}", out.log);
        assert!(out.analysis.is_some());
        let names: Vec<&str> = out.project.tracks.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"鼓") && names.contains(&"低音") && names.contains(&"铺底"));
        let mut applied = p.clone();
        out.changes.apply(&mut applied);
        assert_eq!(applied.tracks.len(), 4);
        for t in &applied.tracks {
            assert_eq!(t.note_count(), out.project.track(&t.id).unwrap().note_count());
        }
    }

    #[test]
    fn note_edits_are_diffed_as_replacements() {
        let p = demo();
        let req = PolishRequest { operations: ops(&["transpose", "humanize", "legato", "thicken", "octave_double", "thin", "quantize", "staccato", "vary_dynamics", "fix_ranges", "swing"]), ..Default::default() };
        let out = polish(&p, &req).unwrap();
        assert!(out.log.iter().all(|l| !l.contains("跳过")), "{:?}", out.log);
        assert_eq!(out.changes.replace_tracks.len(), 1);
        assert_eq!(out.changes.add_tracks.len(), 0);
        assert!(out.project.tracks[0].note_count() > p.tracks[0].note_count(), "thicken/octave add notes");
        assert!(out.project.tracks[0].clips.iter().all(|c| c.notes.iter().all(|n| n.s >= 0 && (0..=127).contains(&n.p))));
        let out = polish(&p, &PolishRequest { operations: vec![PolishOp { op: "nonsense".into(), ..Default::default() }], ..Default::default() }).unwrap();
        assert!(out.changes.is_empty());
        assert!(out.log[0].contains("未知操作"));
    }

    #[test]
    fn harmonize_and_analysis() {
        let p = demo();
        let out = polish(&p, &PolishRequest { operations: ops(&["harmonize"]), ..Default::default() }).unwrap();
        assert_eq!(out.project.tracks.len(), 3);
        assert!(out.log[0].contains("配和声"));
        let a = analyze_chords(&p).unwrap();
        assert!(a.source.contains("和声器"));
        assert!(!a.timeline.is_empty());
        let full = compose(&ComposeSpec { style: "pop".into(), bars: Some(16), seed: Some(1), ..Default::default() }).unwrap().0;
        let a2 = analyze_chords(&full).unwrap();
        assert!(a2.source.contains("直方图"), "{}", a2.source);
        let out = polish(&full, &PolishRequest { operations: ops(&["add_bass", "extend_ending", "mix_balance", "add_counter", "add_arp", "add_chords"]), ..Default::default() }).unwrap();
        assert!(out.log.iter().all(|l| !l.contains("跳过")), "{:?}", out.log);
        assert!(out.changes.meta.is_some(), "extend_ending changes loop end");
        assert!(out.project.song_end() > full.song_end());
    }

    #[test]
    fn metadata_ops() {
        let p = demo();
        let id = p.tracks[0].id.clone();
        let out = polish(&p, &PolishRequest {
            operations: vec![
                PolishOp { op: "instrument".into(), instrument: Some("flute".into()), tracks: vec![id.clone()], ..Default::default() },
                PolishOp { op: "volume".into(), amount: Some(0.5), tracks: vec![id.clone()], ..Default::default() },
                PolishOp { op: "rename".into(), name: Some("主旋律".into()), tracks: vec![id.clone()], ..Default::default() },
                PolishOp { op: "instrument".into(), instrument: Some("drums".into()), tracks: vec![id.clone()], ..Default::default() },
            ],
            ..Default::default()
        })
        .unwrap();
        assert_eq!(out.project.tracks[0].inst, "flute");
        assert_eq!(out.project.tracks[0].name, "主旋律");
        assert!(out.log[3].contains("不能互换"));
        assert_eq!(out.changes.replace_tracks.len(), 1);
    }
}

//! 旋律配和声（Music Composer Ⅱ `harmony.mjs` 1.2.0 的 Rust 移植）。
//!
//! 给定一段旋律（v3 乐谱中的一个有音高声部），按窗口评估候选和弦、用 Viterbi 选择和弦路径，
//! 再以声部配置规则生成钢琴和弦轨与低音轨。全部发声锚定真实旋律起音。
//! 常量与评分系数与 Ⅱ 完全一致，输出 `analysis` 结构保留同样的字段。

use std::collections::{HashMap, HashSet};

use mc_core::model::{Event, Origin, ReviewStatus, Score, ScoreTrack, Timebase};
use serde::Serialize;

// ---------------------------------------------------------------------------
// 基础
// ---------------------------------------------------------------------------

pub const HARMONY_VERSION: &str = "1.2.0";
pub const HARMONY_TRACK_ID: &str = "mc3_piano_harmony";
pub const BASS_TRACK_ID: &str = "mc3_piano_bass";

pub const HARMONY_SOURCES: [&str; 5] = [
    "https://iastate.pressbooks.pub/comprehensivemusicianship/chapter/11-5-harmonizing-a-melody-with-non-chord-tones-tutorial/",
    "https://viva.pressbooks.pub/openmusictheory/chapter/embellishing-tones/",
    "https://openmusictheory.github.io/harmonicFunctions.html",
    "https://openmusictheory.github.io/cadenceTypes.html",
    "https://pressbooks.nebraska.edu/openmusictheory/chapter/modal-schemas/",
];

const SHARP: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLAT: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
const NATURAL: [i64; 7] = [0, 2, 4, 5, 7, 9, 11]; // C D E F G A B
const LETTERS: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];

pub const MODES: [(&str, [i64; 7]); 7] = [
    ("major", [0, 2, 4, 5, 7, 9, 11]),
    ("minor", [0, 2, 3, 5, 7, 8, 10]),
    ("dorian", [0, 2, 3, 5, 7, 9, 10]),
    ("mixolydian", [0, 2, 4, 5, 7, 9, 10]),
    ("lydian", [0, 2, 4, 6, 7, 9, 11]),
    ("phrygian", [0, 1, 3, 5, 7, 8, 10]),
    ("locrian", [0, 1, 3, 5, 6, 8, 10]),
];

#[inline]
pub fn pc(n: i64) -> i64 {
    ((n % 12) + 12) % 12
}

#[inline]
fn clamp(n: f64, lo: f64, hi: f64) -> f64 {
    n.max(lo).min(hi)
}

fn round5(n: f64) -> f64 {
    (n * 1e5).round() / 1e5
}

fn overlap(start: f64, duration: f64, a: f64, b: f64) -> f64 {
    (start + duration).min(b) - start.max(a)
}

fn distance(a: i64, b: i64) -> i64 {
    pc(a - b).min(pc(b - a))
}

fn accent(start: f64, beats_per_bar: f64) -> f64 {
    let x = (start % beats_per_bar + beats_per_bar) % beats_per_bar;
    if (x).abs() < 0.12 || (x - beats_per_bar).abs() < 0.12 {
        return 2.0;
    }
    if beats_per_bar == 4.0 && (x - 2.0).abs() < 0.12 {
        return 1.6;
    }
    if (x - x.round()).abs() < 0.12 {
        return 1.2;
    }
    0.75
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Major,
    Minor,
    Diminished,
    Augmented,
    Dominant7,
    Major7,
    Minor7,
    HalfDiminished7,
    Sus2,
    Sus4,
}

impl Quality {
    fn shape(self) -> &'static [i64] {
        match self {
            Quality::Major => &[0, 4, 7],
            Quality::Minor => &[0, 3, 7],
            Quality::Diminished => &[0, 3, 6],
            Quality::Augmented => &[0, 4, 8],
            Quality::Dominant7 => &[0, 4, 7, 10],
            Quality::Major7 => &[0, 4, 7, 11],
            Quality::Minor7 => &[0, 3, 7, 10],
            Quality::HalfDiminished7 => &[0, 3, 6, 10],
            Quality::Sus2 => &[0, 2, 7],
            Quality::Sus4 => &[0, 5, 7],
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Quality::Major => "",
            Quality::Minor => "m",
            Quality::Diminished => "dim",
            Quality::Augmented => "aug",
            Quality::Dominant7 => "7",
            Quality::Major7 => "maj7",
            Quality::Minor7 => "m7",
            Quality::HalfDiminished7 => "m7b5",
            Quality::Sus2 => "sus2",
            Quality::Sus4 => "sus4",
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Quality::Major => "major",
            Quality::Minor => "minor",
            Quality::Diminished => "diminished",
            Quality::Augmented => "augmented",
            Quality::Dominant7 => "dominant7",
            Quality::Major7 => "major7",
            Quality::Minor7 => "minor7",
            Quality::HalfDiminished7 => "halfDiminished7",
            Quality::Sus2 => "sus2",
            Quality::Sus4 => "sus4",
        }
    }

    fn is_sus(self) -> bool {
        matches!(self, Quality::Sus2 | Quality::Sus4)
    }
}

const ALL_QUALITIES: [Quality; 10] = [
    Quality::Major,
    Quality::Minor,
    Quality::Diminished,
    Quality::Augmented,
    Quality::Dominant7,
    Quality::Major7,
    Quality::Minor7,
    Quality::HalfDiminished7,
    Quality::Sus2,
    Quality::Sus4,
];

// ---------------------------------------------------------------------------
// 错误
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{0}")]
pub struct HarmonyError(pub String);

impl HarmonyError {
    fn msg(s: impl Into<String>) -> HarmonyError {
        HarmonyError(s.into())
    }
}

fn bounded(n: Option<f64>, fallback: f64, lo: f64, hi: f64, label: &str) -> Result<f64, HarmonyError> {
    let v = match n {
        None => fallback,
        Some(x) => x,
    };
    if !v.is_finite() || v < lo || v > hi {
        return Err(HarmonyError::msg(format!("{label} 必须在 {}..{} 范围内", fmt(lo), fmt(hi))));
    }
    Ok(v)
}

fn fmt(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

// ---------------------------------------------------------------------------
// 调性
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KeyAlt {
    pub name: String,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Key {
    pub root: i64,
    pub mode: String,
    pub name: String,
    pub flat: bool,
    pub source: &'static str,
    pub confidence: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub alternatives: Vec<KeyAlt>,
}

impl Key {
    pub fn scale(&self) -> [i64; 7] {
        MODES.iter().find(|(m, _)| *m == self.mode).map(|(_, s)| *s).unwrap_or(MODES[0].1)
    }
}

fn parse_key(value: &str) -> Result<Key, HarmonyError> {
    let v = value.trim();
    let re_match = split_key(v);
    let Some((letter, acc, mode_raw)) = re_match else {
        return Err(HarmonyError::msg("调性/调式格式示例：Db major、A minor、D dorian、C mixolydian"));
    };
    let li = LETTERS.iter().position(|l| l.eq_ignore_ascii_case(&letter)).unwrap_or(0);
    let mut root = NATURAL[li];
    if acc == "#" {
        root += 1;
    } else if acc == "b" {
        root -= 1;
    }
    let root = pc(root);
    let mode = match mode_raw.as_str() {
        "ionian" => "major",
        "aeolian" => "minor",
        m => m,
    };
    Ok(Key {
        root,
        mode: mode.to_string(),
        name: format!("{}{} {}", letter.to_uppercase(), acc, mode),
        flat: acc == "b" || v == "F major" || v == "D minor",
        source: "specified",
        confidence: None,
        alternatives: vec![],
    })
}

/// 解析 "Db major" / "A minor" / "D dorian"：返回 (字母, 升降号, 调式)
fn split_key(v: &str) -> Option<(String, String, String)> {
    let bytes: Vec<char> = v.chars().collect();
    if bytes.is_empty() {
        return None;
    }
    let letter = bytes[0].to_ascii_uppercase();
    if !LETTERS.contains(&letter.to_string().as_str()) {
        return None;
    }
    let mut i = 1;
    let mut acc = String::new();
    if i < bytes.len() && (bytes[i] == '#' || bytes[i] == 'b') {
        acc.push(bytes[i]);
        i += 1;
    }
    // 至少一个空格
    let mut spaces = 0;
    while i < bytes.len() && bytes[i] == ' ' {
        spaces += 1;
        i += 1;
    }
    if spaces == 0 {
        return None;
    }
    let mode: String = bytes[i..].iter().collect();
    let ok = ["major", "minor", "ionian", "aeolian", "dorian", "mixolydian", "lydian", "phrygian", "locrian"].contains(&mode.as_str());
    if !ok {
        return None;
    }
    Some((letter.to_string(), acc, mode))
}

const PROFILE_MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const PROFILE_MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

/// 把前端音阶 id 映射到和声调式；返回 None 表示需要估计
pub fn scale_id_to_mode(scale_id: &str) -> Option<&'static str> {
    match scale_id {
        "major" | "pentaMajor" => Some("major"),
        "minor" | "harmMinor" | "melMinor" | "pentaMinor" | "blues" => Some("minor"),
        "dorian" => Some("dorian"),
        "phrygian" => Some("phrygian"),
        "lydian" => Some("lydian"),
        "mixolydian" => Some("mixolydian"),
        _ => None,
    }
}

fn estimate_key(notes: &[MelNote], beats_per_bar: f64) -> Key {
    let mut weights = [0.0f64; 12];
    for n in notes {
        weights[pc(n.pitch) as usize] += n.duration.min(4.0) * accent(n.start, beats_per_bar);
    }
    let sum: f64 = weights.iter().sum();
    let sum = if sum == 0.0 { 1.0 } else { sum };
    let first = notes.first();
    let last = notes.last();
    struct Cand {
        key: Key,
        score: f64,
    }
    let mut cands: Vec<Cand> = Vec::with_capacity(84);
    for root in 0..12i64 {
        for (mode, scale) in MODES.iter() {
            let profile = match *mode {
                "major" => Some(&PROFILE_MAJOR),
                "minor" => Some(&PROFILE_MINOR),
                _ => None,
            };
            let mut value = 0.0;
            for p in 0..12usize {
                let rel = pc(p as i64 - root) as usize;
                let contrib = match profile {
                    Some(pr) => pr[rel] / 6.35,
                    None => {
                        if scale.contains(&(rel as i64)) {
                            0.67
                        } else {
                            -0.5
                        }
                    }
                };
                value += weights[p] * contrib;
            }
            value /= sum;
            value += (weights[root as usize] / sum) * 0.3;
            if last.map(|n| pc(n.pitch) == root).unwrap_or(false) {
                value += 0.1;
            }
            if first.map(|n| pc(n.pitch) == root).unwrap_or(false) {
                value += 0.035;
            }
            if profile.is_none() {
                value -= 0.08;
            }
            let name = format!("{} {}", FLAT[root as usize], mode);
            cands.push(Cand {
                key: Key { root, mode: mode.to_string(), name: name.clone(), flat: FLAT[root as usize].contains('b') || name == "F major" || name == "D minor", source: "estimated", confidence: None, alternatives: vec![] },
                score: value,
            });
        }
    }
    cands.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    let second = cands.get(1).map(|c| c.score).unwrap_or(cands[0].score);
    let confidence = round5(clamp((cands[0].score - second) * 4.0, 0.0, 0.85));
    let alternatives = cands.iter().skip(1).take(3).map(|c| KeyAlt { name: c.key.name.clone(), score: round5(c.score) }).collect();
    let mut chosen = cands.remove(0).key;
    chosen.confidence = Some(confidence);
    chosen.alternatives = alternatives;
    chosen
}

// ---------------------------------------------------------------------------
// 候选和弦
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Function {
    T,
    PD,
    D,
    Color,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Candidate {
    pub root: i64,
    pub quality: Quality,
    pub tones: Vec<i64>,
    pub name: String,
    pub degree: usize,
    pub roman: String,
    pub function: Function,
    pub altered: bool,
}

fn note_name(root: i64, degree: usize, key: &Key) -> String {
    let ki = LETTERS.iter().position(|l| key.name.starts_with(*l)).unwrap_or(0);
    let letter = LETTERS[(ki + degree) % 7];
    let li = LETTERS.iter().position(|l| *l == letter).unwrap_or(0);
    let mut delta = pc(root - NATURAL[li]);
    if delta > 6 {
        delta -= 12;
    }
    if delta.abs() <= 2 {
        let acc = if delta > 0 { "#" } else { "b" };
        format!("{}{}", letter, acc.repeat(delta.unsigned_abs() as usize))
    } else if key.flat {
        FLAT[root as usize].to_string()
    } else {
        SHARP[root as usize].to_string()
    }
}

fn roman(degree: usize) -> &'static str {
    ["I", "II", "III", "IV", "V", "VI", "VII"][degree % 7]
}

fn make_candidates(key: &Key, style: &str) -> Vec<Candidate> {
    let scale = key.scale();
    let mut all: Vec<Candidate> = Vec::new();
    let push = |root: i64, quality: Quality, degree: usize, altered: bool, all: &mut Vec<Candidate>| {
        let name = format!("{}{}", note_name(root, degree, key), quality.suffix());
        if all.iter().any(|c| c.name == name) {
            return;
        }
        let interval = pc(root - key.root);
        let accidental = pc(interval - MODES[0].1[degree % 7]);
        let prefix = if accidental == 11 { "b" } else if accidental == 1 { "#" } else { "" };
        let lower = matches!(quality, Quality::Minor | Quality::Diminished | Quality::HalfDiminished7);
        let symbol = match quality {
            Quality::Major7 => "maj7",
            Quality::HalfDiminished7 => "ø7",
            Quality::Diminished => "°",
            Quality::Dominant7 | Quality::Minor7 => "7",
            q if q.is_sus() => q.as_str(),
            _ => "",
        };
        let function = if interval == 0 {
            Function::T
        } else if interval == 2 || interval == 5 {
            Function::PD
        } else if interval == 7 || interval == 11 {
            Function::D
        } else {
            Function::Color
        };
        all.push(Candidate {
            root,
            quality,
            tones: quality.shape().iter().map(|t| pc(root + t)).collect(),
            name,
            degree,
            roman: format!("{}{}{}", prefix, if lower { roman(degree).to_lowercase() } else { roman(degree).to_string() }, symbol),
            function,
            altered,
        });
    };
    for i in 0..7usize {
        let triad = [0, pc(scale[(i + 2) % 7] - scale[i]), pc(scale[(i + 4) % 7] - scale[i])];
        let seventh = [triad[0], triad[1], triad[2], pc(scale[(i + 6) % 7] - scale[i])];
        for q in ALL_QUALITIES {
            let sh = q.shape();
            if sh.len() == 3 && sh == triad {
                push(pc(key.root + scale[i]), q, i, false, &mut all);
            }
            if sh.len() == 4 && sh == seventh {
                push(pc(key.root + scale[i]), q, i, false, &mut all);
            }
        }
        for q in [Quality::Sus2, Quality::Sus4] {
            if q.shape().iter().all(|n| scale.contains(&pc(n + scale[i]))) {
                push(pc(key.root + scale[i]), q, i, false, &mut all);
            }
        }
    }
    if key.mode == "minor" && style != "modal" {
        push(pc(key.root + 7), Quality::Major, 4, true, &mut all);
        push(pc(key.root + 7), Quality::Dominant7, 4, true, &mut all);
        push(pc(key.root + 11), Quality::Diminished, 6, true, &mut all);
    }
    all
}

// ---------------------------------------------------------------------------
// 旋律音符与窗口
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct MelNote {
    pub id: String,
    /// 拍
    pub start: f64,
    /// 拍
    pub duration: f64,
    pub pitch: i64,
    pub velocity: f64,
    /// 原始单位的起音
    pub orig_start: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NonChord {
    pub note_id: String,
    pub pitch: i64,
    pub start_beat: f64,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alt {
    pub chord: String,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct Window {
    start: f64,
    end: f64,
    notes: Vec<usize>,
    target_start: Option<f64>,
    anchor_note_id: Option<String>,
    chord: Option<Candidate>,
    fit: Option<Fit>,
    alternatives: Vec<Alt>,
    confidence: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Fit {
    score: f64,
    coverage: f64,
    non_chord: Vec<NonChord>,
    clash: f64,
}

fn window_at(notes: &[MelNote], start: f64, end: f64, target_start: Option<f64>, anchor: Option<String>) -> Window {
    Window {
        start,
        end,
        notes: (0..notes.len()).filter(|&i| notes[i].start < end && notes[i].start + notes[i].duration > start).collect(),
        target_start,
        anchor_note_id: anchor,
        chord: None,
        fit: None,
        alternatives: vec![],
        confidence: 0.0,
    }
}

fn windows_for(notes: &[MelNote], end: f64, span: f64) -> Vec<Window> {
    let mut out = Vec::new();
    let mut start = 0.0;
    while start < end - 1e-6 {
        let stop = (start + span).min(end);
        let members: Vec<usize> = (0..notes.len()).filter(|&i| overlap(notes[i].start, notes[i].duration, start, stop) > 1e-6).collect();
        out.push(Window { start, end: stop, notes: members, target_start: None, anchor_note_id: None, chord: None, fit: None, alternatives: vec![], confidence: 0.0 });
        start += span;
    }
    out
}

fn best_fit(w: &Window, cands: &[Candidate], notes: &[MelNote], bpb: f64) -> f64 {
    cands.iter().map(|c| evaluate(w, c, notes, bpb).score).fold(f64::NEG_INFINITY, f64::max)
}

fn select_windows(notes: &[MelNote], end: f64, bpb: f64, rhythm: &str, cands: &[Candidate]) -> Vec<Window> {
    let span = match rhythm {
        "half" => bpb / 2.0,
        _ => bpb,
    };
    let bars = windows_for(notes, end, span);
    if rhythm != "auto" {
        return bars;
    }
    let mut out = Vec::new();
    for w in bars {
        let mid = w.start + bpb / 2.0;
        if mid >= w.end {
            out.push(w);
            continue;
        }
        let mut left = w.clone();
        left.end = mid;
        left.notes = w.notes.iter().copied().filter(|&i| overlap(notes[i].start, notes[i].duration, w.start, mid) > 0.0).collect();
        let mut right = w.clone();
        right.start = mid;
        right.notes = w.notes.iter().copied().filter(|&i| overlap(notes[i].start, notes[i].duration, mid, w.end) > 0.0).collect();
        let whole = best_fit(&w, cands, notes, bpb);
        if !left.notes.is_empty() && !right.notes.is_empty() && (best_fit(&left, cands, notes, bpb) + best_fit(&right, cands, notes, bpb)) / 2.0 - whole > 0.85 {
            out.push(left);
            out.push(right);
        } else {
            out.push(w);
        }
    }
    out
}

fn nearest_onset(notes: &[MelNote], target: f64, tolerance: f64, after: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, n) in notes.iter().enumerate() {
        if n.start > after && (n.start - target).abs() <= tolerance + 1e-9 {
            let d = (n.start - target).abs();
            if best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, i));
            }
        }
    }
    best.map(|(_, i)| i)
}

struct Anchor {
    note: usize,
    target: f64,
}

fn anchor_windows(notes: &[MelNote], end: f64, anchor_ids: &[String]) -> Result<Vec<Window>, HarmonyError> {
    if anchor_ids.is_empty() || anchor_ids.len() > 1200 {
        return Err(HarmonyError::msg("和声计划锚点必须是1..1200个旋律音符ID"));
    }
    if notes.is_empty() || anchor_ids[0] != notes[0].id {
        return Err(HarmonyError::msg("和声计划必须包含首个旋律起音作为第一个锚点"));
    }
    let by_id: HashMap<&str, usize> = notes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let mut prev = f64::NEG_INFINITY;
    let mut anchors = Vec::with_capacity(anchor_ids.len());
    for id in anchor_ids {
        let Some(&i) = by_id.get(id.as_str()) else {
            return Err(HarmonyError::msg("和声计划锚点必须存在、唯一并按真实起音先后排列"));
        };
        if notes[i].start <= prev {
            return Err(HarmonyError::msg("和声计划锚点必须存在、唯一并按真实起音先后排列"));
        }
        prev = notes[i].start;
        anchors.push(i);
    }
    let mut out = Vec::with_capacity(anchors.len());
    for (k, &i) in anchors.iter().enumerate() {
        let stop = anchors.get(k + 1).map(|&j| notes[j].start).unwrap_or(end);
        out.push(window_at(notes, notes[i].start, stop, None, Some(notes[i].id.clone())));
    }
    Ok(out)
}

fn onset_windows(notes: &[MelNote], end: f64, span: f64) -> Vec<Window> {
    let first = &notes[0];
    let last = notes.last().unwrap();
    let mut anchors: Vec<Anchor> = vec![Anchor { note: 0, target: first.start }];
    let tolerance = 1.0f64.min(span / 4.0);
    let mut target = first.start + span;
    while target <= last.start + 1e-9 {
        let after = notes[anchors.last().unwrap().note].start + span * 0.5;
        if let Some(i) = nearest_onset(notes, target, tolerance, after) {
            anchors.push(Anchor { note: i, target });
        }
        target += span;
    }
    let mut resumes: Vec<Anchor> = Vec::new();
    let mut held_until = first.start + first.duration;
    for i in 1..notes.len() {
        if notes[i].start - held_until >= 2.0f64.min(span / 2.0) {
            resumes.push(Anchor { note: i, target: notes[i].start });
        }
        held_until = held_until.max(notes[i].start + notes[i].duration);
    }
    let kept: Vec<Anchor> = anchors
        .into_iter()
        .filter(|a| !resumes.iter().any(|r| notes[a.note].start > notes[r.note].start && notes[a.note].start - notes[r.note].start < tolerance))
        .collect();
    let mut by_start: Vec<(f64, Anchor)> = Vec::new();
    for a in kept.into_iter().chain(resumes.into_iter()) {
        let s = notes[a.note].start;
        if let Some(slot) = by_start.iter_mut().find(|(k, _)| (*k - s).abs() < 1e-12) {
            slot.1 = a;
        } else {
            by_start.push((s, a));
        }
    }
    by_start.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let mut out = Vec::with_capacity(by_start.len());
    for (k, (_, a)) in by_start.iter().enumerate() {
        let stop = by_start.get(k + 1).map(|(_, b)| notes[b.note].start).unwrap_or(end);
        out.push(window_at(notes, notes[a.note].start, stop, Some(a.target), Some(notes[a.note].id.clone())));
    }
    out
}

// ---------------------------------------------------------------------------
// 评估
// ---------------------------------------------------------------------------

fn non_chord_kind(note: &MelNote, index: usize, notes: &[MelNote], cand: &Candidate, bpb: f64) -> &'static str {
    let prev = index.checked_sub(1).map(|i| &notes[i]);
    let next = notes.get(index + 1);
    let gap = |a: &MelNote, b: &MelNote| b.start - a.start - a.duration;
    let near_next = next.map(|n| gap(note, n) < 0.3).unwrap_or(false);
    let near_prev = prev.map(|p| gap(p, note) < 0.3).unwrap_or(false);
    let step_in = prev.map(|p| note.pitch - p.pitch).unwrap_or(99);
    let step_out = next.map(|n| n.pitch - note.pitch).unwrap_or(99);
    let is_tone = |n: &MelNote| cand.tones.contains(&pc(n.pitch));
    if note.duration <= 1.0 && accent(note.start, bpb) < 1.4 && near_next && near_prev && prev.map(is_tone).unwrap_or(false) && next.map(is_tone).unwrap_or(false) && step_in.abs() <= 2 && step_out.abs() <= 2 {
        if step_in * step_out > 0 {
            return "passing";
        }
        if let (Some(p), Some(n)) = (prev, next) {
            if p.pitch == n.pitch && step_in != 0 {
                return "neighbor";
            }
        }
    }
    "unresolved"
}

fn evaluate(w: &Window, cand: &Candidate, notes: &[MelNote], bpb: f64) -> Fit {
    let mut total = 0.0;
    let mut support = 0.0;
    let mut chord_weight = 0.0;
    let mut clash = 0.0;
    let mut observed: HashSet<i64> = HashSet::new();
    let mut non_chord: Vec<NonChord> = Vec::new();
    for &i in &w.notes {
        let note = &notes[i];
        let len = overlap(note.start, note.duration, w.start, w.end);
        let onset = note.start >= w.start - 1e-6 && note.start < w.end;
        let weight = len * (if onset { accent(note.start, bpb) } else { 1.35 }) * (0.8 + 0.2 * note.velocity);
        total += weight;
        let p = pc(note.pitch);
        observed.insert(p);
        if cand.tones.contains(&p) {
            support += weight;
            chord_weight += weight;
        } else {
            let kind = non_chord_kind(note, i, notes, cand, bpb);
            support -= weight * (if kind == "unresolved" { 1.25 } else { 0.12 });
            if kind == "unresolved" && cand.tones.iter().any(|t| distance(p, *t) == 1) {
                clash += weight;
            }
            non_chord.push(NonChord { note_id: note.id.clone(), pitch: note.pitch, start_beat: round5(note.start), kind: kind.to_string(), context: None });
        }
    }
    if total == 0.0 {
        return Fit { score: 0.0, coverage: 0.0, non_chord: vec![], clash: 0.0 };
    }
    let mut value = (5.0 * support) / total - (0.4 * clash) / total;
    if cand.tones.len() == 4 {
        value -= if observed.contains(&cand.tones[3]) { 0.14 } else { 1.1 };
        if !observed.contains(&cand.tones[1]) {
            value -= 0.4;
        }
    }
    if cand.quality.is_sus() {
        let third = pc(cand.root + if cand.quality == Quality::Sus2 { 2 } else { 5 });
        value -= if observed.contains(&third) { 0.45 } else { 1.4 };
    }
    if cand.altered {
        value -= 0.16;
    }
    // window.key 在 Ⅱ 里随窗口携带；这里以 evaluate 的调用方保证 key.root 一致，由 transitions 处理调性，
    // 为保持数值一致，主音加成放在 choose_path 内部无法拆分，故在 Window 上缓存 key root。
    Fit { score: value, coverage: chord_weight / total, non_chord, clash: clash / total }
}

fn transitions(a: &Candidate, b: &Candidate, style: &str, key_root: i64) -> f64 {
    if a.name == b.name {
        return 0.18;
    }
    let mut value = -0.08;
    let common = a.tones.iter().filter(|n| b.tones.contains(n)).count() as f64;
    value += common * 0.035;
    if style != "modal" {
        if a.function == Function::T && b.function == Function::PD {
            value += 0.12;
        }
        if a.function == Function::PD && b.function == Function::D {
            value += 0.2;
        }
        if a.function == Function::D && b.root == key_root {
            value += 0.35;
        }
        if a.function == Function::D && b.function == Function::PD {
            value -= 0.15;
        }
    } else if b.root == key_root {
        value += 0.12;
    }
    value
}

fn choose_path(windows: &mut [Window], cands: &[Candidate], notes: &[MelNote], bpb: f64, style: &str, key: &Key) {
    let n = windows.len();
    let m = cands.len();
    let mut emissions: Vec<Vec<Fit>> = windows.iter().map(|w| cands.iter().map(|c| evaluate(w, c, notes, bpb)).collect()).collect();
    // 主音加成（Ⅱ 在 evaluate 内以 window.key 完成）
    for (i, w) in windows.iter().enumerate() {
        for (j, c) in cands.iter().enumerate() {
            if c.root == key.root && !w.notes.is_empty() {
                emissions[i][j].score += 0.07;
            }
        }
    }
    let mut values = vec![vec![f64::NEG_INFINITY; m]; n];
    let mut parents = vec![vec![-1i64; m]; n];
    for i in 0..n {
        for j in 0..m {
            let mut best = f64::NEG_INFINITY;
            let mut from = -1i64;
            if i == 0 || windows[i].notes.is_empty() || windows[i - 1].notes.is_empty() {
                best = 0.0;
            } else {
                for k in 0..m {
                    let v = values[i - 1][k] + transitions(&cands[k], &cands[j], style, key.root);
                    if v > best {
                        best = v;
                        from = k as i64;
                    }
                }
            }
            values[i][j] = best + emissions[i][j].score;
            parents[i][j] = from;
        }
    }
    let mut chosen = vec![0usize; n];
    let mut end = n as i64 - 1;
    while end >= 0 {
        let e = end as usize;
        let mut j = 0;
        for k in 1..m {
            if values[e][k] > values[e][j] {
                j = k;
            }
        }
        let mut i = e as i64;
        while i >= 0 {
            chosen[i as usize] = j;
            let p = parents[i as usize][j];
            if p < 0 {
                i -= 1;
                break;
            }
            j = p as usize;
            i -= 1;
        }
        end = i;
    }
    for (i, w) in windows.iter_mut().enumerate() {
        if w.notes.is_empty() {
            w.chord = None;
            w.fit = None;
            w.alternatives = vec![];
            w.confidence = 0.0;
            continue;
        }
        let idx = chosen[i];
        let fit = emissions[i][idx].clone();
        let mut alts: Vec<Alt> = cands.iter().enumerate().map(|(j, c)| Alt { chord: c.name.clone(), score: round5(emissions[i][j].score) }).collect();
        alts.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
        let alts: Vec<Alt> = alts.into_iter().filter(|a| a.chord != cands[idx].name).take(3).collect();
        let margin = fit.score - alts.first().map(|a| a.score).unwrap_or(fit.score);
        w.confidence = round5(clamp(0.45 + margin * 0.16, 0.05, 0.95));
        w.chord = Some(cands[idx].clone());
        w.fit = Some(fit);
        w.alternatives = alts;
    }
}

fn annotate_cross_harmony(windows: &mut [Window], notes: &[MelNote]) {
    for i in 0..windows.len() {
        let Some(fit) = windows[i].fit.clone() else { continue };
        let w = &windows[i];
        let before = i.checked_sub(1).and_then(|k| windows.get(k)).and_then(|x| x.chord.clone());
        let after = windows.get(i + 1).and_then(|x| x.chord.clone());
        let Some(chord) = &w.chord else { continue };
        let mut new_fit = fit.clone();
        for item in new_fit.non_chord.iter_mut() {
            if item.kind != "unresolved" {
                continue;
            }
            let Some(ni) = notes.iter().position(|n| n.id == item.note_id) else { continue };
            let note = &notes[ni];
            let next = notes.get(ni + 1);
            // suspension
            if let Some(b) = &before {
                let held = note.start < w.start - 0.01 && note.start + note.duration > w.start;
                let repeated = ni > 0 && notes[ni - 1].pitch == note.pitch && notes[ni - 1].start + notes[ni - 1].duration > w.start - 0.15 && (note.start - w.start).abs() < 0.15;
                if b.tones.contains(&pc(note.pitch)) && (held || repeated) {
                    if let Some(nx) = next {
                        if nx.start >= w.start && nx.start < w.end && nx.start - (note.start + note.duration) < 0.3 && nx.pitch - note.pitch >= -2 && nx.pitch - note.pitch < 0 && chord.tones.contains(&pc(nx.pitch)) {
                            item.kind = "suspension".into();
                            item.context = Some("prepared_in_previous_chord_and_resolved_down".into());
                            continue;
                        }
                    }
                }
            }
            // anticipation
            if let Some(a) = &after {
                let note_end = note.start + note.duration;
                let cond_a = note_end >= w.end && note_end > windows[i + 1].start;
                let cond_b = next.map(|nx| nx.pitch == note.pitch && (nx.start - w.end).abs() < 0.15 && nx.start - note_end < 0.2).unwrap_or(false);
                if a.tones.contains(&pc(note.pitch)) && note.duration <= 0.5 && note.start >= w.end - 0.5 && note.start < w.end && (cond_a || cond_b) {
                    item.kind = "anticipation".into();
                    item.context = Some("next_chord_tone_appears_before_boundary".into());
                }
            }
        }
        windows[i].fit = Some(new_fit);
    }
}

// ---------------------------------------------------------------------------
// 声部配置
// ---------------------------------------------------------------------------

fn voicings(chord: &Candidate, ceiling: i64) -> Vec<Vec<i64>> {
    let tones = &chord.tones;
    let mut out = Vec::new();
    for inversion in 0..tones.len() {
        let mut rotated: Vec<i64> = tones[inversion..].to_vec();
        rotated.extend_from_slice(&tones[..inversion]);
        for base in 45..=ceiling {
            if pc(base) != rotated[0] {
                continue;
            }
            let mut pitches = vec![base];
            for tone in rotated.iter().skip(1) {
                let mut next = *pitches.last().unwrap() + 1;
                while pc(next) != *tone {
                    next += 1;
                }
                pitches.push(next);
            }
            if *pitches.last().unwrap() <= ceiling && pitches.last().unwrap() - base <= 17 {
                out.push(pitches);
            }
        }
    }
    out
}

fn best_voicing(chord: &Candidate, ceiling: i64, previous: Option<&[i64]>, style: &str) -> Result<Vec<i64>, HarmonyError> {
    let choices: Vec<Vec<i64>> = voicings(chord, ceiling)
        .into_iter()
        .filter(|pitches| (33..=48).any(|bass| pc(bass) == chord.root && bass <= pitches[0] - 5))
        .collect();
    if choices.is_empty() {
        return Err(HarmonyError::msg("旋律音区过低，无法在其下配置完整钢琴和弦；请选择较高旋律声部"));
    }
    let rank = |pitches: &[i64]| -> f64 {
        let mut cost = (pitches.iter().sum::<i64>() as f64 / pitches.len() as f64 - 56.0).abs() * 0.12;
        if let Some(prev) = previous {
            for (i, p) in pitches.iter().enumerate() {
                let old = prev[i.min(prev.len() - 1)];
                let delta = (*p - old).abs();
                cost += delta as f64 + if delta > 7 { delta as f64 * 0.5 } else { 0.0 };
            }
            if style == "tonal" {
                let before = pc(prev.last().unwrap() - prev[0]);
                let after = pc(pitches.last().unwrap() - pitches[0]);
                if [0, 7].contains(&before) && before == after && (pitches[0] - prev[0]) * (pitches.last().unwrap() - prev.last().unwrap()) > 0 {
                    cost += 2.0;
                }
            }
        }
        cost
    };
    let mut choices = choices;
    choices.sort_by(|a, b| rank(a).partial_cmp(&rank(b)).unwrap());
    Ok(choices.remove(0))
}

fn melody_attacks(w: &Window, notes: &[MelNote], pattern: &str, step: f64) -> Vec<usize> {
    let mut uniq: Vec<usize> = Vec::new();
    for &i in &w.notes {
        if notes[i].start >= w.start && notes[i].start < w.end && !uniq.iter().any(|&u| notes[u].start == notes[i].start) {
            uniq.push(i);
        }
    }
    uniq.sort_by(|&a, &b| notes[a].start.partial_cmp(&notes[b].start).unwrap());
    if uniq.is_empty() {
        return vec![];
    }
    if pattern == "sustain" {
        return vec![uniq[0]];
    }
    let selected: Vec<usize> = uniq.clone();
    let mut selected = selected;
    let mut target = notes[uniq[0]].start + step;
    while target < w.end - 1e-9 {
        let after = notes[*selected.last().unwrap()].start;
        if let Some(i) = nearest_onset(notes, target, step * 0.45, after) {
            if uniq.contains(&i) && !selected.contains(&i) {
                selected.push(i);
            }
        }
        target += step;
    }
    selected
}

// ---------------------------------------------------------------------------
// 主入口
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct HarmonizeOptions {
    pub bpm: Option<f64>,
    pub beats_per_bar: Option<f64>,
    pub key: Option<String>,
    pub style: Option<String>,
    pub harmonic_rhythm: Option<String>,
    pub chord_span_bars: Option<f64>,
    pub harmony_anchors: Option<Vec<String>>,
    pub accompaniment_pattern: Option<String>,
    pub melody_mode: Option<String>,
    pub melody_min_pitch: Option<f64>,
    pub melody_track_id: Option<String>,
    #[serde(default)]
    pub replace_harmony: bool,
    #[serde(default)]
    pub repair_short_high_notes: bool,
    /// 和声轨乐器（默认钢琴）
    pub instrument_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Segment {
    pub start_beat: f64,
    pub duration_beats: f64,
    pub start_seconds: f64,
    pub attack_beat: f64,
    pub attack_seconds: f64,
    pub anchor_note_id: String,
    pub target_start_beat: f64,
    pub grid_offset_seconds: f64,
    pub chord: String,
    pub root: i64,
    pub quality: Quality,
    pub roman: String,
    pub function: Function,
    pub confidence: f64,
    pub confidence_kind: &'static str,
    pub coverage: f64,
    pub voicing: Vec<i64>,
    pub bass: i64,
    pub cadence: Option<String>,
    pub reasons: Vec<String>,
    pub non_chord_tones: Vec<NonChord>,
    pub alternatives: Vec<Alt>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Analysis {
    pub version: &'static str,
    pub key: Key,
    pub style: String,
    pub beats_per_bar: f64,
    pub harmonic_rhythm: String,
    pub chord_span_bars: Option<f64>,
    pub accompaniment_pattern: String,
    pub schedule_source: &'static str,
    pub harmony_anchors: Option<Vec<String>>,
    pub alignment: serde_json::Value,
    pub melody_track_id: String,
    pub melody_mode: String,
    pub melody_notes: usize,
    pub melody_timing_repairs: Vec<serde_json::Value>,
    pub segments: Vec<Segment>,
    pub warnings: Vec<String>,
    pub sources: Vec<&'static str>,
    pub review_status: &'static str,
    pub listening_status: &'static str,
}

#[derive(Debug, Clone)]
pub struct HarmonizeResult {
    pub score: Score,
    pub analysis: Analysis,
    pub harmony_track: ScoreTrack,
    pub bass_track: ScoreTrack,
}

fn upper_melody(events: &[MelNote], absolute: bool, min_pitch: f64) -> Result<Vec<MelNote>, HarmonyError> {
    let mut sorted: Vec<&MelNote> = events.iter().filter(|n| n.pitch as f64 >= min_pitch).collect();
    sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap().then(b.pitch.cmp(&a.pitch)));
    if sorted.is_empty() {
        return Err(HarmonyError::msg("指定旋律音区没有音符，请降低 melody_min_pitch"));
    }
    let epsilon = if absolute { 0.065 } else { 0.12 };
    let mut groups: Vec<Vec<&MelNote>> = Vec::new();
    for n in sorted {
        let need_new = groups.last().map(|g| n.start - g[0].start > epsilon).unwrap_or(true);
        if need_new {
            groups.push(vec![]);
        }
        groups.last_mut().unwrap().push(n);
    }
    let upper: Vec<MelNote> = groups.iter().map(|g| g.iter().copied().max_by_key(|n| n.pitch).unwrap().clone()).collect();
    Ok(upper
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mut m = n.clone();
            if let Some(nx) = upper.get(i + 1) {
                m.duration = m.duration.min((nx.start - m.start).max(0.001));
            }
            m
        })
        .collect())
}

/// 极短高音修复（只改时值）
pub fn repair_short_high_notes(notes: &mut [MelNote], score_duration: f64, absolute: bool, bpm: f64) -> Vec<serde_json::Value> {
    let seconds_per_unit = if absolute { 1.0 } else { 60.0 / bpm };
    let beat_seconds = 60.0 / bpm;
    let short_seconds = 0.12f64.min(beat_seconds * 0.25);
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by(|&a, &b| notes[a].start.partial_cmp(&notes[b].start).unwrap());
    let mut next_start = vec![score_duration; notes.len()];
    for k in (0..order.len()).rev() {
        let i = order[k];
        let mut ns = score_duration;
        for &j in &order[k + 1..] {
            if notes[j].start > notes[i].start {
                ns = notes[j].start;
                break;
            }
        }
        next_start[i] = ns;
    }
    let mut repairs = Vec::new();
    for (pos, &i) in order.iter().enumerate() {
        let note = &notes[i];
        if note.pitch < 84 || note.duration * seconds_per_unit >= short_seconds {
            continue;
        }
        let mut neighbours: Vec<f64> = Vec::new();
        for k in pos as i64 - 6..=pos as i64 + 6 {
            if k < 0 || k == pos as i64 || k >= order.len() as i64 {
                continue;
            }
            let d = notes[order[k as usize]].duration * seconds_per_unit;
            if d >= short_seconds && d <= beat_seconds * 2.0 {
                neighbours.push(d);
            }
        }
        neighbours.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let local = neighbours.get((neighbours.len().saturating_sub(1)) / 2).copied().unwrap_or(beat_seconds * 0.5);
        let ns = next_start[i];
        let room = (ns.min(score_duration) - note.start).max(0.0);
        let target = (local / seconds_per_unit).min(beat_seconds / seconds_per_unit).min(room * if ns < score_duration { 0.96 } else { 1.0 });
        if target > note.duration + 1e-9 {
            let (id, pitch, start, original) = (note.id.clone(), note.pitch, note.start, note.duration);
            notes[i].duration = target;
            repairs.push(serde_json::json!({
                "note_id": id, "pitch": pitch,
                "start_seconds": start * seconds_per_unit,
                "original_duration_seconds": original * seconds_per_unit,
                "duration_seconds": target * seconds_per_unit,
                "method": "local_rhythm_bounded_by_next_onset",
            }));
        }
    }
    repairs
}

fn to_mel(events: &[Event], factor: f64) -> Vec<MelNote> {
    let mut v: Vec<MelNote> = events
        .iter()
        .map(|e| MelNote { id: e.id.clone(), start: e.start * factor, duration: e.duration * factor, pitch: e.pitch as i64, velocity: e.velocity, orig_start: e.start })
        .collect();
    v.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap().then(b.pitch.cmp(&a.pitch)));
    v
}

/// 给一段旋律事件（来自一个 v3 声部）配和声，返回和声轨 / 低音轨事件与段落分析。
pub fn harmonize_score(source: &Score, o: &HarmonizeOptions) -> Result<HarmonizeResult, HarmonyError> {
    let bpm = bounded(o.bpm, source.bpm, 30.0, 240.0, "bpm/速度")?;
    let bpb = bounded(o.beats_per_bar, 4.0, 2.0, 7.0, "每小节拍数")?;
    if ![2.0, 3.0, 4.0, 6.0].contains(&bpb) {
        return Err(HarmonyError::msg("每小节拍数支持 2、3、4、6（四分音符拍）"));
    }
    let rhythm = o.harmonic_rhythm.clone().unwrap_or_else(|| "auto".into());
    if !["bar", "half", "auto"].contains(&rhythm.as_str()) {
        return Err(HarmonyError::msg("和声节奏必须是 bar、half 或 auto"));
    }
    let chord_span = match o.chord_span_bars {
        None => None,
        Some(v) => {
            let b = bounded(Some(v), 2.0, 0.5, 4.0, "和弦周期小节数")?;
            if (b * 2.0).fract() != 0.0 {
                return Err(HarmonyError::msg("和弦周期必须为0.5小节的整数倍"));
            }
            Some(b)
        }
    };
    let pattern = o.accompaniment_pattern.clone().unwrap_or_else(|| "sustain".into());
    if !["sustain", "pulse"].contains(&pattern.as_str()) {
        return Err(HarmonyError::msg("伴奏型必须是 sustain 或 pulse"));
    }
    if o.harmony_anchors.is_some() && chord_span.is_some() {
        return Err(HarmonyError::msg("模型和声锚点计划与固定小节周期必须二选一"));
    }
    let melody_mode = o.melody_mode.clone().unwrap_or_else(|| "preserve".into());
    if !["preserve", "upper"].contains(&melody_mode.as_str()) {
        return Err(HarmonyError::msg("旋律模式必须是 preserve 或 upper"));
    }
    let absolute = match source.timebase {
        Timebase::Absolute => true,
        Timebase::Musical => false,
    };
    let track = match &o.melody_track_id {
        Some(id) => source.tracks.iter().find(|t| t.id == *id),
        None => source.tracks.iter().find(|t| !t.is_drum && !t.events.is_empty()),
    }
    .ok_or_else(|| HarmonyError::msg("指定旋律轨没有音符"))?;
    if track.events.is_empty() {
        return Err(HarmonyError::msg("指定旋律轨没有音符"));
    }
    if track.id == HARMONY_TRACK_ID || track.id == BASS_TRACK_ID {
        return Err(HarmonyError::msg("旋律轨不能使用待替换和声的保留ID，请先另存该旋律轨"));
    }
    if source.tracks.iter().filter(|t| t.id != HARMONY_TRACK_ID && t.id != BASS_TRACK_ID).count() > 30 {
        return Err(HarmonyError::msg("新增钢琴和声需要保留两个音轨名额"));
    }
    for e in &track.events {
        if !e.start.is_finite() || e.start < 0.0 || !e.duration.is_finite() || e.duration <= 0.0 || e.pitch.fract() != 0.0 || !(0.0..=127.0).contains(&e.pitch) {
            return Err(HarmonyError::msg("旋律音符时间或音高非法"));
        }
    }
    if track.events.len() > 50000 {
        return Err(HarmonyError::msg("旋律音符超过资源上限"));
    }
    if !o.replace_harmony && source.tracks.iter().any(|t| t.id == HARMONY_TRACK_ID || t.id == BASS_TRACK_ID) {
        return Err(HarmonyError::msg("和声轨已存在；需要明确 replace_harmony=true 才能替换"));
    }

    let factor = if absolute { bpm / 60.0 } else { 1.0 };
    let duration = source.duration * factor;
    if !duration.is_finite() || duration <= 0.0 || duration > 2400.0 || duration * 60.0 / bpm > 600.0 {
        return Err(HarmonyError::msg("乐谱时长超出 600 秒资源上限"));
    }
    let mut notes = to_mel(&track.events, factor);
    if notes.iter().any(|n| n.start + n.duration > duration + 0.001) {
        return Err(HarmonyError::msg("旋律音符超出乐谱时长"));
    }
    if melody_mode == "upper" {
        let min_pitch = bounded(o.melody_min_pitch, 60.0, 48.0, 84.0, "melody_min_pitch")?;
        notes = upper_melody(&notes, absolute, min_pitch)?;
    }
    let mut timing_repairs = Vec::new();
    if o.repair_short_high_notes {
        timing_repairs = repair_short_high_notes(&mut notes, duration, absolute, bpm);
    }

    let key = match o.key.as_deref().map(str::trim) {
        Some(k) if !k.is_empty() && k != "auto" => parse_key(k)?,
        _ => estimate_key(&notes, bpb),
    };
    let effective_style = o.style.clone().unwrap_or_else(|| if key.mode == "major" || key.mode == "minor" { "tonal".into() } else { "modal".into() });
    if !["tonal", "modal"].contains(&effective_style.as_str()) {
        return Err(HarmonyError::msg("style 必须是 tonal 或 modal"));
    }
    let cands = make_candidates(&key, &effective_style);
    let mut windows: Vec<Window> = if let Some(ids) = &o.harmony_anchors {
        anchor_windows(&notes, duration, ids)?
    } else if let Some(span) = chord_span {
        onset_windows(&notes, duration, span * bpb)
    } else {
        select_windows(&notes, duration, bpb, &rhythm, &cands)
    };
    choose_path(&mut windows, &cands, &notes, bpb, &effective_style, &key);
    annotate_cross_harmony(&mut windows, &notes);

    // 生成两条轨
    let inst = o.instrument_id.clone().unwrap_or_else(|| "piano".into());
    let mut harmony = ScoreTrack { id: HARMONY_TRACK_ID.into(), name: "钢琴 · 和声".into(), synth: None, instrument_id: Some(inst.clone()), is_drum: false, gain: 0.44, pan: -0.08, mute: false, solo: false, events: vec![] };
    let mut bass = ScoreTrack { id: BASS_TRACK_ID.into(), name: "钢琴 · 低音".into(), synth: None, instrument_id: Some(inst), is_drum: false, gain: 0.46, pan: 0.0, mute: false, solo: false, events: vec![] };
    let mut used: HashSet<String> = source.tracks.iter().flat_map(|t| t.events.iter().map(|e| e.id.clone())).collect();
    let source_starts: HashMap<u64, f64> = notes.iter().map(|n| (n.start.to_bits(), n.orig_start)).collect();
    let add = |t: &mut ScoreTrack, start: f64, length: f64, pitch: i64, velocity: f64, used: &mut HashSet<String>| -> Result<(), HarmonyError> {
        if length <= 0.01 {
            return Ok(());
        }
        let mut id = format!("{}_{}", t.id, t.events.len() + 1);
        while used.contains(&id) {
            id.push('x');
        }
        used.insert(id.clone());
        let Some(&out_start) = source_starts.get(&start.to_bits()) else {
            return Err(HarmonyError::msg("伴奏触发必须锚定真实旋律起音"));
        };
        let out_dur = (round5(length.min(duration - start) / factor)).min(source.duration - out_start);
        if out_dur <= 0.0 {
            return Ok(());
        }
        t.events.push(Event { id, start: out_start, duration: out_dur, pitch: pitch as f64, velocity, pan: None, drum: None });
        Ok(())
    };

    let mut previous: Option<Vec<i64>> = None;
    let mut previous_bass: Option<i64> = None;
    let mut segments: Vec<Segment> = Vec::new();
    let mut unresolved = 0usize;
    for w in &windows {
        let Some(c) = w.chord.clone() else {
            previous = None;
            previous_bass = None;
            continue;
        };
        let step = 2.0f64.min(bpb / 2.0);
        let attacks = melody_attacks(w, &notes, &pattern, step);
        if attacks.is_empty() {
            continue;
        }
        let first = notes[attacks[0]].start;
        let last = w.end.min(w.notes.iter().map(|&i| notes[i].start + notes[i].duration).fold(f64::NEG_INFINITY, f64::max));
        let min_melody = w.notes.iter().map(|&i| notes[i].pitch).min().unwrap_or(60);
        let ceiling = 71.min(min_melody - 3);
        let pitches = best_voicing(&c, ceiling, previous.as_deref(), &effective_style)?;
        let mut roots: Vec<i64> = (33..=48).filter(|p| pc(*p) == c.root && *p <= pitches[0] - 5).collect();
        roots.sort_by_key(|p| (p - previous_bass.unwrap_or(40)).abs());
        let root = *roots.first().ok_or_else(|| HarmonyError::msg("低音与旋律音区没有可用间隔"))?;
        add(&mut bass, first, (last - first).min((w.end - w.start) * 0.9), root, 0.53, &mut used)?;
        for (index, &ai) in attacks.iter().enumerate() {
            let start = notes[ai].start;
            let next = attacks.get(index + 1).map(|&j| notes[j].start).unwrap_or(last);
            let held = if pattern == "sustain" { (last - start).min((w.end - w.start) * 0.9) } else { (next - start) * 0.86 }.min(last - start);
            let vel = if index == 0 { 0.46 } else { 0.4 };
            for p in &pitches {
                add(&mut harmony, start, held, *p, vel, &mut used)?;
            }
        }
        let fit = w.fit.clone().unwrap();
        unresolved += fit.non_chord.iter().filter(|n| n.kind == "unresolved").count();
        let mut reasons = vec![format!("旋律时值与重音覆盖 {:.0}%", fit.coverage * 100.0), format!("{} / {}", c.roman, func_str(c.function))];
        if fit.non_chord.iter().any(|n| n.kind != "unresolved") {
            reasons.push("经过/邻接/延留音按前后音解释".into());
        }
        if c.altered {
            reasons.push("功能小调升导音候选；未改写旋律".into());
        }
        if previous.is_some() {
            reasons.push("转位优先保留共同音并减少内声部移动".into());
        }
        let prior = segments.last();
        let cadence = if prior.map(|p| p.function == Function::D).unwrap_or(false) && c.root == key.root && (first - (prior.unwrap().start_beat + prior.unwrap().duration_beats)).abs() < 0.01 && effective_style == "tonal" {
            Some("dominant-tonic".to_string())
        } else {
            None
        };
        let target_start = w.target_start.unwrap_or(w.start);
        segments.push(Segment {
            start_beat: round5(w.start),
            duration_beats: round5(w.end - w.start),
            start_seconds: round5(w.start * 60.0 / bpm),
            attack_beat: first,
            attack_seconds: if absolute { source_starts.get(&first.to_bits()).copied().unwrap_or(first) } else { first * 60.0 / bpm },
            anchor_note_id: notes[attacks[0]].id.clone(),
            target_start_beat: target_start,
            grid_offset_seconds: (first - target_start) * 60.0 / bpm,
            chord: c.name.clone(),
            root: c.root,
            quality: c.quality,
            roman: c.roman.clone(),
            function: c.function,
            confidence: w.confidence,
            confidence_kind: "heuristic_margin_not_probability",
            coverage: round5(fit.coverage),
            voicing: pitches.clone(),
            bass: root,
            cadence,
            reasons,
            non_chord_tones: fit.non_chord.clone(),
            alternatives: w.alternatives.clone(),
        });
        previous = Some(pitches);
        previous_bass = Some(root);
    }

    let orig_onsets: HashSet<u64> = track.events.iter().map(|e| (e.start * factor).to_bits()).collect();
    let all_orig: Vec<f64> = track.events.iter().map(|e| e.start * factor).collect();
    let mut max_onset_error = 0.0f64;
    for e in harmony.events.iter().chain(bass.events.iter()) {
        let s = e.start * factor;
        if orig_onsets.contains(&s.to_bits()) {
            continue;
        }
        let m = all_orig.iter().map(|o| (s - o).abs()).fold(f64::INFINITY, f64::min);
        max_onset_error = max_onset_error.max(m);
    }
    let attack_count: HashSet<u64> = harmony.events.iter().map(|e| e.start.to_bits()).collect();
    let mut warnings = vec!["旋律配和弦存在多解；评分权重是第一版工程启发式，置信度不是正确率，仍需人工试听。".to_string()];
    if key.source == "estimated" {
        warnings.push("调性由音符估计，关系大小调/调式可能歧义；可用 key 显式指定。".into());
    }
    if absolute {
        warnings.push("保留原始绝对起音与音长；重音和小节按给定 BPM、从0起算的拍点假设判断。".into());
    }
    if melody_mode == "upper" {
        warnings.push("upper 使用每组近同时起音的最高音作旋律，可能误选装饰音；只在本次输出副本做钢琴缩编。".into());
    }
    if !timing_repairs.is_empty() {
        warnings.push(format!("已保留并按局部节奏补足 {} 个极短高音时值，音高/起音/力度未改；延长时值属于符号编配推定，需试听复核。", timing_repairs.len()));
    }
    if unresolved > 0 {
        warnings.push(format!("{unresolved} 个音符/窗口存在未解释的非和弦音，请优先复核低置信度段落。"));
    }

    let mut score = source.clone();
    score.tracks.retain(|t| t.id != HARMONY_TRACK_ID && t.id != BASS_TRACK_ID);
    score.tracks.push(harmony.clone());
    score.tracks.push(bass.clone());
    score.bpm = bpm;
    if score.origin == Origin::AudioTranscription {
        score.review_status = ReviewStatus::NeedsReview;
    }
    let schedule_source = if o.harmony_anchors.is_some() {
        "agent_plan"
    } else if chord_span.is_some() {
        "regular_onset_grid"
    } else {
        "melody_onset_windows"
    };
    let analysis = Analysis {
        version: HARMONY_VERSION,
        key,
        style: effective_style,
        beats_per_bar: bpb,
        harmonic_rhythm: rhythm,
        chord_span_bars: chord_span,
        accompaniment_pattern: pattern,
        schedule_source,
        harmony_anchors: o.harmony_anchors.clone(),
        alignment: serde_json::json!({
            "mode": "melody_onset",
            "max_onset_error_ms": max_onset_error * (if absolute { 1000.0 } else { 60000.0 / bpm }),
            "attack_count": attack_count.len(),
        }),
        melody_track_id: track.id.clone(),
        melody_mode,
        melody_notes: notes.len(),
        melody_timing_repairs: timing_repairs,
        segments,
        warnings,
        sources: HARMONY_SOURCES.to_vec(),
        review_status: "needs_review",
        listening_status: "not_evaluated",
    };
    Ok(HarmonizeResult { score, analysis, harmony_track: harmony, bass_track: bass })
}

fn func_str(f: Function) -> &'static str {
    match f {
        Function::T => "T",
        Function::PD => "PD",
        Function::D => "D",
        Function::Color => "color",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn melody_score(events: Vec<(f64, f64, i64)>) -> Score {
        let mut s = Score::empty("test");
        s.bpm = 100.0;
        s.duration = 16.0;
        s.tracks.push(ScoreTrack {
            id: "mel".into(),
            name: "Melody".into(),
            synth: None,
            instrument_id: Some("piano".into()),
            is_drum: false,
            gain: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
            events: events.into_iter().enumerate().map(|(i, (st, d, p))| Event { id: format!("m{i}"), start: st, duration: d, pitch: p as f64, velocity: 0.8, pan: None, drum: None }).collect(),
        });
        s
    }

    /// C 大调：E4 E4 F4 G4 | G4 F4 E4 D4 | C4 C4 D4 E4 | E4 D4 D4 (欢乐颂)
    fn ode_to_joy() -> Vec<(f64, f64, i64)> {
        vec![(0.0, 1.0, 64), (1.0, 1.0, 64), (2.0, 1.0, 65), (3.0, 1.0, 67), (4.0, 1.0, 67), (5.0, 1.0, 65), (6.0, 1.0, 64), (7.0, 1.0, 62), (8.0, 1.0, 60), (9.0, 1.0, 60), (10.0, 1.0, 62), (11.0, 1.0, 64), (12.0, 1.5, 64), (13.5, 0.5, 62), (14.0, 2.0, 62)]
    }

    #[test]
    fn key_estimation_and_parse() {
        let k = parse_key("Db major").unwrap();
        assert_eq!(k.root, 1);
        assert!(k.flat);
        assert_eq!(parse_key("A aeolian").unwrap().mode, "minor");
        assert_eq!(parse_key("F major").unwrap().flat, true);
        assert!(parse_key("Cmajor").is_err());
        assert!(parse_key("H minor").is_err());
        let notes = to_mel(&melody_score(ode_to_joy()).tracks[0].events, 1.0);
        let est = estimate_key(&notes, 4.0);
        // 与 Ⅱ 一致：Krumhansl 轮廓对以三音为核心的旋律会偏向关系小调（E 小调），因此工程里通常显式指定调性
        assert_eq!(est.root, 4);
        assert_eq!(est.mode, "minor");
        assert_eq!(est.source, "estimated");
        assert!(est.confidence.unwrap() > 0.0);
        assert_eq!(est.alternatives.len(), 3);
        assert!(est.alternatives.windows(2).all(|w| w[0].score >= w[1].score), "alternatives sorted by score");
    }

    #[test]
    fn candidates_follow_diatonic_table() {
        let key = parse_key("C major").unwrap();
        let c = make_candidates(&key, "tonal");
        let names: Vec<&str> = c.iter().filter(|c| !c.altered && c.quality == Quality::Major || c.quality == Quality::Minor || c.quality == Quality::Diminished).map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["C", "Dm", "Em", "F", "G", "Am", "Bdim"]);
        assert!(c.iter().any(|c| c.name == "G7"));
        assert!(c.iter().any(|c| c.name == "Csus2"));
        assert!(c.iter().any(|c| c.name == "Gsus4"));
        assert!(!c.iter().any(|c| c.name == "Bsus4"), "B sus4 (E) is not diatonic in C");
        let am = parse_key("A minor").unwrap();
        let cm = make_candidates(&am, "tonal");
        assert!(cm.iter().any(|c| c.name == "E" && c.altered));
        assert!(cm.iter().any(|c| c.name == "G#dim" && c.altered));
        let modal = make_candidates(&am, "modal");
        assert!(!modal.iter().any(|c| c.altered));
        let roman_v = c.iter().find(|c| c.name == "G7").unwrap();
        assert_eq!(roman_v.roman, "V7");
        assert_eq!(roman_v.function, Function::D);
        assert_eq!(c.iter().find(|c| c.name == "F").unwrap().function, Function::PD);
        assert_eq!(c.iter().find(|c| c.name == "Am").unwrap().function, Function::Color);
    }

    #[test]
    fn harmonize_ode_to_joy() {
        let src = melody_score(ode_to_joy());
        let res = harmonize_score(&src, &HarmonizeOptions { key: Some("C major".into()), ..Default::default() }).unwrap();
        let a = &res.analysis;
        assert_eq!(a.key.root, 0);
        assert_eq!(a.key.source, "specified");
        assert_eq!(a.style, "tonal");
        assert_eq!(a.schedule_source, "melody_onset_windows");
        assert!(!a.segments.is_empty());
        assert!(a.segments.iter().all(|s| s.bass >= 33 && s.bass <= 48));
        assert!(a.segments.iter().all(|s| s.voicing.len() >= 3 && s.voicing.iter().all(|p| *p <= 71)));
        assert!(a.segments.iter().all(|s| s.voicing[0] - s.bass >= 5));
        assert_eq!(res.harmony_track.id, HARMONY_TRACK_ID);
        assert_eq!(res.bass_track.id, BASS_TRACK_ID);
        // 所有伴奏起音都落在旋律起音上
        let onsets: HashSet<u64> = src.tracks[0].events.iter().map(|e| e.start.to_bits()).collect();
        for e in res.harmony_events().chain(res.bass_events()) {
            assert!(onsets.contains(&e.start.to_bits()), "accompaniment must anchor to melody onset");
        }
        assert_eq!(res.score.tracks.len(), 3);
        assert_eq!(res.score.tracks[2].id, BASS_TRACK_ID);
        mc_core::validate::validate_score(&res.score).unwrap();
        // 首窗应为 C 系和弦（主功能）
        assert_eq!(a.segments[0].root, 0);
        assert!(a.warnings[0].contains("多解"));
    }

    impl HarmonizeResult {
        fn harmony_events(&self) -> impl Iterator<Item = &Event> {
            self.harmony_track.events.iter()
        }
        fn bass_events(&self) -> impl Iterator<Item = &Event> {
            self.bass_track.events.iter()
        }
    }

    #[test]
    fn options_validation_and_replace() {
        let src = melody_score(ode_to_joy());
        let err = harmonize_score(&src, &HarmonizeOptions { beats_per_bar: Some(5.0), ..Default::default() }).unwrap_err();
        assert_eq!(err.0, "每小节拍数支持 2、3、4、6（四分音符拍）");
        let err = harmonize_score(&src, &HarmonizeOptions { chord_span_bars: Some(0.3), ..Default::default() }).unwrap_err();
        assert!(err.0.contains("0.5..4"));
        let err = harmonize_score(&src, &HarmonizeOptions { chord_span_bars: Some(1.0), harmony_anchors: Some(vec!["m0".into()]), ..Default::default() }).unwrap_err();
        assert_eq!(err.0, "模型和声锚点计划与固定小节周期必须二选一");
        let err = harmonize_score(&src, &HarmonizeOptions { harmony_anchors: Some(vec!["m1".into()]), ..Default::default() }).unwrap_err();
        assert_eq!(err.0, "和声计划必须包含首个旋律起音作为第一个锚点");
        let err = harmonize_score(&src, &HarmonizeOptions { melody_track_id: Some("nope".into()), ..Default::default() }).unwrap_err();
        assert_eq!(err.0, "指定旋律轨没有音符");

        let once = harmonize_score(&src, &HarmonizeOptions::default()).unwrap().score;
        let err = harmonize_score(&once, &HarmonizeOptions::default()).unwrap_err();
        assert_eq!(err.0, "和声轨已存在；需要明确 replace_harmony=true 才能替换");
        let twice = harmonize_score(&once, &HarmonizeOptions { replace_harmony: true, accompaniment_pattern: Some("pulse".into()), key: Some("G major".into()), ..Default::default() }).unwrap();
        assert_eq!(twice.score.tracks.len(), 3);
        assert_eq!(twice.analysis.style, "tonal");
        assert_eq!(twice.analysis.accompaniment_pattern, "pulse");
        assert!(twice.harmony_track.events.len() > once.tracks[1].events.len(), "pulse re-strikes more than sustain");
        assert!(twice.harmony_track.events.iter().all(|e| e.duration < 2.0));
    }

    #[test]
    fn anchors_span_and_modes() {
        let src = melody_score(ode_to_joy());
        let res = harmonize_score(&src, &HarmonizeOptions { harmony_anchors: Some(vec!["m0".into(), "m4".into(), "m8".into(), "m12".into()]), ..Default::default() }).unwrap();
        assert_eq!(res.analysis.schedule_source, "agent_plan");
        assert_eq!(res.analysis.segments.len(), 4);
        assert_eq!(res.analysis.segments[1].start_beat, 4.0);
        let res = harmonize_score(&src, &HarmonizeOptions { chord_span_bars: Some(2.0), ..Default::default() }).unwrap();
        assert_eq!(res.analysis.schedule_source, "regular_onset_grid");
        assert_eq!(res.analysis.segments.len(), 2);
        let res = harmonize_score(&src, &HarmonizeOptions { harmonic_rhythm: Some("half".into()), ..Default::default() }).unwrap();
        assert!(res.analysis.segments.len() >= 4);
        // dorian
        let dorian = melody_score(vec![(0.0, 2.0, 62), (2.0, 2.0, 65), (4.0, 2.0, 69), (6.0, 2.0, 74), (8.0, 4.0, 62)]);
        let res = harmonize_score(&dorian, &HarmonizeOptions { key: Some("D dorian".into()), ..Default::default() }).unwrap();
        assert_eq!(res.analysis.style, "modal");
        assert_eq!(res.analysis.segments[0].chord, "Dm");
        // upper 缩编
        let dense = melody_score(vec![(0.0, 1.0, 60), (0.0, 1.0, 64), (0.0, 1.0, 67), (1.0, 1.0, 62), (1.0, 1.0, 65)]);
        let res = harmonize_score(&dense, &HarmonizeOptions { melody_mode: Some("upper".into()), melody_min_pitch: Some(62.0), ..Default::default() }).unwrap();
        assert_eq!(res.analysis.melody_notes, 2);
    }

    #[test]
    fn repair_short_high_notes_keeps_onsets() {
        let mut notes = to_mel(&melody_score(vec![(0.0, 0.05, 90), (0.5, 1.0, 60), (2.0, 0.05, 88), (3.0, 1.0, 60)]).tracks[0].events, 1.0);
        let r = repair_short_high_notes(&mut notes, 16.0, false, 120.0);
        assert_eq!(r.len(), 2);
        assert!(notes[0].duration > 0.05 && notes[0].start == 0.0);
        assert_eq!(r[0]["method"], "local_rhythm_bounded_by_next_onset");
    }

    #[test]
    fn scale_mapping() {
        assert_eq!(scale_id_to_mode("harmMinor"), Some("minor"));
        assert_eq!(scale_id_to_mode("chromatic"), None);
    }
}

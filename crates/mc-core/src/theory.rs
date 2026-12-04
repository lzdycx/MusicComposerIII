//! 乐理基础：音名、音阶、和弦、调内和声、鼓组映射、乐器目录。
//!
//! 所有音高都用 MIDI 音号（0..127，60 = C4）。本模块是纯函数表，
//! 不依赖任何 IO，供作曲、和声、校验与转换模块共用。

/// 每个四分音符的 tick 数（与前端 `MC.PPQ` 一致）
pub const PPQ: i64 = 480;

/// MIDI 音高范围
pub const PITCH_MIN: f64 = 0.0;
pub const PITCH_MAX: f64 = 127.0;

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub const FLAT_NAMES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
const BLACK: [bool; 12] = [false, true, false, true, false, false, true, false, true, false, true, false];

#[inline]
pub fn mod12(n: i64) -> i64 {
    ((n % 12) + 12) % 12
}

#[inline]
pub fn pc_of(pitch: f64) -> i64 {
    mod12(pitch.floor() as i64)
}

/// MIDI 音高 → 音名，60 = C4
pub fn note_name(pitch: f64) -> String {
    let p = pitch.floor() as i64;
    let oct = (p as f64 / 12.0).floor() as i64 - 1;
    let frac = pitch - pitch.floor();
    let cents = (frac * 100.0).round() as i64;
    let base = NOTE_NAMES[mod12(p) as usize].to_string() + &oct.to_string();
    if cents == 0 {
        base
    } else {
        format!("{base}({cents:+}c)")
    }
}

pub fn is_black(pitch: f64) -> bool {
    BLACK[pc_of(pitch) as usize]
}

/// MIDI 音高 → 频率（Hz），等律，A4 = 440
pub fn pitch_to_hz(pitch: f64) -> f64 {
    440.0 * 2f64.powf((pitch - 69.0) / 12.0)
}

/// 频率 → MIDI 音高
pub fn hz_to_pitch(hz: f64) -> f64 {
    69.0 + 12.0 * (hz / 440.0).log2()
}

/// 音阶定义。`id` 与前端 `MC.SCALES` 完全一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    /// 相对主音的半音级
    pub steps: &'static [i64],
}

pub const SCALES: &[Scale] = &[
    Scale { id: "major", name: "自然大调", short: "大调", steps: &[0, 2, 4, 5, 7, 9, 11] },
    Scale { id: "minor", name: "自然小调", short: "小调", steps: &[0, 2, 3, 5, 7, 8, 10] },
    Scale { id: "harmMinor", name: "和声小调", short: "和声小调", steps: &[0, 2, 3, 5, 7, 8, 11] },
    Scale { id: "melMinor", name: "旋律小调", short: "旋律小调", steps: &[0, 2, 3, 5, 7, 9, 11] },
    Scale { id: "pentaMajor", name: "大调五声（宫调式）", short: "五声大调", steps: &[0, 2, 4, 7, 9] },
    Scale { id: "pentaMinor", name: "小调五声（羽调式）", short: "五声小调", steps: &[0, 3, 5, 7, 10] },
    Scale { id: "blues", name: "布鲁斯", short: "布鲁斯", steps: &[0, 3, 5, 6, 7, 10] },
    Scale { id: "dorian", name: "多利亚", short: "多利亚", steps: &[0, 2, 3, 5, 7, 9, 10] },
    Scale { id: "phrygian", name: "弗里几亚", short: "弗里几亚", steps: &[0, 1, 3, 5, 7, 8, 10] },
    Scale { id: "lydian", name: "利底亚", short: "利底亚", steps: &[0, 2, 4, 6, 7, 9, 11] },
    Scale { id: "mixolydian", name: "混合利底亚", short: "混合利底亚", steps: &[0, 2, 4, 5, 7, 9, 10] },
    Scale { id: "chromatic", name: "半音阶（全部音）", short: "半音阶", steps: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] },
];

pub fn scale_by_id(id: &str) -> &'static Scale {
    SCALES.iter().find(|s| s.id == id).unwrap_or(&SCALES[0])
}

/// 12 个音级中哪些属于该调式
pub fn scale_mask(key: i64, scale_id: &str) -> [bool; 12] {
    let mut m = [false; 12];
    for &s in scale_by_id(scale_id).steps {
        m[mod12(key + s) as usize] = true;
    }
    m
}

/// 把音高吸附到最近的调内音（距离相同时取较低者）
pub fn snap_to_scale(pitch: i64, key: i64, scale_id: &str) -> i64 {
    let m = scale_mask(key, scale_id);
    for d in 0..7 {
        if pitch - d >= 0 && m[mod12(pitch - d) as usize] {
            return pitch - d;
        }
        if pitch + d <= 127 && m[mod12(pitch + d) as usize] {
            return pitch + d;
        }
    }
    pitch
}

/// 是否为小调色彩（第三级为小三度）
pub fn is_minorish(scale_id: &str) -> bool {
    let s = scale_by_id(scale_id);
    s.steps.contains(&3) && !s.steps.contains(&4)
}

/// 用于配和弦的七声音阶：非七声音阶退回到同主音的大调 / 小调
pub fn harmony_scale_id(scale_id: &str) -> &'static str {
    if scale_by_id(scale_id).steps.len() == 7 {
        scale_by_id(scale_id).id
    } else if is_minorish(scale_id) {
        "minor"
    } else {
        "major"
    }
}

/// 该调是否习惯用降号记谱
pub fn use_flats(key: i64, scale_id: &str) -> bool {
    let rel = if is_minorish(scale_id) { mod12(key + 3) } else { mod12(key) };
    [5, 10, 3, 8, 1].contains(&rel)
}

pub fn pc_name(pc: i64, flats: bool) -> &'static str {
    let names = if flats { FLAT_NAMES } else { NOTE_NAMES };
    names[mod12(pc) as usize]
}

pub fn key_label(key: i64, scale_id: &str) -> String {
    format!("{} {}", pc_name(key, use_flats(key, scale_id)), scale_by_id(scale_id).short)
}

/// 和弦性质：相对根音的音程（半音）与符号
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChordKind {
    pub id: &'static str,
    pub name: &'static str,
    pub intervals: &'static [i64],
    /// 符号后缀，例如 "m7"
    pub suffix: &'static str,
    /// 基础三和弦的性质：大 / 小 / 减 / 增 / 挂
    pub triad: Triad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Triad {
    Major,
    Minor,
    Diminished,
    Augmented,
    Sus,
    None,
}

macro_rules! kind {
    ($id:expr, $name:expr, [$($i:expr),*], $suffix:expr, $triad:expr) => {
        ChordKind { id: $id, name: $name, intervals: &[$($i),*], suffix: $suffix, triad: $triad }
    };
}

pub const CHORD_KINDS: &[ChordKind] = &[
    kind!("none", "单音", [0], "", Triad::None),
    kind!("maj", "大三和弦", [0, 4, 7], "", Triad::Major),
    kind!("min", "小三和弦", [0, 3, 7], "m", Triad::Minor),
    kind!("dim", "减三和弦", [0, 3, 6], "dim", Triad::Diminished),
    kind!("aug", "增三和弦", [0, 4, 8], "aug", Triad::Augmented),
    kind!("sus2", "挂二和弦", [0, 2, 7], "sus2", Triad::Sus),
    kind!("sus4", "挂四和弦", [0, 5, 7], "sus4", Triad::Sus),
    kind!("maj7", "大七和弦", [0, 4, 7, 11], "maj7", Triad::Major),
    kind!("min7", "小七和弦", [0, 3, 7, 10], "m7", Triad::Minor),
    kind!("dom7", "属七和弦", [0, 4, 7, 10], "7", Triad::Major),
    kind!("add9", "加九和弦", [0, 4, 7, 14], "add9", Triad::Major),
    kind!("madd9", "小加九和弦", [0, 3, 7, 14], "madd9", Triad::Minor),
    kind!("power", "强力和弦", [0, 7, 12], "5", Triad::None),
    kind!("oct", "八度叠加", [0, 12], "8", Triad::None),
    kind!("min6", "小六和弦", [0, 3, 7, 9], "m6", Triad::Minor),
    kind!("six", "大六和弦", [0, 4, 7, 9], "6", Triad::Major),
    kind!("minmaj7", "小大七和弦", [0, 3, 7, 11], "m(maj7)", Triad::Minor),
    kind!("m7b5", "半减七和弦", [0, 3, 6, 10], "m7b5", Triad::Diminished),
    kind!("dim7", "减七和弦", [0, 3, 6, 9], "dim7", Triad::Diminished),
    kind!("aug7", "增七和弦", [0, 4, 8, 10], "7#5", Triad::Augmented),
    kind!("nine", "九和弦", [0, 4, 7, 10, 14], "9", Triad::Major),
    kind!("maj9", "大九和弦", [0, 4, 7, 11, 14], "maj9", Triad::Major),
    kind!("min9", "小九和弦", [0, 3, 7, 10, 14], "m9", Triad::Minor),
    kind!("seven sus4", "属七挂四", [0, 5, 7, 10], "7sus4", Triad::Sus),
    kind!("thirteen", "十三和弦", [0, 4, 7, 10, 14, 21], "13", Triad::Major),
    kind!("seven b9", "七降九", [0, 4, 7, 10, 13], "7b9", Triad::Major),
    kind!("seven sharp9", "升九属七", [0, 4, 7, 10, 15], "7#9", Triad::Major),
];

pub fn chord_kind(id: &str) -> Option<&'static ChordKind> {
    CHORD_KINDS.iter().find(|k| k.id == id)
}

/// 和弦：根音音级（0..11）+ 性质
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub root: i64,
    pub kind: &'static ChordKind,
}

impl Chord {
    pub fn new(root: i64, kind: &'static ChordKind) -> Self {
        Chord { root: mod12(root), kind }
    }

    /// 和弦全部成员的音级集合（0..11）
    pub fn pitch_classes(&self) -> Vec<i64> {
        self.kind.intervals.iter().map(|&i| mod12(self.root + i)).collect()
    }

    /// 和弦符号，例如 Cmaj7、Am、F#7
    pub fn symbol(&self, flats: bool) -> String {
        format!("{}{}", pc_name(self.root, flats), self.kind.suffix)
    }

    /// 某音级是否为和弦成员
    pub fn contains_pc(&self, pc: i64) -> bool {
        self.pitch_classes().contains(&mod12(pc))
    }

    /// 和弦根音在指定八度内的 MIDI 音高
    pub fn root_pitch(&self, octave: i64) -> i64 {
        octave * 12 + 12 + self.root
    }
}

/// 调内音级上的三和弦 / 七和弦（只对七声音阶有意义）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DegreeChord {
    /// 0 基音级（0 = 主音）
    pub degree: usize,
    pub triad: &'static ChordKind,
    pub seventh: &'static ChordKind,
}

/// 根据音阶步进推导每个音级上的调内三和弦与七和弦
pub fn diatonic_degrees(key: i64, scale_id: &str) -> Vec<DegreeChord> {
    let hs = scale_by_id(harmony_scale_id(scale_id));
    let n = hs.steps.len();
    let mut out = Vec::with_capacity(n);
    for d in 0..n {
        let root = hs.steps[d];
        let third = hs.steps[(d + 2) % n];
        let fifth = hs.steps[(d + 4) % n];
        let sev_pc = hs.steps[(d + 6) % n];
        let iv = |x: i64, r: i64| mod12(x - r + 12) % 12;
        let t3 = iv(third, root);
        let t5 = iv(fifth, root);
        let t7 = iv(sev_pc, root);
        let triad = match (t3, t5) {
            (4, 7) => chord_kind("maj").unwrap(),
            (3, 7) => chord_kind("min").unwrap(),
            (3, 6) => chord_kind("dim").unwrap(),
            (4, 8) => chord_kind("aug").unwrap(),
            _ => chord_kind("min").unwrap(),
        };
        let sev = match (t3, t5, t7) {
            (4, 7, 11) => chord_kind("maj7").unwrap(),
            (3, 7, 10) => chord_kind("min7").unwrap(),
            (4, 7, 10) => chord_kind("dom7").unwrap(),
            (3, 6, 10) => chord_kind("m7b5").unwrap(),
            (3, 6, 9) => chord_kind("dim7").unwrap(),
            (4, 8, 10) => chord_kind("aug7").unwrap(),
            (3, 7, 11) => chord_kind("minmaj7").unwrap(),
            _ => triad,
        };
        out.push(DegreeChord { degree: d, triad, seventh: sev });
    }
    let _ = key;
    out
}

/// 罗马数字（0 基音级）
pub fn roman(degree: usize, minor: bool) -> String {
    const MAJ: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];
    const MIN: [&str; 7] = ["i", "ii", "iii", "iv", "v", "vi", "vii"];
    let d = degree % 7;
    if minor {
        MIN[d].to_string()
    } else {
        MAJ[d].to_string()
    }
}

/// 用根音音级 + 三和弦性质在调内寻找最匹配的音级（找不到返回 None）
pub fn degree_of_chord(key: i64, scale_id: &str, chord: &Chord) -> Option<usize> {
    let degs = diatonic_degrees(key, scale_id);
    let hs = scale_by_id(harmony_scale_id(scale_id));
    let rel = mod12(chord.root - key);
    degs.iter()
        .find(|d| hs.steps[d.degree % hs.steps.len()] == rel && d.triad.id == chord.kind.id)
        .map(|d| d.degree)
        .or_else(|| degs.iter().position(|d| hs.steps[d.degree % hs.steps.len()] == rel))
}

/// 鼓类别（v3 乐谱 `drum` 字段）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DrumClass {
    Kick,
    Snare,
    Hat,
    Tom,
    Cymbal,
    UnknownPercussion,
}

impl DrumClass {
    pub const ALL: &'static [DrumClass] = &[
        DrumClass::Kick,
        DrumClass::Snare,
        DrumClass::Hat,
        DrumClass::Tom,
        DrumClass::Cymbal,
        DrumClass::UnknownPercussion,
    ];
    pub fn id(&self) -> &'static str {
        match self {
            DrumClass::Kick => "kick",
            DrumClass::Snare => "snare",
            DrumClass::Hat => "hat",
            DrumClass::Tom => "tom",
            DrumClass::Cymbal => "cymbal",
            DrumClass::UnknownPercussion => "unknown_percussion",
        }
    }
    pub fn from_id(s: &str) -> Option<DrumClass> {
        DrumClass::ALL.iter().copied().find(|d| d.id() == s)
    }
    /// 该类别的默认 GM 打击乐键位
    pub fn default_key(&self) -> i64 {
        match self {
            DrumClass::Kick => 36,
            DrumClass::Snare => 38,
            DrumClass::Hat => 42,
            DrumClass::Tom => 45,
            DrumClass::Cymbal => 49,
            DrumClass::UnknownPercussion => 39,
        }
    }
}

/// GM 打击乐键位 → 中文名（与前端 `MC.DRUMS` 一致）
pub const DRUM_KEYS: &[(i64, &str)] = &[
    (36, "底鼓"), (37, "鼓边"), (38, "军鼓"), (39, "拍手"), (40, "电军鼓"),
    (41, "落地嗵鼓"), (42, "闭镲"), (43, "低音嗵鼓"), (44, "踩镲"), (45, "中音嗵鼓"),
    (46, "开镲"), (47, "中高嗵鼓"), (48, "高音嗵鼓"), (49, "吊镲"), (50, "最高嗵鼓"),
    (51, "叮叮镲"), (54, "铃鼓"), (56, "牛铃"), (70, "沙锤"),
];

pub fn drum_name(key: i64) -> Option<&'static str> {
    DRUM_KEYS.iter().find(|(k, _)| *k == key).map(|(_, n)| *n)
}

/// GM 键位所属的鼓类别
pub fn drum_class_of(key: i64) -> DrumClass {
    match key {
        35 | 36 => DrumClass::Kick,
        37 | 38 | 39 | 40 => DrumClass::Snare,
        42 | 44 | 46 => DrumClass::Hat,
        41 | 43 | 45 | 47 | 48 | 50 => DrumClass::Tom,
        49 | 51 | 52 | 55 | 57 | 59 => DrumClass::Cymbal,
        _ => DrumClass::UnknownPercussion,
    }
}

/// 内置乐器（与前端 `MC.INSTRUMENTS` 一致，共 13 种合成音色 + 2 套鼓组 = 15）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instrument {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    /// General MIDI 程序号（鼓组为 0 / 25 标记）
    pub gm: u8,
    pub drums: bool,
    /// 前端默认混响量
    pub reverb: f64,
    /// 作曲时的建议音域（低, 高）
    pub range: (i64, i64),
    /// 离线渲染使用的粗略振荡器类型
    pub synth: &'static str,
}

pub const INSTRUMENTS: &[Instrument] = &[
    Instrument { id: "piano", name: "大钢琴", category: "keys", gm: 0, drums: false, reverb: 0.18, range: (40, 96), synth: "tri" },
    Instrument { id: "epiano", name: "电钢琴", category: "keys", gm: 4, drums: false, reverb: 0.22, range: (40, 96), synth: "fm" },
    Instrument { id: "organ", name: "电风琴", category: "keys", gm: 16, drums: false, reverb: 0.16, range: (36, 96), synth: "sine" },
    Instrument { id: "musicbox", name: "音乐盒", category: "keys", gm: 10, drums: false, reverb: 0.32, range: (60, 103), synth: "pretty_bell" },
    Instrument { id: "strings", name: "弦乐合奏", category: "strings", gm: 48, drums: false, reverb: 0.36, range: (40, 96), synth: "saw" },
    Instrument { id: "pad", name: "暖色铺底", category: "strings", gm: 89, drums: false, reverb: 0.42, range: (36, 84), synth: "saw" },
    Instrument { id: "bass", name: "指弹贝斯", category: "bass", gm: 33, drums: false, reverb: 0.02, range: (24, 60), synth: "tri" },
    Instrument { id: "synthbass", name: "合成贝斯", category: "bass", gm: 38, drums: false, reverb: 0.02, range: (24, 60), synth: "saw" },
    Instrument { id: "lead", name: "锯齿主音", category: "lead", gm: 81, drums: false, reverb: 0.22, range: (48, 96), synth: "saw" },
    Instrument { id: "square", name: "方波 8-bit", category: "lead", gm: 80, drums: false, reverb: 0.1, range: (48, 96), synth: "pulse" },
    Instrument { id: "flute", name: "长笛", category: "lead", gm: 73, drums: false, reverb: 0.3, range: (60, 96), synth: "sine" },
    Instrument { id: "guitar", name: "尼龙吉他", category: "pluck", gm: 24, drums: false, reverb: 0.2, range: (40, 88), synth: "tri" },
    Instrument { id: "pluck", name: "合成拨弦", category: "pluck", gm: 45, drums: false, reverb: 0.26, range: (48, 96), synth: "pulse" },
    Instrument { id: "drums", name: "标准鼓组", category: "drums", gm: 0, drums: true, reverb: 0.08, range: (35, 70), synth: "noise" },
    Instrument { id: "drums808", name: "电子鼓 808", category: "drums", gm: 25, drums: true, reverb: 0.05, range: (35, 70), synth: "noise" },
];

pub const INSTRUMENT_CATS: &[(&str, &str)] = &[
    ("keys", "键盘"), ("strings", "弦乐 / 铺底"), ("bass", "贝斯"), ("lead", "主音 / 管乐"), ("pluck", "拨弦"), ("drums", "打击乐"),
];

pub fn instrument(id: &str) -> Option<&'static Instrument> {
    INSTRUMENTS.iter().find(|i| i.id == id)
}

/// 前端轨道配色顺序（与 store.js 的 COLOR_ORDER 对应的色值序列）
pub const TRACK_COLORS: [&str; 12] = [
    "#ff6b6b", "#ff9f43", "#ffd166", "#9be564", "#2ed8a3", "#35d0e6", "#5aa8ff", "#8f8cff", "#c28bff", "#ff8fd0", "#f78c6b", "#a8b5c8",
];
const COLOR_ORDER: [usize; 12] = [6, 2, 4, 9, 0, 8, 5, 1, 3, 7, 10, 11];

/// 为新轨道挑选一个未被占用的颜色
pub fn pick_track_color(used: &[String]) -> &'static str {
    for &i in COLOR_ORDER.iter() {
        if !used.iter().any(|u| u.eq_ignore_ascii_case(TRACK_COLORS[i])) {
            return TRACK_COLORS[i];
        }
    }
    TRACK_COLORS[COLOR_ORDER[used.len() % 12]]
}

/// 时间：BPM 与拍 → 秒
pub fn beats_to_seconds(beats: f64, bpm: f64) -> f64 {
    beats * 60.0 / bpm
}

pub fn seconds_to_beats(seconds: f64, bpm: f64) -> f64 {
    seconds * bpm / 60.0
}

/// tick → 拍
pub fn ticks_to_beats(ticks: i64) -> f64 {
    ticks as f64 / PPQ as f64
}

/// 拍 → tick（四舍五入到整数 tick）
pub fn beats_to_ticks(beats: f64) -> i64 {
    (beats * PPQ as f64).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_match_frontend_ids() {
        assert_eq!(scale_by_id("major").steps, &[0, 2, 4, 5, 7, 9, 11]);
        assert_eq!(scale_by_id("harmMinor").steps.len(), 7);
        assert_eq!(scale_by_id("nope").id, "major");
        assert!(is_minorish("dorian"));
        assert!(!is_minorish("lydian"));
        assert_eq!(harmony_scale_id("pentaMinor"), "minor");
        assert_eq!(harmony_scale_id("blues"), "minor");
        assert_eq!(harmony_scale_id("pentaMajor"), "major");
    }

    #[test]
    fn snap_and_names() {
        assert_eq!(snap_to_scale(61, 0, "major"), 60);
        assert_eq!(snap_to_scale(61, 0, "minor"), 60, "equidistant picks the lower note");
        assert_eq!(snap_to_scale(61, 2, "major"), 61);
        assert_eq!(note_name(60.0), "C4");
        assert_eq!(note_name(61.5), "C#4(+50c)");
        assert_eq!(note_name(127.0), "G9");
        assert!(is_black(61.0));
    }

    #[test]
    fn diatonic_covers_all_seven_modes() {
        let cmaj = diatonic_degrees(0, "major");
        let ids: Vec<&str> = cmaj.iter().map(|d| d.triad.id).collect();
        assert_eq!(ids, ["maj", "min", "min", "maj", "maj", "min", "dim"]);
        let amin = diatonic_degrees(9, "minor");
        assert_eq!(amin[0].triad.id, "min");
        assert_eq!(amin[6].triad.id, "maj");
        let dorian = diatonic_degrees(2, "dorian");
        assert_eq!(dorian[0].triad.id, "min");
        assert_eq!(dorian[3].triad.id, "maj");
        assert_eq!(roman(0, false), "I");
        assert_eq!(roman(6, true), "vii");
    }

    #[test]
    fn chord_symbols_and_degrees() {
        let c = Chord::new(0, chord_kind("maj7").unwrap());
        assert_eq!(c.symbol(false), "Cmaj7");
        assert!(c.contains_pc(11));
        let amin = Chord::new(9, chord_kind("min").unwrap());
        assert_eq!(amin.symbol(true), "Am");
        assert_eq!(degree_of_chord(0, "major", &amin), Some(5));
        let fs7 = Chord::new(6, chord_kind("dom7").unwrap());
        assert_eq!(fs7.symbol(false), "F#7");
        assert_eq!(degree_of_chord(0, "major", &fs7), None);
    }

    #[test]
    fn drums_map() {
        assert_eq!(drum_class_of(36), DrumClass::Kick);
        assert_eq!(drum_class_of(46), DrumClass::Hat);
        assert_eq!(drum_class_of(49), DrumClass::Cymbal);
        assert_eq!(DrumClass::Tom.default_key(), 45);
        assert_eq!(DrumClass::from_id("cymbal"), Some(DrumClass::Cymbal));
        assert_eq!(drum_name(38), Some("军鼓"));
    }

    #[test]
    fn instruments_and_colors() {
        assert_eq!(INSTRUMENTS.len(), 15);
        assert!(instrument("piano").unwrap().gm == 0);
        assert!(instrument("drums808").unwrap().drums);
        assert_eq!(pick_track_color(&[]), "#5aa8ff");
        let used: Vec<String> = TRACK_COLORS.iter().map(|s| s.to_string()).collect();
        assert!(pick_track_color(&used).starts_with('#'));
    }

    #[test]
    fn time_conversions() {
        assert_eq!(beats_to_ticks(1.0), 480);
        assert_eq!(ticks_to_beats(960), 2.0);
        assert!((beats_to_seconds(4.0, 120.0) - 2.0).abs() < 1e-9);
        assert!((pitch_to_hz(69.0) - 440.0).abs() < 1e-9);
        assert!((hz_to_pitch(440.0) - 69.0).abs() < 1e-9);
    }
}

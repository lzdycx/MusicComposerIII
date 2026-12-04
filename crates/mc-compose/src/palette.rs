//! 风格调色板：罗马数字和弦进行、段落结构模板、编制与速度。
//!
//! 这些表是 Ⅲ 作曲引擎自己的材料（Ⅱ 的主机不做算法作曲，由 Agent 写谱）；
//! 风格 id 与 `resources/composition/styles.json` 的 10 个 genre 一致，便于 `music_guide` 与引擎共用词表。

use mc_core::theory::{self, Chord, ChordKind};


/// 和弦进行中的一步：罗马数字 + 性质（`parse_roman` 解析）
#[derive(Debug, Clone, PartialEq)]
pub struct DegreeChordSpec {
    pub degree: usize,
    pub kind: &'static ChordKind,
    /// 相对大调音级的升降（-1 = bVII）
    pub accidental: i64,
}

/// 解析罗马数字：`I` `vi` `bVII` `V7` `ii` `vii°` `iii` `IV` `ii7` `vii°7`
pub fn parse_roman(s: &str) -> DegreeChordSpec {
    let t = s.trim();
    let mut accidental = 0i64;
    let mut rest = t;
    while let Some(c) = rest.chars().next() {
        if c == 'b' {
            accidental -= 1;
            rest = &rest[1..];
        } else if c == '#' {
            accidental += 1;
            rest = &rest[1..];
        } else {
            break;
        }
    }
    // 找到罗马数字主体
    let mut body = String::new();
    let mut suffix = String::new();
    let mut upper = 0;
    let mut lower = 0;
    for c in rest.chars() {
        if "IViv".contains(c) {
            body.push(c);
            if c.is_uppercase() {
                upper += 1;
            } else {
                lower += 1;
            }
        } else {
            suffix.push(c);
        }
    }
    let degree = match body.to_lowercase().as_str() {
        "i" => 0,
        "ii" => 1,
        "iii" => 2,
        "iv" => 3,
        "v" => 4,
        "vi" => 5,
        "vii" => 6,
        _ => 0,
    };
    let is_major = upper >= lower && lower == 0;
    let dim = suffix.contains('°') || suffix.contains("dim") || suffix.contains('ø');
    let kind_id = match suffix.trim() {
        "ø7" | "ø" => "m7b5",
        "°7" | "°" if suffix.contains('7') => "dim7",
        "°" => "dim",
        s if s.starts_with("7") && dim => "m7b5",
        "7" | "7(b9)" | "7b9" | "9" | "13" if is_major => "dom7",
        "7" | "9" | "11" if !is_major => "min7",
        "maj7" | "Δ" | "Δ7" => "maj7",
        "m7" => "min7",
        "sus2" => "sus2",
        "sus4" => "sus4",
        "6" if is_major => "six",
        "m6" => "min6",
        "dim7" => "dim7",
        "aug" => "aug",
        "5" => "power",
        _ => {
            if dim {
                "dim"
            } else if is_major {
                "maj"
            } else {
                "min"
            }
        }
    };
    DegreeChordSpec { degree, kind: theory::chord_kind(kind_id).unwrap_or(theory::chord_kind("maj").unwrap()), accidental }
}

const MAJOR_STEPS: [i64; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR_STEPS: [i64; 7] = [0, 2, 3, 5, 7, 8, 10];

impl DegreeChordSpec {
    /// 按主音解析为实际和弦（大调音级）
    pub fn resolve(&self, tonic: i64) -> Chord {
        self.resolve_in(tonic, false)
    }

    /// 小调时音级按自然小调音阶取根音（VI = f、VII = g、V = 升高半音的属音）
    pub fn resolve_in(&self, tonic: i64, minor: bool) -> Chord {
        let steps = if minor { MINOR_STEPS } else { MAJOR_STEPS };
        Chord::new(tonic + steps[self.degree % 7] + self.accidental, self.kind)
    }
}

/// 解析 "I V vi IV" 形式的进行
pub fn parse_progression(s: &str) -> Vec<DegreeChordSpec> {
    s.split_whitespace().filter(|t| !t.is_empty()).map(parse_roman).collect()
}

/// 风格档案
#[derive(Debug, Clone, PartialEq)]
pub struct StyleProfile {
    pub id: &'static str,
    pub title: &'static str,
    pub bpm: (f64, f64),
    pub default_bpm: f64,
    /// 可选和弦进行（罗马数字，相对大调音级；小调时用 i / VI / VII 等）
    pub progressions: &'static [&'static str],
    pub drums: &'static str,
    pub comping: &'static str,
    pub bass: &'static str,
    pub melody_inst: &'static str,
    pub chord_inst: &'static str,
    pub bass_inst: &'static str,
    pub pad_inst: Option<&'static str>,
    pub arp_inst: Option<&'static str>,
    /// 默认编制包含的层
    pub layers: &'static [&'static str],
    /// 摇摆比例 0..0.33（0 = 直拍）
    pub swing: f64,
    /// 每个和弦持续拍数
    pub chord_beats: f64,
    /// 默认结构
    pub structure: &'static str,
    /// 小调偏好
    pub minor: bool,
    /// 能量：0.4 温和 .. 1.0 强烈
    pub energy: f64,
    pub drum_kit: &'static str,
    /// 是否用七和弦
    pub sevenths: bool,
}

pub const STYLES: &[StyleProfile] = &[
    StyleProfile {
        id: "pop", title: "流行", bpm: (88.0, 128.0), default_bpm: 112.0,
        progressions: &["I V vi IV", "vi IV I V", "I vi IV V", "IV I V vi", "I V vi iii IV I IV V", "I iii IV I"],
        drums: "pop_beat", comping: "eighths", bass: "pop_root", melody_inst: "piano", chord_inst: "piano", bass_inst: "bass",
        pad_inst: Some("pad"), arp_inst: None, layers: &["melody", "chords", "bass", "drums", "pad"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-outro", minor: false, energy: 0.6, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "ballad", title: "抒情叙事曲", bpm: (66.0, 92.0), default_bpm: 76.0,
        progressions: &["I V vi IV", "I iii IV I", "I ii V I", "vi IV I V", "I IV V I"],
        drums: "ballad", comping: "broken", bass: "pop_root", melody_inst: "piano", chord_inst: "piano", bass_inst: "bass",
        pad_inst: Some("strings"), arp_inst: None, layers: &["melody", "chords", "bass", "pad", "drums"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-outro", minor: false, energy: 0.4, drum_kit: "drums", sevenths: true,
    },
    StyleProfile {
        id: "rock", title: "摇滚", bpm: (100.0, 160.0), default_bpm: 128.0,
        progressions: &["I IV V IV", "I V IV", "i VI III VII", "I bVII IV I", "i VII VI VII", "IV I V I"],
        drums: "rock_beat", comping: "riff", bass: "rock_eighths", melody_inst: "lead", chord_inst: "guitar", bass_inst: "bass",
        pad_inst: None, arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-C-B-outro", minor: false, energy: 0.85, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "metal", title: "金属 / 重型", bpm: (120.0, 200.0), default_bpm: 150.0,
        progressions: &["i VI i VII", "i bII i VII", "i iv VI V", "i i bVI bVII"],
        drums: "double_kick", comping: "riff", bass: "rock_eighths", melody_inst: "lead", chord_inst: "square", bass_inst: "synthbass",
        pad_inst: None, arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.0, chord_beats: 2.0,
        structure: "intro-A-A-B-A-B-C-B-B-outro", minor: true, energy: 1.0, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "jazz", title: "爵士", bpm: (80.0, 180.0), default_bpm: 120.0,
        progressions: &["ii V I vi ii V I I", "I vi ii V", "iii vi ii V I", "ii V I I", "I VI ii V", "I vi ii V iii vi ii V"],
        drums: "jazz_ride", comping: "comp_sync", bass: "walking", melody_inst: "piano", chord_inst: "epiano", bass_inst: "bass",
        pad_inst: None, arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.22, chord_beats: 2.0,
        structure: "A-A-B-A", minor: false, energy: 0.6, drum_kit: "drums", sevenths: true,
    },
    StyleProfile {
        id: "rnb", title: "R&B / 灵魂", bpm: (70.0, 110.0), default_bpm: 88.0,
        progressions: &["ii V I vi", "i iv V i", "I iii IV vi", "vi ii V I", "I vi ii V"],
        drums: "hiphop_boombap", comping: "comp_sync", bass: "funk_syncopated", melody_inst: "epiano", chord_inst: "epiano", bass_inst: "bass",
        pad_inst: Some("pad"), arp_inst: None, layers: &["melody", "chords", "bass", "drums", "pad"], swing: 0.12, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-outro", minor: false, energy: 0.5, drum_kit: "drums", sevenths: true,
    },
    StyleProfile {
        id: "hiphop", title: "Hip-Hop / 节拍", bpm: (70.0, 110.0), default_bpm: 90.0,
        progressions: &["i VI iv v", "i iv VI V", "i VII VI VII", "i i iv v", "i bVII i iv", "i v VI VII"],
        drums: "hiphop_boombap", comping: "sparse_hits", bass: "eight_oh_eight", melody_inst: "epiano", chord_inst: "musicbox", bass_inst: "synthbass",
        pad_inst: Some("pad"), arp_inst: Some("pluck"), layers: &["melody", "chords", "bass", "drums", "pad"], swing: 0.1, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-A", minor: true, energy: 0.5, drum_kit: "drums808", sevenths: true,
    },
    StyleProfile {
        id: "trap", title: "Trap", bpm: (130.0, 170.0), default_bpm: 145.0,
        progressions: &["i VI i VII", "i i VI VII", "i VII VI V", "i v VI VII"],
        drums: "trap", comping: "sparse_hits", bass: "eight_oh_eight", melody_inst: "musicbox", chord_inst: "pluck", bass_inst: "synthbass",
        pad_inst: Some("pad"), arp_inst: Some("pluck"), layers: &["melody", "arp", "bass", "drums", "pad"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-B", minor: true, energy: 0.7, drum_kit: "drums808", sevenths: true,
    },
    StyleProfile {
        id: "edm", title: "电子舞曲", bpm: (118.0, 132.0), default_bpm: 126.0,
        progressions: &["vi IV I V", "I V vi IV", "i VI III VII", "i i VI VII", "vi IV I V"],
        drums: "four_on_floor", comping: "offbeat_pluck", bass: "edm_offbeat", melody_inst: "lead", chord_inst: "pluck", bass_inst: "synthbass",
        pad_inst: Some("pad"), arp_inst: Some("pluck"), layers: &["melody", "arp", "chords", "bass", "drums", "pad"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-build-drop-break-build-drop-outro", minor: true, energy: 0.9, drum_kit: "drums808", sevenths: false,
    },
    StyleProfile {
        id: "house", title: "House / 浩室", bpm: (120.0, 128.0), default_bpm: 124.0,
        progressions: &["i VII III VII", "vi IV I V", "i iv VII VII", "ii V I I"],
        drums: "four_on_floor", comping: "offbeat_pluck", bass: "funk_syncopated", melody_inst: "epiano", chord_inst: "epiano", bass_inst: "synthbass",
        pad_inst: Some("pad"), arp_inst: None, layers: &["melody", "chords", "bass", "drums", "pad"], swing: 0.08, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-outro", minor: true, energy: 0.8, drum_kit: "drums808", sevenths: true,
    },
    StyleProfile {
        id: "dnb", title: "Drum & Bass", bpm: (160.0, 178.0), default_bpm: 172.0,
        progressions: &["i VI II VII", "i VII VI V", "i i VII VI"],
        drums: "dnb", comping: "sustain_pad", bass: "edm_offbeat", melody_inst: "pad", chord_inst: "pad", bass_inst: "synthbass",
        pad_inst: Some("pad"), arp_inst: Some("pluck"), layers: &["melody", "pad", "arp", "bass", "drums"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-outro", minor: true, energy: 0.9, drum_kit: "drums808", sevenths: true,
    },
    StyleProfile {
        id: "ambient", title: "氛围", bpm: (50.0, 90.0), default_bpm: 66.0,
        progressions: &["I IV", "i VII", "I ii", "i III VI VII", "I vi", "IV I"],
        drums: "none", comping: "sustain_pad", bass: "pad_drone", melody_inst: "musicbox", chord_inst: "pad", bass_inst: "bass",
        pad_inst: Some("strings"), arp_inst: Some("pluck"), layers: &["melody", "chords", "pad", "arp"], swing: 0.0, chord_beats: 8.0,
        structure: "A-A-B-A", minor: false, energy: 0.3, drum_kit: "drums", sevenths: true,
    },
    StyleProfile {
        id: "folk", title: "民谣", bpm: (76.0, 120.0), default_bpm: 96.0,
        progressions: &["I IV I V", "I V I IV", "i VII VI VII", "I iii IV I", "I IV vi V", "i v VI VII"],
        drums: "folk", comping: "fingerpick", bass: "pop_root", melody_inst: "guitar", chord_inst: "guitar", bass_inst: "bass",
        pad_inst: Some("strings"), arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-A-outro", minor: false, energy: 0.45, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "country", title: "乡村", bpm: (90.0, 140.0), default_bpm: 112.0,
        progressions: &["I IV I V", "I II IV I", "I V I IV", "vi IV I V"],
        drums: "folk", comping: "om_pah", bass: "pop_root", melody_inst: "guitar", chord_inst: "guitar", bass_inst: "bass",
        pad_inst: None, arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-outro", minor: false, energy: 0.55, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "latin", title: "拉丁", bpm: (90.0, 140.0), default_bpm: 108.0,
        progressions: &["ii V I I", "I IV V I", "i iv V i", "I vi ii V", "i VI ii V", "I I vi ii V I"],
        drums: "bossa", comping: "montuno", bass: "tumbao", melody_inst: "flute", chord_inst: "piano", bass_inst: "bass",
        pad_inst: None, arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-A", minor: false, energy: 0.7, drum_kit: "drums", sevenths: true,
    },
    StyleProfile {
        id: "salsa", title: "萨尔萨", bpm: (160.0, 220.0), default_bpm: 190.0,
        progressions: &["I IV V I", "ii V I I", "i iv V i", "I vi ii V"],
        drums: "salsa", comping: "montuno", bass: "tumbao", melody_inst: "flute", chord_inst: "piano", bass_inst: "bass",
        pad_inst: None, arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-A", minor: false, energy: 0.9, drum_kit: "drums", sevenths: true,
    },
    StyleProfile {
        id: "blues", title: "蓝调", bpm: (60.0, 140.0), default_bpm: 96.0,
        progressions: &["I7 I7 I7 I7 IV7 IV7 I7 I7 V7 IV7 I7 I7", "I7 IV7 I7 V7", "i7 IV7 i7 i7"],
        drums: "rock_beat", comping: "shuffle", bass: "walking", melody_inst: "piano", chord_inst: "piano", bass_inst: "bass",
        pad_inst: None, arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.2, chord_beats: 4.0,
        structure: "intro-A-A-A-A-outro", minor: false, energy: 0.6, drum_kit: "drums", sevenths: true,
    },
    StyleProfile {
        id: "funk", title: "放克", bpm: (96.0, 120.0), default_bpm: 106.0,
        progressions: &["I IV I V", "i i IV IV", "I VII", "i VII i IV", "I I IV IV"],
        drums: "funk", comping: "sixteenth_stabs", bass: "funk_syncopated", melody_inst: "lead", chord_inst: "guitar", bass_inst: "bass",
        pad_inst: Some("pad"), arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.12, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-A", minor: true, energy: 0.8, drum_kit: "drums", sevenths: true,
    },
    StyleProfile {
        id: "reggae", title: "雷鬼", bpm: (70.0, 100.0), default_bpm: 82.0,
        progressions: &["I IV I V", "i VII i V" , "I V vi IV", "i i V V"],
        drums: "reggae", comping: "offbeat_pluck", bass: "funk_syncopated", melody_inst: "lead", chord_inst: "guitar", bass_inst: "bass",
        pad_inst: Some("organ"), arp_inst: None, layers: &["melody", "chords", "bass", "drums", "pad"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-outro", minor: false, energy: 0.6, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "orchestral", title: "管弦 / 影视", bpm: (56.0, 120.0), default_bpm: 80.0,
        progressions: &["I vi IV V", "i VI III VII", "I IV I V", "IV V I I", "i VI iv V", "I IV V I"],
        drums: "orchestral", comping: "sustain_pad", bass: "pad_drone", melody_inst: "strings", chord_inst: "strings", bass_inst: "bass",
        pad_inst: Some("pad"), arp_inst: None, layers: &["melody", "chords", "pad", "bass"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-C-A-outro", minor: false, energy: 0.6, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "epic", title: "史诗", bpm: (70.0, 110.0), default_bpm: 90.0,
        progressions: &["i VI III VII", "i VI i VII", "i iv VI V", "i i bVI bVII"],
        drums: "epic", comping: "sustain_pad", bass: "pad_drone", melody_inst: "strings", chord_inst: "strings", bass_inst: "bass",
        pad_inst: Some("pad"), arp_inst: None, layers: &["melody", "chords", "pad", "bass", "drums"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-build-A-B-C-B-B-outro", minor: true, energy: 0.95, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "game", title: "游戏 / 芯片", bpm: (100.0, 160.0), default_bpm: 130.0,
        progressions: &["I V vi IV", "i VII VI V", "I IV V I", "i VI III VII", "I vi IV V"],
        drums: "eight_bit", comping: "eighths", bass: "rock_eighths", melody_inst: "square", chord_inst: "square", bass_inst: "synthbass",
        pad_inst: Some("musicbox"), arp_inst: Some("pluck"), layers: &["melody", "chords", "bass", "drums", "arp"], swing: 0.0, chord_beats: 2.0,
        structure: "intro-A-B-A-C-A", minor: false, energy: 0.8, drum_kit: "drums808", sevenths: false,
    },
    StyleProfile {
        id: "chiptune", title: "8-bit", bpm: (120.0, 180.0), default_bpm: 150.0,
        progressions: &["I V vi IV", "i VII VI V", "I IV V I"],
        drums: "eight_bit", comping: "offbeat_pluck", bass: "rock_eighths", melody_inst: "square", chord_inst: "square", bass_inst: "square",
        pad_inst: None, arp_inst: None, layers: &["melody", "chords", "bass", "drums"], swing: 0.0, chord_beats: 2.0,
        structure: "A-A-B-A", minor: false, energy: 0.85, drum_kit: "drums808", sevenths: false,
    },
    StyleProfile {
        id: "classical", title: "古典 / 室内乐", bpm: (60.0, 132.0), default_bpm: 92.0,
        progressions: &["I V vi iii IV I IV V", "I IV V I", "I vi ii V", "I V I vi IV ii V I"],
        drums: "none", comping: "alberti", bass: "walking", melody_inst: "musicbox", chord_inst: "piano", bass_inst: "piano",
        pad_inst: Some("strings"), arp_inst: None, layers: &["melody", "chords", "bass"], swing: 0.0, chord_beats: 2.0,
        structure: "A-A-B-A-C-A", minor: false, energy: 0.5, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "lullaby", title: "摇篮曲 / 音乐盒", bpm: (56.0, 80.0), default_bpm: 66.0,
        progressions: &["I V vi IV", "I IV I V", "I vi IV V"],
        drums: "none", comping: "broken", bass: "pop_root", melody_inst: "musicbox", chord_inst: "musicbox", bass_inst: "bass",
        pad_inst: Some("pad"), arp_inst: None, layers: &["melody", "chords", "pad"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-outro", minor: false, energy: 0.25, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "gufeng", title: "国风", bpm: (60.0, 110.0), default_bpm: 84.0,
        progressions: &["I V vi IV", "vi IV I V", "I iii IV I", "i VI III VII"],
        drums: "folk", comping: "fingerpick", bass: "pop_root", melody_inst: "flute", chord_inst: "pluck", bass_inst: "bass",
        pad_inst: Some("strings"), arp_inst: Some("pluck"), layers: &["melody", "chords", "bass", "pad"], swing: 0.0, chord_beats: 4.0,
        structure: "intro-A-A-B-A-B-outro", minor: false, energy: 0.45, drum_kit: "drums", sevenths: false,
    },
    StyleProfile {
        id: "lofi", title: "Lo-Fi 学习节拍", bpm: (68.0, 92.0), default_bpm: 78.0,
        progressions: &["ii V I vi", "i VI iv v", "I iii IV vi", "vi ii V I"],
        drums: "lofi", comping: "comp_sync", bass: "eight_oh_eight", melody_inst: "epiano", chord_inst: "epiano", bass_inst: "bass",
        pad_inst: Some("pad"), arp_inst: Some("musicbox"), layers: &["melody", "chords", "bass", "drums", "pad"], swing: 0.12, chord_beats: 4.0,
        structure: "intro-A-A-B-A-A", minor: false, energy: 0.35, drum_kit: "drums", sevenths: true,
    },
];

pub fn style_by_id(id: &str) -> Option<&'static StyleProfile> {
    let id = id.trim().to_lowercase();
    STYLES.iter().find(|s| s.id == id).or_else(|| alias_style(&id))
}

/// 常见别名（中英文）
pub fn alias_style(id: &str) -> Option<&'static StyleProfile> {
    let s = match id {
        "r&b" | "soul" | "灵魂" | "节奏布鲁斯" => "rnb",
        "hip-hop" | "hip hop" | "hop" | "说唱" | "嘻哈" | "rap" => "hiphop",
        "dance" | "电子" | "舞曲" | "电子舞曲" | "trance" | "techno" => "edm",
        "浩室" | "浩室舞曲" => "house",
        "drum and bass" | "drum'n'bass" | "鼓打贝斯" => "dnb",
        "氛围" | "环境" | "极简" | "minimal" => "ambient",
        "民谣" | "乡村民谣" | "acoustic" => "folk",
        "乡村" | "country music" => "country",
        "拉丁" | "bossa" | "bossa nova" | "波萨诺瓦" | "桑巴" | "samba" => "latin",
        "萨尔萨" | "salsa" => "salsa",
        "蓝调" | "布鲁斯" | "blues" => "blues",
        "放克" | "funk" => "funk",
        "雷鬼" | "reggae" => "reggae",
        "管弦" | "影视" | "交响" | "orchestral" | "film" | "cinematic" | "电影" => "orchestral",
        "史诗" | "epic" | "预告片" | "trailer" => "epic",
        "游戏" | "芯片" | "game" | "video game" => "game",
        "8bit" | "8-bit" | "8 bit" | "红白机" | "chiptune" => "chiptune",
        "古典" | "室内乐" | "classical" | "巴洛克" | "baroque" => "classical",
        "摇篮曲" | "音乐盒" | "lullaby" | "music box" => "lullaby",
        "国风" | "中国风" | "古风" | "chinese" => "gufeng",
        "lo-fi" | "lofi" | "低保真" | "学习" => "lofi",
        "抒情" | "慢歌" | "叙事" | "ballad" | "情歌" => "ballad",
        "流行" | "pop music" => "pop",
        "摇滚" | "rock music" | "rock" => "rock",
        "金属" | "重型" | "metal" | "heavy" => "metal",
        "爵士" | "jazz" | "swing" | "摇摆" => "jazz",
        _ => return None,
    };
    STYLES.iter().find(|p| p.id == s)
}

/// 段落类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionKind {
    Intro,
    Verse,
    Chorus,
    Bridge,
    Build,
    Drop,
    Break,
    Outro,
    Interlude,
}

impl SectionKind {
    pub fn label(self) -> &'static str {
        match self {
            SectionKind::Intro => "前奏",
            SectionKind::Verse => "主歌",
            SectionKind::Chorus => "副歌",
            SectionKind::Bridge => "桥段",
            SectionKind::Build => "推进",
            SectionKind::Drop => "释放",
            SectionKind::Break => "间奏",
            SectionKind::Outro => "尾声",
            SectionKind::Interlude => "过渡",
        }
    }

    /// 默认能量 0..1
    pub fn energy(self) -> f64 {
        match self {
            SectionKind::Intro => 0.3,
            SectionKind::Verse => 0.55,
            SectionKind::Chorus => 0.9,
            SectionKind::Bridge => 0.6,
            SectionKind::Build => 0.75,
            SectionKind::Drop => 1.0,
            SectionKind::Break => 0.45,
            SectionKind::Outro => 0.4,
            SectionKind::Interlude => 0.5,
        }
    }

    pub fn parse(s: &str) -> Option<SectionKind> {
        Some(match s {
            "intro" => SectionKind::Intro,
            "A" | "verse" | "a" => SectionKind::Verse,
            "B" | "chorus" | "b" => SectionKind::Chorus,
            "C" | "bridge" | "c" => SectionKind::Bridge,
            "build" => SectionKind::Build,
            "drop" => SectionKind::Drop,
            "break" | "interlude" => SectionKind::Break,
            "outro" => SectionKind::Outro,
            _ => return None,
        })
    }
}

/// 一个段落
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub kind: SectionKind,
    pub bars: usize,
    pub energy: f64,
    /// 使用第几条进行
    pub progression: usize,
    /// 同类段落第几次出现（从 0 起）
    pub index: usize,
}

/// 解析结构字符串（如 `intro-A-A-B-A-B-outro`）。小节数按段落类型与风格默认。
pub fn plan_structure(spec: &str, bars_hint: usize, default_bars: usize) -> Vec<Section> {
    let unit = if bars_hint >= 32 { 8 } else if bars_hint >= 16 { 4 } else { default_bars.max(4) };
    let mut out: Vec<Section> = Vec::new();
    let mut verse_n = 0usize;
    let mut chorus_n = 0usize;
    let mut bridge_n = 0usize;
    let mut drop_n = 0usize;
    let mut chorus_prog = 0usize;
    for tok in spec.split('-').map(str::trim).filter(|t| !t.is_empty()) {
        let kind = SectionKind::parse(tok).unwrap_or(SectionKind::Verse);
        let (bars, prog, idx) = match kind {
            SectionKind::Intro => ((unit / 2).max(2), 0usize, 0usize),
            SectionKind::Verse => {
                let i = verse_n;
                verse_n += 1;
                (unit, 0usize, i)
            }
            SectionKind::Chorus => {
                let i = chorus_n;
                chorus_n += 1;
                if chorus_n == 1 {
                    chorus_prog = 1;
                }
                (unit, chorus_prog, i)
            }
            SectionKind::Bridge => {
                let i = bridge_n;
                bridge_n += 1;
                (unit, 2usize.min(1), i)
            }
            SectionKind::Build => (unit / 2, 0, 0),
            SectionKind::Drop => {
                let i = drop_n;
                drop_n += 1;
                (unit, 1, i)
            }
            SectionKind::Break => (unit / 2, 0, 0),
            SectionKind::Outro => ((unit / 2).max(2), 0, 0),
            SectionKind::Interlude => (unit / 2, 0, 0),
        };
        out.push(Section { kind, bars: bars.max(2), energy: kind.energy(), progression: prog.min(2), index: idx });
    }
    if out.is_empty() {
        out.push(Section { kind: SectionKind::Verse, bars: unit, energy: 0.55, progression: 0, index: 0 });
        out.push(Section { kind: SectionKind::Chorus, bars: unit, energy: 0.9, progression: 1, index: 0 });
    }
    // 按总小节数提示缩放，再逐小节微调使总和恰好等于提示值
    let total: usize = out.iter().map(|s| s.bars).sum();
    if bars_hint > 0 && total > 0 && bars_hint != total {
        let main = |s: &Section| matches!(s.kind, SectionKind::Verse | SectionKind::Chorus | SectionKind::Bridge | SectionKind::Drop);
        let count_main = out.iter().filter(|s| main(s)).count().max(1);
        let count_side = out.len() - count_main;
        // 主段 = (提示 - 侧段×2) / 主段数，侧段 = 主段 / 2（至少 2）
        let target_main = ((bars_hint.saturating_sub(count_side * 2)) as f64 / count_main as f64).round() as usize;
        let unit_new = if (target_main as i64 - unit as i64).abs() >= 2 { target_main.max(2) } else { unit };
        for s in out.iter_mut() {
            s.bars = if main(s) { unit_new } else { (unit_new / 2).max(2) };
        }
        // 逐小节微调
        let mut diff = bars_hint as i64 - out.iter().map(|s| s.bars).sum::<usize>() as i64;
        let len = out.len();
        let mut i = 0;
        while diff != 0 {
            let s = &mut out[i % len];
            if diff > 0 {
                s.bars += 1;
                diff -= 1;
            } else if s.bars > 2 {
                s.bars -= 1;
                diff += 1;
            }
            i += 1;
            if i > len * 200 {
                break;
            }
        }
    }
    out
}

/// 和弦时间线：`(起始拍, 持续拍, 和弦, 段落序号)`
#[derive(Debug, Clone, PartialEq)]
pub struct ChordSpan {
    pub start: f64,
    pub beats: f64,
    pub chord: Chord,
    pub section: usize,
}

/// 为各段落铺和弦：进行按小节循环，`chord_beats` 决定每个和弦几拍
pub fn chord_timeline(sections: &[Section], tonic: i64, minor: bool, style: &StyleProfile, beats_per_bar: f64) -> Vec<ChordSpan> {
    let mut out = Vec::new();
    let mut bar0 = 0usize;
    for (si, sec) in sections.iter().enumerate() {
        let prog_id = style.progressions.get(sec.progression).copied().unwrap_or(style.progressions[0]);
        let degrees = parse_progression(prog_id);
        // 每个和弦 chord_beats 拍；最后一个和弦裁到段落末尾，避免越过段落
        let section_beats = sec.bars as f64 * beats_per_bar;
        let total_chords = (section_beats / style.chord_beats).ceil() as usize;
        for k in 0..total_chords {
            let spec = &degrees[k % degrees.len()];
            let mut chord = spec.resolve_in(tonic, minor);
            // 小调风格里进行写的大写 V 是升导音属和弦：七和弦风格升级为 V7
            if style.minor && style.sevenths && spec.degree == 4 && spec.kind.id == "maj" {
                chord = Chord::new(tonic + 7, theory::chord_kind("dom7").unwrap());
            }
            let start = bar0 as f64 * beats_per_bar + k as f64 * style.chord_beats;
            let beats = style.chord_beats.min(section_beats - k as f64 * style.chord_beats);
            out.push(ChordSpan { start, beats, chord, section: si });
        }
        bar0 += sec.bars;
    }
    // 末尾用主和弦收束（只在与最后一和弦不同时）
    if let Some(last) = out.last() {
        let tonic_chord = Chord::new(tonic, theory::chord_kind(if minor { "min" } else { "maj" }).unwrap());
        if last.chord.root != tonic_chord.root || last.chord.kind.id != tonic_chord.kind.id {
            let start = last.start + last.beats;
            out.push(ChordSpan { start, beats: beats_per_bar, chord: tonic_chord, section: sections.len() - 1 });
        }
    }
    out
}

/// 取某拍处的和弦
pub fn chord_at<'a>(timeline: &'a [ChordSpan], beat: f64) -> Option<&'a ChordSpan> {
    timeline.iter().rev().find(|c| beat >= c.start - 1e-9 && beat < c.start + c.beats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roman_parsing() {
        let v = parse_roman("V7");
        assert_eq!((v.degree, v.kind.id, v.accidental), (4, "dom7", 0));
        assert_eq!(v.resolve(0).symbol(false), "G7");
        let bvii = parse_roman("bVII");
        assert_eq!((bvii.degree, bvii.kind.id, bvii.accidental), (6, "maj", -1));
        assert_eq!(bvii.resolve(2).symbol(false), "C");
        let vi = parse_roman("vi");
        assert_eq!(vi.resolve(0).symbol(false), "Am");
        assert_eq!(parse_roman("ii°").resolve(0).symbol(false), "Ddim");
        assert_eq!(parse_roman("i").resolve(9).symbol(false), "Am");
        assert_eq!(parse_roman("Imaj7").resolve(0).symbol(false), "Cmaj7");
        assert_eq!(parse_roman("IV7").resolve(2).symbol(false), "G7");
        assert_eq!(parse_roman("vii°7").resolve(0).symbol(false), "Bdim7");
        assert_eq!(parse_roman("iii").resolve(0).symbol(false), "Em");
        assert_eq!(parse_progression("I V vi IV").len(), 4);
    }

    #[test]
    fn styles_lookup() {
        assert_eq!(style_by_id("pop").unwrap().default_bpm, 112.0);
        assert_eq!(style_by_id("Lo-Fi").unwrap().id, "lofi");
        assert_eq!(alias_style("爵士").unwrap().id, "jazz");
        assert!(style_by_id("nope").is_none());
        for s in STYLES {
            assert!(!s.progressions.is_empty());
            for p in s.progressions {
                assert!(!parse_progression(p).is_empty(), "{} has empty progression", s.id);
            }
            assert!(theory::instrument(s.melody_inst).is_some(), "{} melody inst", s.id);
            assert!(theory::instrument(s.chord_inst).is_some(), "{} chord inst", s.id);
            assert!(theory::instrument(s.bass_inst).is_some(), "{} bass inst", s.id);
        }
    }

    #[test]
    fn structure_and_timeline() {
        let style = style_by_id("pop").unwrap();
        let secs = plan_structure(style.structure, 0, 8);
        let labels: Vec<&str> = secs.iter().map(|s| s.kind.label()).collect();
        assert_eq!(labels, vec!["前奏", "主歌", "主歌", "副歌", "主歌", "副歌", "尾声"]);
        assert_eq!(secs.iter().map(|s| s.bars).sum::<usize>(), 4 + 8 * 5 + 4);
        let scaled = plan_structure("intro-A-B-A-B-outro", 48, 8);
        assert_eq!(scaled.iter().map(|s| s.bars).sum::<usize>(), 48);
        let tl = chord_timeline(&secs, 0, false, style, 4.0);
        assert!(tl.windows(2).all(|w| w[0].start + w[0].beats <= w[1].start + 1e-9));
        assert_eq!(tl[0].chord.symbol(false), "C");
        assert_eq!(tl[1].chord.symbol(false), "G");
        assert_eq!(chord_at(&tl, 4.0).unwrap().chord.symbol(false), "G");
        let last = tl.last().unwrap();
        assert_eq!(last.chord.symbol(false), "C", "ends on tonic");
        // 小调风格：trap 的 i VI i VII 在 A 小调为 Am F Am G
        let trap = style_by_id("trap").unwrap();
        let secs = plan_structure("A", 0, 8);
        let tl = chord_timeline(&secs, 9, true, trap, 4.0);
        let syms: Vec<String> = tl.iter().take(4).map(|c| c.chord.symbol(false)).collect();
        assert_eq!(syms, vec!["Am", "F", "Am", "G"]);
    }
}

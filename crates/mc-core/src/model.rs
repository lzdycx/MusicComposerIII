//! 数据模型：两种格式。
//!
//! * **工程格式（Project）**：与浏览器端 `MC.store` 完全一致的 JSON，
//!   时间单位为 tick（PPQ = 480），音符位置相对片段起点。
//! * **乐谱格式（Score v3）**：Agent 工具使用的严格格式，
//!   时间单位为四分音符拍（`musical`）或秒（`absolute`），音高允许浮点。
//!
//! 主机内部以工程格式为准，`convert` 模块负责两者互转。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::theory;

// ---------------------------------------------------------------------------
// 工程格式
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default = "default_bpm")]
    pub bpm: f64,
    #[serde(default = "default_time_sig", rename = "timeSig")]
    pub time_sig: [u8; 2],
    #[serde(default)]
    pub key: i64,
    #[serde(default = "default_scale")]
    pub scale: String,
    #[serde(default = "default_master")]
    pub master: f64,
    #[serde(default, rename = "loop")]
    pub loop_: LoopRegion,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopRegion {
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub start: i64,
    #[serde(default)]
    pub end: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_inst")]
    pub inst: String,
    #[serde(default)]
    pub color: String,
    #[serde(default = "default_vol")]
    pub vol: f64,
    #[serde(default)]
    pub pan: f64,
    #[serde(default)]
    pub rev: f64,
    #[serde(default)]
    pub dly: f64,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub clips: Vec<Clip>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub start: i64,
    #[serde(default)]
    pub len: i64,
    #[serde(default)]
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    #[serde(default)]
    pub id: String,
    /// 音高（MIDI，整数；鼓轨为 GM 打击乐键位）
    pub p: i64,
    /// 相对片段起点的 tick
    pub s: i64,
    /// 长度（tick）
    pub l: i64,
    /// 力度 1..127
    pub v: i64,
    /// 静音
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub m: bool,
}

fn default_name() -> String { "未命名工程".into() }
fn default_bpm() -> f64 { 120.0 }
fn default_time_sig() -> [u8; 2] { [4, 4] }
fn default_scale() -> String { "major".into() }
fn default_master() -> f64 { 0.8 }
fn default_inst() -> String { "piano".into() }
fn default_vol() -> f64 { 0.7 }

impl Default for LoopRegion {
    fn default() -> Self {
        LoopRegion { on: false, start: 0, end: theory::PPQ * 16 }
    }
}

impl Project {
    pub fn new(name: &str) -> Self {
        Project {
            name: name.to_string(),
            bpm: 120.0,
            time_sig: [4, 4],
            key: 0,
            scale: "major".into(),
            master: 0.8,
            loop_: LoopRegion::default(),
            tracks: Vec::new(),
        }
    }

    /// 每拍的 tick 数（随拍号分母变化）
    pub fn beat_ticks(&self) -> i64 {
        (theory::PPQ * 4) / self.time_sig[1].max(1) as i64
    }

    /// 每小节的 tick 数
    pub fn bar_ticks(&self) -> i64 {
        self.beat_ticks() * self.time_sig[0].max(1) as i64
    }

    /// 全曲终点（绝对 tick）
    pub fn song_end(&self) -> i64 {
        let mut e = 0;
        for t in &self.tracks {
            for c in &t.clips {
                e = e.max(c.start + c.len);
            }
        }
        e
    }

    pub fn track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_mut(&mut self, id: &str) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    pub fn is_drum_track(&self, t: &Track) -> bool {
        theory::instrument(&t.inst).map(|i| i.drums).unwrap_or(false)
    }

    /// 全曲音符总数
    pub fn note_count(&self) -> usize {
        self.tracks.iter().map(|t| t.clips.iter().map(|c| c.notes.len()).sum::<usize>()).sum()
    }

    /// 全部 ID（轨道 / 片段 / 音符）
    pub fn all_ids(&self) -> HashSet<String> {
        let mut s = HashSet::new();
        for t in &self.tracks {
            s.insert(t.id.clone());
            for c in &t.clips {
                s.insert(c.id.clone());
                for n in &c.notes {
                    s.insert(n.id.clone());
                }
            }
        }
        s
    }

    /// 为轨道挑一个未被占用的名字
    pub fn unique_track_name(&self, base: &str) -> String {
        let names: HashSet<&str> = self.tracks.iter().map(|t| t.name.as_str()).collect();
        if !names.contains(base) {
            return base.to_string();
        }
        let mut i = 2;
        loop {
            let cand = format!("{base} {i}");
            if !names.contains(cand.as_str()) {
                return cand;
            }
            i += 1;
        }
    }
}

impl Track {
    pub fn new(inst: &str, name: &str, color: &str) -> Self {
        let i = theory::instrument(inst).unwrap_or(&theory::INSTRUMENTS[0]);
        Track {
            id: new_id(),
            name: name.to_string(),
            inst: i.id.to_string(),
            color: color.to_string(),
            vol: 0.7,
            pan: 0.0,
            rev: i.reverb,
            dly: 0.0,
            mute: false,
            solo: false,
            clips: Vec::new(),
        }
    }

    pub fn is_drum(&self) -> bool {
        theory::instrument(&self.inst).map(|i| i.drums).unwrap_or(false)
    }

    /// 音符总数
    pub fn note_count(&self) -> usize {
        self.clips.iter().map(|c| c.notes.len()).sum()
    }

    /// 终点（绝对 tick）
    pub fn end(&self) -> i64 {
        self.clips.iter().map(|c| c.start + c.len).max().unwrap_or(0)
    }
}

impl Clip {
    pub fn new(start: i64, len: i64) -> Self {
        Clip { id: new_id(), name: String::new(), start, len, notes: Vec::new() }
    }

    /// 片段终点（绝对 tick）
    pub fn end(&self) -> i64 {
        self.start + self.len
    }
}

impl Note {
    pub fn new(p: i64, s: i64, l: i64, v: i64) -> Self {
        Note { id: new_id(), p, s, l, v, m: false }
    }

    /// 终点（相对 tick）
    pub fn end(&self) -> i64 {
        self.s + self.l
    }
}

// ---------------------------------------------------------------------------
// ID 生成
// ---------------------------------------------------------------------------

static ID_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// 生成短 ID：时间低 36 位 + 计数器，base36，与前端 `MC.nextId` 风格相近
pub fn new_id() -> String {
    let n = ID_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    format!("{}{}", to_base36(t & 0xFFFF_FFF), to_base36(n))
}

pub fn to_base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = Vec::new();
    while n > 0 {
        buf.push(D[(n % 36) as usize]);
        n /= 36;
    }
    buf.reverse();
    String::from_utf8(buf).unwrap()
}

/// 检查 ID 是否满足 v3 规则：`[a-zA-Z0-9_-]`、1..100 字符
pub fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

// ---------------------------------------------------------------------------
// 乐谱格式 v3
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Timebase {
    #[default]
    Musical,
    Absolute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    #[default]
    Composition,
    AudioTranscription,
    Legacy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    #[default]
    NeedsReview,
    Reviewed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Score {
    pub schema_version: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub timebase: Timebase,
    #[serde(default = "default_bpm")]
    pub bpm: f64,
    /// 全曲长度（与 timebase 同单位）
    pub duration: f64,
    #[serde(default)]
    pub seed: u32,
    #[serde(default)]
    pub source_offset_seconds: f64,
    #[serde(default)]
    pub origin: Origin,
    #[serde(default)]
    pub review_status: ReviewStatus,
    #[serde(default)]
    pub tracks: Vec<ScoreTrack>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoreTrack {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// 内置合成器参考：sine / tri / beep / fm / pulse / saw / noise / hollow / pretty_bell
    #[serde(default)]
    pub synth: Option<String>,
    /// 乐器目录中的音色 ID（`music_timbres`）
    #[serde(default)]
    pub instrument_id: Option<String>,
    #[serde(default)]
    pub is_drum: bool,
    #[serde(default = "default_gain")]
    pub gain: f64,
    #[serde(default)]
    pub pan: f64,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub events: Vec<Event>,
}

fn default_gain() -> f64 { 1.0 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: String,
    pub start: f64,
    pub duration: f64,
    pub pitch: f64,
    #[serde(default = "default_vel")]
    pub velocity: f64,
    #[serde(default)]
    pub pan: Option<f64>,
    /// 鼓类别；鼓轨必填，有音高轨不得出现
    #[serde(default)]
    pub drum: Option<String>,
}

fn default_vel() -> f64 { 0.8 }

pub const SYNTH_ENUM: &[&str] = &["sine", "tri", "beep", "fm", "pulse", "saw", "noise", "hollow", "pretty_bell"];

/// v3 资源上限（与 Music Composer Ⅱ 一致）
pub mod limits {
    pub const MAX_SECONDS: f64 = 600.0;
    pub const MAX_TRACKS: usize = 32;
    pub const MAX_NOTES: usize = 50_000;
    pub const MAX_POLYPHONY: usize = 128;
    pub const BPM_MIN: f64 = 30.0;
    pub const BPM_MAX: f64 = 240.0;
    pub const MAX_BEATS: f64 = 2400.0;
    pub const TITLE_MAX: usize = 200;
    pub const NAME_MAX: usize = 100;
}

impl Score {
    pub fn empty(title: &str) -> Self {
        Score {
            schema_version: 3,
            title: title.to_string(),
            timebase: Timebase::Musical,
            bpm: 120.0,
            duration: 16.0,
            seed: 0,
            source_offset_seconds: 0.0,
            origin: Origin::Composition,
            review_status: ReviewStatus::NeedsReview,
            tracks: Vec::new(),
        }
    }

    pub fn note_count(&self) -> usize {
        self.tracks.iter().map(|t| t.events.len()).sum()
    }

    /// 全曲秒数
    pub fn seconds(&self) -> f64 {
        match self.timebase {
            Timebase::Musical => theory::beats_to_seconds(self.duration, self.bpm),
            Timebase::Absolute => self.duration,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_json_matches_frontend_shape() {
        let raw = r##"{"name":"雨后城市","bpm":96,"timeSig":[4,4],"key":0,"scale":"minor","master":0.8,
            "loop":{"on":true,"start":0,"end":7680},
            "tracks":[{"id":"t1","name":"钢琴","inst":"piano","color":"#ff6b6b","vol":0.7,"pan":0,"rev":0.18,"dly":0,
            "mute":false,"solo":false,"clips":[{"id":"c1","name":"","start":0,"len":1920,
            "notes":[{"id":"n1","p":60,"s":0,"l":480,"v":100},{"id":"n2","p":64,"s":480,"l":480,"v":90,"m":true}]}]}]}"##;
        let p: Project = serde_json::from_str(raw).unwrap();
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(p.tracks[0].clips[0].notes[1].m, true);
        assert_eq!(p.bar_ticks(), 1920);
        let out = serde_json::to_value(&p).unwrap();
        assert_eq!(out["timeSig"], serde_json::json!([4, 4]));
        assert_eq!(out["tracks"][0]["clips"][0]["notes"][0]["l"], 480);
        assert!(out["tracks"][0]["clips"][0]["notes"][0].get("m").is_none());
        assert_eq!(out["tracks"][0]["clips"][0]["notes"][1]["m"], true);
        assert_eq!(out["loop"]["on"], true);
    }

    #[test]
    fn project_defaults_and_helpers() {
        let p: Project = serde_json::from_str("{}").unwrap();
        assert_eq!(p.bpm, 120.0);
        assert_eq!(p.time_sig, [4, 4]);
        assert_eq!(p.loop_.end, 7680);
        let mut q = Project::new("x");
        let t = q.tracks.len();
        let _ = t;
        q.tracks.push(Track::new("bass", "贝斯", "#ff6b6b"));
        q.tracks.push(Track::new("bass", "贝斯", "#ff9f43"));
        assert_eq!(q.unique_track_name("贝斯"), "贝斯 2");
        assert_eq!(q.unique_track_name("新轨"), "新轨");
        assert!(q.tracks[0].rev - 0.02 < 1e-9);
        assert_eq!(q.all_ids().len(), 2);
        let n1 = new_id();
        let n2 = new_id();
        assert_ne!(n1, n2);
        assert!(valid_id("abc-123_X") && !valid_id("") && !valid_id("a b"));
    }

    #[test]
    fn score_json_roundtrip_and_strictness() {
        let raw = r#"{"schema_version":3,"title":"T","timebase":"musical","bpm":100,"duration":8,
            "tracks":[{"id":"v1","name":"Violin","instrument_id":"piano","is_drum":false,
            "events":[{"id":"e1","start":0,"duration":1,"pitch":60.5,"velocity":0.9,"pan":-0.5}]}]}"#;
        let s: Score = serde_json::from_str(raw).unwrap();
        assert_eq!(s.tracks[0].events[0].pitch, 60.5);
        assert_eq!(s.tracks[0].events[0].drum, None);
        let out = serde_json::to_string(&s).unwrap();
        assert!(out.contains("\"review_status\":\"needs_review\""));
        assert!(out.contains("\"origin\":\"composition\""));
        let bad = serde_json::from_str::<Score>(r#"{"schema_version":3,"duration":8,"hack":1}"#);
        assert!(bad.is_err());
        let d: Score = serde_json::from_str(r#"{"schema_version":3,"duration":8,"tracks":[{"id":"d","is_drum":true,"events":[{"id":"e","start":0,"duration":0.5,"pitch":36,"drum":"kick"}]}]}"#).unwrap();
        assert_eq!(d.tracks[0].events[0].drum.as_deref(), Some("kick"));
        assert!((d.seconds() - 4.0).abs() < 1e-9);
    }
}

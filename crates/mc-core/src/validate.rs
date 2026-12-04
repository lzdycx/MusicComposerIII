//! 校验与归一化：工程格式（宽松、自动修正）与乐谱 v3 格式（严格、只报告不改写）。

use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use crate::model::{self, limits, Event, Project, Score, Timebase};
use crate::theory;

/// 一条校验问题
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Issue {
    /// 字段路径，例如 `tracks[2].events[17].pitch`
    pub path: String,
    pub message: String,
}

impl Issue {
    fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Issue { path: path.into(), message: message.into() }
    }
}

/// 校验失败时的问题集合
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ValidationError {
    pub issues: Vec<Issue>,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "乐谱校验失败（{} 项）：", self.issues.len())?;
        for (i, it) in self.issues.iter().take(5).enumerate() {
            if i > 0 {
                write!(f, "；")?;
            }
            write!(f, "{}: {}", it.path, it.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ValidationError {}

// ---------------------------------------------------------------------------
// 工程格式：归一化（对应前端 store.js 的 normalize）
// ---------------------------------------------------------------------------

fn num(v: &Value, lo: f64, hi: f64, def: f64) -> f64 {
    let x = match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        _ => f64::NAN,
    };
    if x.is_finite() {
        x.clamp(lo, hi)
    } else {
        def
    }
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// 把任意 JSON 归一化为合法工程：越界值夹到范围内、未知乐器回退、无效或重复的 ID 重新生成。
pub fn normalize_project(value: &Value) -> Project {
    let p = value.as_object();
    let get = |k: &str| p.and_then(|m| m.get(k)).cloned().unwrap_or(Value::Null);
    let mut out = Project::new(&s(&get("name")).chars().take(60).collect::<String>());
    out.bpm = (num(&get("bpm"), 20.0, 300.0, 120.0) * 100.0).round() / 100.0;
    if let Some(ts) = get("timeSig").as_array() {
        let n = num(ts.first().unwrap_or(&Value::Null), 1.0, 16.0, 4.0).round() as u8;
        let d = ts.get(1).and_then(|v| v.as_u64()).and_then(|d| [1u64, 2, 4, 8, 16].iter().find(|x| **x == d).copied()).unwrap_or(4) as u8;
        out.time_sig = [n.max(1), d];
    }
    out.key = ((num(&get("key"), 0.0, 11.0, 0.0).round() as i64).rem_euclid(12)) as i64;
    let scale = s(&get("scale"));
    out.scale = if theory::scale_by_id(&scale).id == scale {
        scale
    } else {
        "major".into()
    };
    out.master = num(&get("master"), 0.0, 1.0, 0.8);
    let bar = (theory::PPQ * 4) / out.time_sig[1] as i64 * out.time_sig[0] as i64;
    if let Some(l) = get("loop").as_object() {
        let ls = num(l.get("start").unwrap_or(&Value::Null), 0.0, 1e9, 0.0).max(0.0).round() as i64;
        let le = num(l.get("end").unwrap_or(&Value::Null), 0.0, 1e9, ls as f64).round() as i64;
        out.loop_ = model::LoopRegion {
            on: l.get("on").and_then(|v| v.as_bool()).unwrap_or(false),
            start: ls,
            end: if le > ls { le } else { ls + bar * 4 },
        };
    }

    let mut used: HashSet<String> = HashSet::new();
    let take_id = |v: &Value, used: &mut HashSet<String>| -> String {
        let id = s(v);
        if model::valid_id(&id) && used.insert(id.clone()) {
            id
        } else {
            let mut n = model::new_id();
            while !used.insert(n.clone()) {
                n = model::new_id();
            }
            n
        }
    };

    if let Some(tracks) = get("tracks").as_array() {
        for (i, tv) in tracks.iter().enumerate() {
            let t = tv.as_object();
            let g = |k: &str| t.and_then(|m| m.get(k)).cloned().unwrap_or(Value::Null);
            let inst_id = s(&g("inst"));
            let inst_id = if crate::timbres::known_inst(&inst_id) { inst_id } else { theory::INSTRUMENTS[0].id.to_string() };
            let inst_reverb = crate::timbres::inst_reverb(&inst_id).unwrap_or(0.2);
            let color = s(&g("color"));
            let color_ok = color.len() == 7 && color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit());
            let color = if color_ok {
                color.to_lowercase()
            } else {
                theory::TRACK_COLORS[[6usize, 2, 4, 9, 0, 8, 5, 1, 3, 7, 10, 11][i % 12]].to_string()
            };
            let mut tr = model::Track {
                id: take_id(&g("id"), &mut used),
                name: s(&g("name")).chars().take(40).collect::<String>(),
                inst: inst_id.clone(),
                color,
                vol: num(&g("vol"), 0.0, 1.0, 0.7),
                pan: num(&g("pan"), -1.0, 1.0, 0.0),
                rev: num(&g("rev"), 0.0, 1.0, inst_reverb),
                dly: num(&g("dly"), 0.0, 1.0, 0.0),
                mute: g("mute").as_bool().unwrap_or(false),
                solo: g("solo").as_bool().unwrap_or(false),
                clips: Vec::new(),
            };
            if tr.name.is_empty() {
                tr.name = format!("轨道 {}", i + 1);
            }
            if let Some(clips) = g("clips").as_array() {
                for cv in clips {
                    let c = cv.as_object();
                    let gc = |k: &str| c.and_then(|m| m.get(k)).cloned().unwrap_or(Value::Null);
                    let mut clip = model::Clip {
                        id: take_id(&gc("id"), &mut used),
                        name: s(&gc("name")).chars().take(40).collect::<String>(),
                        start: num(&gc("start"), 0.0, 1e9, 0.0).max(0.0).round() as i64,
                        len: num(&gc("len"), 1.0, 1e9, bar as f64).max(1.0).round() as i64,
                        notes: Vec::new(),
                    };
                    if let Some(notes) = gc("notes").as_array() {
                        for nv in notes {
                            let n = nv.as_object();
                            let gn = |k: &str| n.and_then(|m| m.get(k)).cloned().unwrap_or(Value::Null);
                            clip.notes.push(model::Note {
                                id: take_id(&gn("id"), &mut used),
                                p: num(&gn("p"), 0.0, 127.0, 60.0).round() as i64,
                                s: num(&gn("s"), -1e9, 1e9, 0.0).round() as i64,
                                l: num(&gn("l"), 1.0, 1e9, 120.0).max(1.0).round() as i64,
                                v: num(&gn("v"), 1.0, 127.0, 100.0).round() as i64,
                                m: gn("m").as_bool().unwrap_or(false),
                            });
                        }
                    }
                    tr.clips.push(clip);
                }
            }
            out.tracks.push(tr);
        }
    }
    out
}

/// 工程格式的轻量校验（归一化之后应当总能通过；用于工具直接提交工程的场景）
pub fn validate_project(p: &Project) -> Result<(), ValidationError> {
    let mut issues = Vec::new();
    if !(20.0..=300.0).contains(&p.bpm) {
        issues.push(Issue::new("bpm", "bpm 必须在 20..300"));
    }
    if !(1..=16).contains(&p.time_sig[0]) || ![1, 2, 4, 8, 16].contains(&p.time_sig[1]) {
        issues.push(Issue::new("timeSig", "拍号分子 1..16，分母只能是 1/2/4/8/16"));
    }
    if p.tracks.len() > limits::MAX_TRACKS {
        issues.push(Issue::new("tracks", format!("轨道最多 {} 条", limits::MAX_TRACKS)));
    }
    if p.note_count() > limits::MAX_NOTES {
        issues.push(Issue::new("tracks", format!("音符最多 {} 个", limits::MAX_NOTES)));
    }
    let mut ids = HashSet::new();
    let total = p.song_end();
    if theory::ticks_to_beats(total) * 60.0 / p.bpm > limits::MAX_SECONDS {
        issues.push(Issue::new("tracks", format!("全曲最长 {} 秒", limits::MAX_SECONDS as u32)));
    }
    for (ti, t) in p.tracks.iter().enumerate() {
        if !crate::timbres::known_inst(&t.inst) {
            issues.push(Issue::new(format!("tracks[{ti}].inst"), format!("未知乐器 {}", t.inst)));
        }
        for (ci, c) in t.clips.iter().enumerate() {
            if c.len < 1 {
                issues.push(Issue::new(format!("tracks[{ti}].clips[{ci}].len"), "片段长度必须 ≥ 1"));
            }
            for (ni, n) in c.notes.iter().enumerate() {
                if !(0..=127).contains(&n.p) {
                    issues.push(Issue::new(format!("tracks[{ti}].clips[{ci}].notes[{ni}].p"), "音高必须在 0..127"));
                }
                if n.l < 1 {
                    issues.push(Issue::new(format!("tracks[{ti}].clips[{ci}].notes[{ni}].l"), "音符长度必须 ≥ 1"));
                }
                if !(1..=127).contains(&n.v) {
                    issues.push(Issue::new(format!("tracks[{ti}].clips[{ci}].notes[{ni}].v"), "力度必须在 1..127"));
                }
                // 前端允许音符超出片段范围（normalize 不修正），这里同样不作为错误
                if !ids.insert(&n.id) {
                    issues.push(Issue::new(format!("tracks[{ti}].clips[{ci}].notes[{ni}].id"), "音符 ID 重复"));
                }
            }
        }
    }
    if issues.is_empty() {
        Ok(())
    } else {
        Err(ValidationError { issues })
    }
}

// ---------------------------------------------------------------------------
// 乐谱 v3：严格校验
// ---------------------------------------------------------------------------

fn is_drum_instrument(id: &str) -> bool {
    crate::timbres::inst_is_drum(id).unwrap_or(false)
}

/// 计算最大同时发声数（扫描线）
pub fn max_polyphony<'a>(events: impl Iterator<Item = &'a Event>) -> usize {
    let mut pts: Vec<(f64, i32)> = Vec::new();
    for e in events {
        pts.push((e.start, 1));
        pts.push((e.start + e.duration, -1));
    }
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
    let mut cur: i32 = 0;
    let mut max: usize = 0;
    for (_, d) in pts {
        cur += d;
        max = max.max(cur as usize);
    }
    max
}

/// 严格校验 v3 乐谱；返回全部问题
pub fn validate_score(score: &Score) -> Result<Vec<Issue>, ValidationError> {
    let mut issues: Vec<Issue> = Vec::new();
    macro_rules! add { ($p:expr, $m:expr $(,)?) => { issues.push(Issue::new(String::from($p), String::from($m))) } }

    if score.schema_version != 3 {
        add!("schema_version", format!("schema_version 必须为 3，当前 {}", score.schema_version));
    }
    if score.title.chars().count() > limits::TITLE_MAX {
        add!("title", format!("title 最多 {} 字符", limits::TITLE_MAX));
    }
    if !(limits::BPM_MIN..=limits::BPM_MAX).contains(&score.bpm) {
        add!("bpm", format!("bpm 必须在 {}..{}", limits::BPM_MIN as u32, limits::BPM_MAX as u32));
    }
    if !(score.duration.is_finite() && score.duration > 0.0) {
        add!("duration", "duration 必须大于 0");
    } else if score.timebase == Timebase::Musical && score.duration > limits::MAX_BEATS {
        add!("duration", format!("拍数最多 {}", limits::MAX_BEATS as u32));
    }
    if score.seconds() > limits::MAX_SECONDS + 1e-6 {
        add!("duration", format!("全曲最长 {} 秒", limits::MAX_SECONDS as u32));
    }
    if score.tracks.len() > limits::MAX_TRACKS {
        add!("tracks", format!("声部最多 {} 个", limits::MAX_TRACKS));
    }
    let n = score.note_count();
    if n > limits::MAX_NOTES {
        add!("tracks", format!("音符最多 {} 个，当前 {n}", limits::MAX_NOTES));
    }

    let mut track_ids: HashMap<&str, usize> = HashMap::new();
    let mut event_ids: HashMap<&str, String> = HashMap::new();
    let mut all_events: Vec<&Event> = Vec::with_capacity(n);

    for (ti, t) in score.tracks.iter().enumerate() {
        let tp = format!("tracks[{ti}]");
        if !model::valid_id(&t.id) {
            add!(format!("{tp}.id"), "声部 id 只能包含 [a-zA-Z0-9_-]，长度 1..100");
        }
        if let Some(&prev) = track_ids.get(t.id.as_str()) {
            add!(format!("{tp}.id"), format!("声部 id 重复（与 tracks[{prev}] 相同）"));
        }
        track_ids.insert(&t.id, ti);
        if t.name.chars().count() > limits::NAME_MAX {
            add!(format!("{tp}.name"), format!("声部 name 最多 {} 字符", limits::NAME_MAX));
        }
        if let Some(sy) = &t.synth {
            if !model::SYNTH_ENUM.contains(&sy.as_str()) {
                add!(format!("{tp}.synth"), format!("synth 只能是 {:?}", model::SYNTH_ENUM));
            }
        }
        match &t.instrument_id {
            Some(iid) => {
                if !crate::timbres::known_inst(iid) {
                    add!(format!("{tp}.instrument_id"), format!("未知音色 {iid}；只能使用 music_timbres 返回的 ID"));
                } else if is_drum_instrument(iid) != t.is_drum {
                    add!(
                        format!("{tp}.instrument_id"),
                        format!("音色 {iid} 与 is_drum={} 不匹配：鼓音色必须 is_drum=true，有音高音色必须 is_drum=false", t.is_drum),
                    );
                }
            }
            None => {
                if t.synth.is_none() {
                    add!(format!("{tp}.synth"), "instrument_id 与 synth 至少给出一个");
                }
            }
        }
        if !(0.0..=1.0).contains(&t.gain) {
            add!(format!("{tp}.gain"), "gain 必须在 0..1");
        }
        if !(-1.0..=1.0).contains(&t.pan) {
            add!(format!("{tp}.pan"), "pan 必须在 -1..1");
        }
        for (ei, e) in t.events.iter().enumerate() {
            let ep = format!("{tp}.events[{ei}]");
            if !model::valid_id(&e.id) {
                add!(format!("{ep}.id"), "音符 id 只能包含 [a-zA-Z0-9_-]，长度 1..100");
            }
            if let Some(prev) = event_ids.get(e.id.as_str()) {
                add!(format!("{ep}.id"), format!("音符 id 与 {prev} 重复；全部音符 ID 必须全曲唯一"));
            }
            event_ids.insert(&e.id, ep.clone());
            if !e.start.is_finite() || e.start < 0.0 {
                add!(format!("{ep}.start"), "start 必须 ≥ 0");
            }
            if !e.duration.is_finite() || e.duration <= 0.0 {
                add!(format!("{ep}.duration"), "duration 必须 > 0");
            }
            if e.start + e.duration > score.duration + 1e-6 {
                add!(format!("{ep}"), "start + duration 不得超过全曲 duration");
            }
            if !e.pitch.is_finite() || !(0.0..=127.0).contains(&e.pitch) {
                add!(format!("{ep}.pitch"), "pitch 必须在 0..127（允许小数）");
            }
            if !e.velocity.is_finite() || !(0.0..=1.0).contains(&e.velocity) {
                add!(format!("{ep}.velocity"), "velocity 必须在 0..1");
            }
            if let Some(p) = e.pan {
                if !(-1.0..=1.0).contains(&p) {
                    add!(format!("{ep}.pan"), "pan 必须在 -1..1");
                }
            }
            match (&e.drum, t.is_drum) {
                (Some(d), true) => {
                    if theory::DrumClass::from_id(d).is_none() {
                        add!(format!("{ep}.drum"), format!("drum 只能是 kick/snare/hat/tom/cymbal/unknown_percussion，当前 {d}"));
                    }
                }
                (None, true) => {
                    // 整轨是某一个鼓件音色（音色库里的 kick/snare/…）时，允许省略逐音符 drum 类别
                    let inst_class = t.instrument_id.as_deref().and_then(crate::timbres::inst_drum_class);
                    if inst_class.is_none() {
                        add!(format!("{ep}.drum"), "鼓轨每个音符都必须带 drum 类别");
                    }
                }
                (Some(_), false) => add!(format!("{ep}.drum"), "有音高轨不得包含 drum 字段"),
                (None, false) => {}
            }
            all_events.push(e);
        }
    }

    let poly = max_polyphony(all_events.into_iter());
    if poly > limits::MAX_POLYPHONY {
        add!("tracks", format!("同时发声最多 {} 个音符，当前 {poly}", limits::MAX_POLYPHONY));
    }

    if issues.is_empty() {
        Ok(vec![])
    } else {
        Err(ValidationError { issues })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_fixes_bad_values_but_keeps_ids() {
        let v = json!({"name":"x","bpm":999,"timeSig":[5,3],"key":-1,"scale":"zzz","master":2,
            "loop":{"on":"yes","start":-5,"end":10},
            "tracks":[{"id":"keep","inst":"nope","color":"RED","vol":5,"pan":-9,
              "clips":[{"id":"c","start":-3,"len":0,"notes":[{"id":"dup","p":300,"s":-1,"l":0,"v":0},
                                                                 {"id":"dup","p":"60.4","s":1,"l":2,"v":"3"}]}]},
                      {"id":"keep","inst":"bass","clips":[]}]});
        let p = normalize_project(&v);
        assert_eq!(p.bpm, 300.0);
        assert_eq!(p.time_sig, [5, 4]);
        assert_eq!(p.key, 0, "clamped before modulo, same as the frontend");
        assert_eq!(p.scale, "major");
        assert_eq!(p.master, 1.0);
        assert!(!p.loop_.on);
        assert_eq!(p.loop_.start, 0);
        assert_eq!(p.loop_.end, 10);
        assert_eq!(p.tracks[0].id, "keep");
        assert_ne!(p.tracks[1].id, "keep", "duplicate ids must be regenerated");
        assert_eq!(p.tracks[0].inst, "piano");
        assert_eq!(p.tracks[0].color, "#5aa8ff");
        assert_eq!(p.tracks[0].clips[0].notes[0].p, 127);
        assert_eq!(p.tracks[0].clips[0].notes[1].p, 60);
        assert_eq!(p.tracks[0].clips[0].notes[1].v, 3);
        assert_ne!(p.tracks[0].clips[0].notes[0].id, p.tracks[0].clips[0].notes[1].id);
        validate_project(&p).unwrap();
    }

    fn ok_score() -> Score {
        serde_json::from_value(json!({
            "schema_version":3,"title":"ok","bpm":120,"duration":4,
            "tracks":[
                {"id":"mel","name":"Melody","instrument_id":"piano","is_drum":false,
                 "events":[{"id":"n1","start":0,"duration":1,"pitch":60,"velocity":0.8},
                           {"id":"n2","start":1,"duration":1.5,"pitch":64.5,"velocity":0.5}]},
                {"id":"dr","name":"Drums","instrument_id":"drums","is_drum":true,
                 "events":[{"id":"d1","start":0,"duration":0.25,"pitch":36,"velocity":0.9,"drum":"kick"}]}
            ]})).unwrap()
    }

    #[test]
    fn score_ok_and_errors() {
        let s = ok_score();
        assert_eq!(validate_score(&s).unwrap(), vec![]);
        let mut bad = ok_score();
        bad.tracks[1].events[0].drum = None;
        bad.tracks[0].events[1].drum = Some("hat".into());
        bad.tracks[0].events[1].id = "n1".into();
        bad.tracks[0].events[0].pitch = 128.0;
        bad.tracks[0].instrument_id = Some("drums".into());
        bad.tracks[0].events[0].start = 3.5;
        bad.tracks[0].events[0].duration = 1.0;
        bad.tracks[0].gain = 2.0;
        bad.tracks.push(model::ScoreTrack { id: "mel".into(), name: String::new(), synth: None, instrument_id: None, is_drum: false, gain: 1.0, pan: 0.0, mute: false, solo: false, events: vec![] });
        let err = validate_score(&bad).unwrap_err();
        let paths: Vec<&str> = err.issues.iter().map(|i| i.path.as_str()).collect();
        assert!(paths.contains(&"tracks[1].events[0].drum"));
        assert!(paths.contains(&"tracks[0].events[1].drum"));
        assert!(paths.contains(&"tracks[0].events[1].id"));
        assert!(paths.contains(&"tracks[0].events[0].pitch"));
        assert!(paths.contains(&"tracks[0].instrument_id"));
        assert!(paths.contains(&"tracks[0].events[0]"));
        assert!(paths.contains(&"tracks[0].gain"));
        assert!(paths.contains(&"tracks[2].id"));
        assert!(paths.contains(&"tracks[2].synth"));
        assert!(err.to_string().starts_with("乐谱校验失败"));
    }

    #[test]
    fn polyphony_and_limits() {
        let mut s = ok_score();
        {
            let ev = &mut s.tracks[0].events;
            ev.clear();
            for i in 0..130 {
                ev.push(model::Event { id: format!("p{i}"), start: 0.0, duration: 1.0, pitch: 60.0, velocity: 0.5, pan: None, drum: None });
            }
        }
        let err = validate_score(&s).unwrap_err();
        assert!(err.issues.iter().any(|i| i.message.contains("128")), "{err:?}");
        s.tracks[0].events.truncate(127);
        assert!(validate_score(&s).is_ok(), "127 + 1 drum = 128 voices");
        assert_eq!(max_polyphony(s.tracks[0].events.iter()), 127);
        s.duration = 3000.0;
        assert!(validate_score(&s).unwrap_err().issues.iter().any(|i| i.path == "duration"));
    }
}

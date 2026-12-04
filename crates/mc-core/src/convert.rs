//! 工程格式 ⇄ 乐谱 v3 格式互转，以及 Agent 结果的「变更集」模型与应用。

use serde::{Deserialize, Serialize};

use crate::model::{self, Clip, Event, Note, Project, Score, ScoreTrack, Timebase, Track};
use crate::theory;

/// tick → 拍
fn tb(t: i64) -> f64 { theory::ticks_to_beats(t) }

/// 把一条工程轨道转为 v3 声部
pub fn track_to_score_track(tr: &Track) -> ScoreTrack {
    let inst = theory::instrument(&tr.inst);
    // 采样音色（本机音色库）没有内置合成参数，只给 instrument_id；内置音色额外给 synth
    let is_drum = crate::timbres::inst_is_drum(&tr.inst).unwrap_or(false);
    let mut events = Vec::new();
    for c in &tr.clips {
        for n in &c.notes {
            events.push(Event {
                id: if model::valid_id(&n.id) { n.id.clone() } else { model::new_id() },
                start: tb(c.start + n.s),
                duration: tb(n.l).max(1.0 / theory::PPQ as f64),
                pitch: n.p as f64,
                velocity: (n.v as f64 / 127.0).clamp(0.0, 1.0),
                pan: None,
                drum: if is_drum { Some(theory::drum_class_of(n.p).id().to_string()) } else { None },
            });
        }
    }
    events.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap().then(a.pitch.partial_cmp(&b.pitch).unwrap()));
    ScoreTrack {
        id: if model::valid_id(&tr.id) { tr.id.clone() } else { model::new_id() },
        name: tr.name.clone(),
        synth: inst.map(|i| i.synth.to_string()),
        instrument_id: Some(tr.inst.clone()),
        is_drum,
        gain: tr.vol,
        pan: tr.pan,
        mute: tr.mute,
        solo: tr.solo,
        events,
    }
}

/// 工程 → 乐谱 v3（musical 时间，全曲长度按小节向上取整）
pub fn project_to_score(p: &Project) -> Score {
    let bar = p.bar_ticks();
    let end = p.song_end();
    let bars = ((end + bar - 1) / bar).max(if end > 0 { 1 } else { 4 });
    Score {
        schema_version: 3,
        title: p.name.clone(),
        timebase: Timebase::Musical,
        bpm: p.bpm,
        duration: tb(bars * bar),
        seed: 0,
        source_offset_seconds: 0.0,
        origin: model::Origin::Composition,
        review_status: model::ReviewStatus::NeedsReview,
        tracks: p.tracks.iter().map(track_to_score_track).collect(),
    }
}

/// 把 v3 声部转成工程轨道：所有事件放入一个从首事件所在小节到末事件结束小节的片段。
pub fn score_track_to_track(st: &ScoreTrack, bpm: f64, timebase: Timebase, time_sig: [u8; 2]) -> Track {
    let beat = (theory::PPQ * 4) / time_sig[1].max(1) as i64;
    let bar = beat * time_sig[0].max(1) as i64;
    // 已知音色（含本机音色库）原样保留；未知 id 回退到默认音色
    let inst = match st.instrument_id.as_deref() {
        Some(id) if crate::timbres::known_inst(id) => id,
        _ => if st.is_drum { "drums" } else { "piano" },
    };
    let mut tr = Track::new(inst, &st.name, theory::TRACK_COLORS[0]);
    tr.id = st.id.clone();
    tr.vol = st.gain;
    tr.pan = st.pan;
    tr.mute = st.mute;
    tr.solo = st.solo;

    let to_tick = |x: f64| -> i64 {
        match timebase {
            Timebase::Musical => theory::beats_to_ticks(x),
            Timebase::Absolute => theory::beats_to_ticks(theory::seconds_to_beats(x, bpm)),
        }
    };
    let mut abs: Vec<(i64, i64, i64, i64)> = Vec::with_capacity(st.events.len());
    for e in &st.events {
        let pitch = if st.is_drum {
            // 鼓轨：pitch 为 35..81 的整数且与 drum 类别一致时作为 GM 打击乐键位，否则按类别取默认键位
            let cls = e.drum.as_deref().and_then(theory::DrumClass::from_id).unwrap_or(theory::DrumClass::UnknownPercussion);
            let k = e.pitch as i64;
            if e.pitch.fract() == 0.0 && (35..=81).contains(&k) && theory::drum_class_of(k) == cls {
                k
            } else {
                cls.default_key()
            }
        } else {
            e.pitch.round().clamp(0.0, 127.0) as i64
        };
        abs.push((to_tick(e.start), to_tick(e.duration).max(1), pitch, (e.velocity * 127.0).round().clamp(1.0, 127.0) as i64));
    }
    abs.sort();
    if abs.is_empty() {
        tr.clips.push(Clip::new(0, bar * 4));
        return tr;
    }
    let first = abs[0].0;
    let last_end = abs.iter().map(|a| a.0 + a.1).max().unwrap_or(0);
    let start = (first / bar).max(0) * bar;
    let len = (((last_end - start) + bar - 1) / bar).max(1) * bar;
    let mut clip = Clip::new(start, len);
    clip.name = st.name.clone();
    for (s, l, p, v) in abs {
        let s = (s - start).max(0);
        let l = l.min(clip.len - s).max(1);
        clip.notes.push(Note::new(p, s, l, v));
    }
    tr.clips.push(clip);
    tr
}

/// 乐谱 v3 → 工程
pub fn score_to_project(s: &Score, template: Option<&Project>) -> Project {
    let mut p = match template {
        Some(t) => Project::new(&t.name),
        None => Project::new(&s.title),
    };
    if let Some(t) = template {
        p.key = t.key;
        p.scale = t.scale.clone();
        p.master = t.master;
        p.loop_ = t.loop_.clone();
    }
    p.name = s.title.clone();
    p.bpm = if s.bpm.is_finite() && s.bpm > 0.0 { (s.bpm * 100.0).round() / 100.0 } else { 120.0 };
    let time_sig = template.map(|t| t.time_sig).unwrap_or([4, 4]);
    p.time_sig = time_sig;
    let mut used: Vec<String> = Vec::new();
    for st in &s.tracks {
        let mut tr = score_track_to_track(st, p.bpm, s.timebase, time_sig);
        if used.iter().any(|u| u == &tr.color) {
            tr.color = theory::pick_track_color(&used).to_string();
        }
        used.push(tr.color.clone());
        p.tracks.push(tr);
    }
    let end = p.song_end();
    if p.loop_.end <= 0 {
        p.loop_.end = end.max(p.bar_ticks() * 4);
    }
    p
}

/// 用乐谱中的同 ID 声部替换工程轨道（其它轨道不变）；乐谱里没有的轨道保持原样。
pub fn merge_score_tracks(p: &mut Project, s: &Score) -> usize {
    let mut n = 0;
    for st in &s.tracks {
        let new_tr = score_track_to_track(st, p.bpm, s.timebase, p.time_sig);
        match p.track_mut(&st.id) {
            Some(tr) => {
                let color = tr.color.clone();
                *tr = new_tr;
                tr.color = color;
            }
            None => {
                let used: Vec<String> = p.tracks.iter().map(|t| t.color.clone()).collect();
                let mut tr = new_tr;
                tr.color = theory::pick_track_color(&used).to_string();
                p.tracks.push(tr);
            }
        }
        n += 1;
    }
    n
}

// ---------------------------------------------------------------------------
// 变更集：Agent 结果对工程的结构化修改（主机与前端用同一语义应用）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeOp {
    Add,
    Replace,
    Remove,
}

/// 工程级元信息修改；`None` 表示不改
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MetaChanges {
    pub name: Option<String>,
    pub bpm: Option<f64>,
    pub time_sig: Option<[u8; 2]>,
    pub key: Option<i64>,
    pub scale: Option<String>,
    #[serde(default, rename = "loop")]
    pub loop_: Option<model::LoopRegion>,
}

/// 变更集
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProjectChanges {
    #[serde(default)]
    pub meta: Option<MetaChanges>,
    /// 新增轨道（ID 与现有冲突时自动换 ID）
    #[serde(default)]
    pub add_tracks: Vec<Track>,
    /// 同 ID 整轨替换
    #[serde(default)]
    pub replace_tracks: Vec<Track>,
    /// 删除的轨道 ID
    #[serde(default)]
    pub remove_track_ids: Vec<String>,
    /// 给既有轨道改元信息（名称 / 乐器 / 音量等），不动片段
    #[serde(default)]
    pub update_track_meta: Vec<Track>,
}

/// 应用结果摘要
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ApplyReport {
    pub added: Vec<String>,
    pub replaced: Vec<String>,
    pub removed: Vec<String>,
    pub updated: Vec<String>,
    /// 要替换 / 删除但不存在的轨道
    pub missing: Vec<String>,
    pub meta_changed: bool,
}

impl ProjectChanges {
    pub fn is_empty(&self) -> bool {
        self.meta.is_none()
            && self.add_tracks.is_empty()
            && self.replace_tracks.is_empty()
            && self.remove_track_ids.is_empty()
            && self.update_track_meta.is_empty()
    }

    /// 顺序：删除 → 替换 → 元信息更新 → 新增 → 工程元信息
    pub fn apply(&self, p: &mut Project) -> ApplyReport {
        let mut r = ApplyReport::default();
        for id in &self.remove_track_ids {
            if let Some(i) = p.tracks.iter().position(|t| &t.id == id) {
                p.tracks.remove(i);
                r.removed.push(id.clone());
            } else {
                r.missing.push(id.clone());
            }
        }
        for t in &self.replace_tracks {
            match p.track_mut(&t.id) {
                Some(tr) => {
                    let color = if t.color.is_empty() { tr.color.clone() } else { t.color.clone() };
                    *tr = t.clone();
                    tr.color = color;
                    r.replaced.push(t.id.clone());
                }
                None => r.missing.push(t.id.clone()),
            }
        }
        for t in &self.update_track_meta {
            if let Some(tr) = p.track_mut(&t.id) {
                tr.name = t.name.clone();
                tr.inst = t.inst.clone();
                tr.vol = t.vol;
                tr.pan = t.pan;
                tr.rev = t.rev;
                tr.dly = t.dly;
                tr.mute = t.mute;
                tr.solo = t.solo;
                r.updated.push(t.id.clone());
            } else {
                r.missing.push(t.id.clone());
            }
        }
        let mut used_ids: std::collections::HashSet<String> = p.all_ids();
        let mut used_colors: Vec<String> = p.tracks.iter().map(|t| t.color.clone()).collect();
        for t in &self.add_tracks {
            let mut tr = t.clone();
            if !model::valid_id(&tr.id) || used_ids.contains(&tr.id) {
                loop {
                    let n = model::new_id();
                    if used_ids.insert(n.clone()) {
                        tr.id = n;
                        break;
                    }
                }
            } else {
                used_ids.insert(tr.id.clone());
            }
            if theory::instrument(&tr.inst).is_none() {
                tr.inst = "piano".into();
            }
            if tr.color.is_empty() || used_colors.iter().any(|c| c.eq_ignore_ascii_case(&tr.color)) {
                tr.color = theory::pick_track_color(&used_colors).to_string();
            }
            used_colors.push(tr.color.clone());
            let name = p.unique_track_name(&tr.name);
            tr.name = name;
            p.tracks.push(tr.clone());
            r.added.push(tr.id.clone());
        }
        if let Some(m) = &self.meta {
            if let Some(n) = &m.name {
                if !n.is_empty() {
                    p.name = n.chars().take(60).collect();
                    r.meta_changed = true;
                }
            }
            if let Some(b) = m.bpm {
                if b.is_finite() && (20.0..=300.0).contains(&b) {
                    p.bpm = (b * 100.0).round() / 100.0;
                    r.meta_changed = true;
                }
            }
            if let Some(ts) = m.time_sig {
                if (1..=16).contains(&ts[0]) && [1, 2, 4, 8, 16].contains(&ts[1]) {
                    p.time_sig = ts;
                    r.meta_changed = true;
                }
            }
            if let Some(k) = m.key {
                p.key = k.rem_euclid(12);
                r.meta_changed = true;
            }
            if let Some(s) = &m.scale {
                if theory::scale_by_id(s).id == s.as_str() {
                    p.scale = s.clone();
                    r.meta_changed = true;
                }
            }
            if let Some(l) = &m.loop_ {
                p.loop_ = l.clone();
                r.meta_changed = true;
            }
        }
        r
    }
}

/// 比较修改前后的工程，生成最小变更集（新增 / 整轨替换 / 删除 / 元信息）
pub fn diff_projects(before: &Project, after: &Project) -> ProjectChanges {
    let mut ch = ProjectChanges::default();
    let meta = MetaChanges {
        name: if before.name != after.name { Some(after.name.clone()) } else { None },
        bpm: if (before.bpm - after.bpm).abs() > 1e-9 { Some(after.bpm) } else { None },
        time_sig: if before.time_sig != after.time_sig { Some(after.time_sig) } else { None },
        key: if before.key != after.key { Some(after.key) } else { None },
        scale: if before.scale != after.scale { Some(after.scale.clone()) } else { None },
        loop_: if before.loop_ != after.loop_ { Some(after.loop_.clone()) } else { None },
    };
    if meta != MetaChanges::default() {
        ch.meta = Some(meta);
    }
    for t in &after.tracks {
        match before.track(&t.id) {
            Some(b) if b == t => {}
            Some(_) => ch.replace_tracks.push(t.clone()),
            None => ch.add_tracks.push(t.clone()),
        }
    }
    for b in &before.tracks {
        if after.track(&b.id).is_none() {
            ch.remove_track_ids.push(b.id.clone());
        }
    }
    ch
}

/// 把若干绝对 tick 音符放入一条新轨道的片段中（供作曲 / 和声模块使用）
pub fn track_from_abs_notes(inst: &str, name: &str, notes: Vec<(i64, i64, i64, i64)>) -> Track {
    let mut tr = Track::new(inst, name, "");
    tr.color.clear();
    let mut notes = notes;
    notes.sort();
    if notes.is_empty() {
        return tr;
    }
    let first = notes[0].0;
    let last_end = notes.iter().map(|n| n.0 + n.1).max().unwrap_or(0);
    let mut clip = Clip::new(first.max(0), (last_end - first).max(1));
    clip.name = name.to_string();
    for (s, l, p, v) in notes {
        let s = s - clip.start;
        let l = l.max(1).min(clip.len - s).max(1);
        clip.notes.push(Note::new(p, s, l, v));
    }
    tr.clips.push(clip);
    tr
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_project() -> Project {
        let mut p = Project::new("雨后城市");
        p.bpm = 100.0;
        let mut tr = Track::new("piano", "钢琴", "#ff6b6b");
        tr.id = "piano".into();
        let mut c = Clip::new(0, 1920);
        c.notes.push(Note::new(60, 0, 480, 100));
        c.notes.push(Note::new(64, 480, 960, 90));
        tr.clips.push(c);
        p.tracks.push(tr);
        let mut d = Track::new("drums", "鼓", "#ff9f43");
        d.id = "drums".into();
        let mut dc = Clip::new(0, 1920);
        dc.notes.push(Note::new(36, 0, 120, 110));
        dc.notes.push(Note::new(38, 960, 120, 100));
        d.clips.push(dc);
        p.tracks.push(d);
        p
    }

    #[test]
    fn project_to_score_and_back() {
        let p = demo_project();
        let s = project_to_score(&p);
        assert_eq!(s.bpm, 100.0);
        assert_eq!(s.duration, 4.0, "one bar of 4/4 = 4 beats");
        assert_eq!(s.tracks.len(), 2);
        assert_eq!(s.tracks[0].events[1].start, 1.0);
        assert_eq!(s.tracks[0].events[1].duration, 2.0);
        assert!((s.tracks[0].events[1].velocity - 90.0 / 127.0).abs() < 1e-9);
        assert!(s.tracks[1].is_drum);
        assert_eq!(s.tracks[1].events[0].drum.as_deref(), Some("kick"));
        assert_eq!(s.tracks[1].events[1].drum.as_deref(), Some("snare"));
        crate::validate::validate_score(&s).unwrap();
        let p2 = score_to_project(&s, Some(&p));
        assert_eq!(p2.name, "雨后城市");
        assert_eq!(p2.bpm, 100.0);
        assert_eq!(p2.tracks.len(), 2);
        assert_eq!(p2.tracks[0].clips[0].notes.len(), 2);
        assert_eq!(p2.tracks[0].clips[0].notes[1].p, 64);
        assert_eq!(p2.tracks[0].clips[0].notes[1].s, 480);
        assert_eq!(p2.tracks[1].clips[0].notes[1].p, 38);
    }

    #[test]
    fn drum_pitch_selection() {
        let st: ScoreTrack = serde_json::from_value(serde_json::json!({
            "id":"d","instrument_id":"drums","is_drum":true,
            "events":[
                {"id":"a","start":0,"duration":0.25,"pitch":36,"drum":"kick"},
                {"id":"b","start":0.5,"duration":0.25,"pitch":38,"drum":"snare"},
                {"id":"c","start":1,"duration":0.25,"pitch":46,"drum":"hat"},
                {"id":"d","start":1,"duration":0.25,"pitch":60,"drum":"tom"},
                {"id":"e","start":2,"duration":0.25,"pitch":39,"drum":"unknown_percussion"}]})).unwrap();
        let tr = score_track_to_track(&st, 120.0, Timebase::Musical, [4, 4]);
        let ps: Vec<i64> = tr.clips[0].notes.iter().map(|n| n.p).collect();
        assert_eq!(ps, vec![36, 38, 45, 46, 39], "explicit GM keys kept, out-of-range falls back to class default (same-start events sorted by pitch)");
    }

    #[test]
    fn merge_and_changes() {
        let mut p = demo_project();
        let s: Score = serde_json::from_value(serde_json::json!({
            "schema_version":3,"title":"x","bpm":100,"duration":4,
            "tracks":[{"id":"piano","name":"钢琴 II","instrument_id":"epiano","is_drum":false,
                        "events":[{"id":"q1","start":0,"duration":1,"pitch":62,"velocity":0.8}]},
                      {"id":"strings","name":"弦乐","instrument_id":"strings","is_drum":false,
                        "events":[{"id":"s1","start":0,"duration":4,"pitch":55,"velocity":0.6}]}]})).unwrap();
        assert_eq!(merge_score_tracks(&mut p, &s), 2);
        assert_eq!(p.tracks.len(), 3);
        assert_eq!(p.tracks[0].inst, "epiano");
        assert_eq!(p.tracks[0].color, "#ff6b6b", "existing colour preserved on replace");
        assert_eq!(p.tracks[2].inst, "strings");

        let mut q = demo_project();
        let mut new = Track::new("bass", "贝斯", "#ff6b6b");
        new.id = "piano".into();
        let ch = ProjectChanges {
            meta: Some(MetaChanges { bpm: Some(128.0), key: Some(3), scale: Some("minor".into()), ..Default::default() }),
            add_tracks: vec![new, Track::new("pad", "铺底", "")],
            replace_tracks: vec![{ let mut t = Track::new("drums", "鼓 II", ""); t.id = "drums".into(); t }],
            remove_track_ids: vec!["nope".into()],
            update_track_meta: vec![],
        };
        let r = ch.apply(&mut q);
        assert_eq!(r.replaced, vec!["drums"]);
        assert_eq!(r.added.len(), 2);
        assert_ne!(r.added[0], "piano", "id collision resolved");
        assert_eq!(q.bpm, 128.0);
        assert_eq!(q.key, 3);
        assert_eq!(q.scale, "minor");
        assert_eq!(q.tracks.len(), 4);
        assert_eq!(q.tracks[2].name, "贝斯");
        assert_eq!(q.tracks[1].name, "鼓 II");
        assert_eq!(q.tracks[1].color, "#ff9f43");
        assert_ne!(q.tracks[3].color, q.tracks[2].color);
        assert_eq!(r.missing, vec!["nope"]);
        let mut dup = Track::new("bass", "贝斯", "");
        ProjectChanges { add_tracks: vec![dup.clone()], ..Default::default() }.apply(&mut q);
        dup.name = "贝斯".into();
        assert_eq!(q.tracks[4].name, "贝斯 2");
    }

    #[test]
    fn abs_notes_to_track() {
        let tr = track_from_abs_notes("bass", "贝斯", vec![(960, 480, 40, 90), (0, 480, 36, 100)]);
        assert_eq!(tr.clips[0].start, 0);
        assert_eq!(tr.clips[0].len, 1440);
        assert_eq!(tr.clips[0].notes[0].p, 36);
        assert_eq!(tr.clips[0].notes[1].s, 960);
        assert!(tr.color.is_empty());
    }

    #[test]
    fn diff_roundtrips_through_apply() {
        let before = demo_project();
        let mut after = before.clone();
        after.bpm = 140.0;
        after.scale = "minor".into();
        after.tracks[0].clips[0].notes.push(Note::new(67, 960, 240, 80));
        after.tracks.remove(1);
        let extra = track_from_abs_notes("pad", "铺底", vec![(0, 1920, 55, 60)]);
        after.tracks.push(extra);
        let ch = diff_projects(&before, &after);
        assert_eq!(ch.replace_tracks.len(), 1);
        assert_eq!(ch.add_tracks.len(), 1);
        assert_eq!(ch.remove_track_ids, vec!["drums"]);
        let m = ch.meta.clone().unwrap();
        assert_eq!(m.bpm, Some(140.0));
        assert_eq!(m.scale.as_deref(), Some("minor"));
        assert!(m.name.is_none());
        let mut applied = before.clone();
        ch.apply(&mut applied);
        let ids: Vec<String> = applied.tracks.iter().map(|t| t.id.clone()).collect();
        let after_ids: Vec<String> = after.tracks.iter().map(|t| t.id.clone()).collect();
        assert_eq!(ids, after_ids);
        assert_eq!(applied.tracks[0], after.tracks[0]);
        assert_eq!(applied.bpm, 140.0);
        assert!(diff_projects(&before, &before).is_empty());
    }
}

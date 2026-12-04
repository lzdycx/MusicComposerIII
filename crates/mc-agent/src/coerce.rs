//! 模型参数的宽松化（tolerant coercion）。
//!
//! 大模型给出的 JSON 经常「意思对、类型不对」：`time_sig: 4`、`bars: "8"`、
//! `layers: "melody,bass"`、`track.id: 1`、`pitch: "C4"`、对象被塞进字符串，或者
//! 多写几个 Schema 里没有的字段。严格反序列化会直接拒绝，模型往往因此放弃写入
//! ——现象就是「模型没有把任何修改写进工程」。
//!
//! 这里在反序列化之前做一次「能看懂就修正」：
//! * 数字 / 数字字符串互转（`"8"`、`8.0`、`"80"`）；
//! * 列表：`"melody,bass"`、`["melody", "bass"]`、`[1, 2]` → `["1", "2"]`；
//! * 音高：`"C4"` / `"F#3"` / `60` / `"60"` → MIDI 音号；
//! * 结构体：只保留 Schema 认识的字段（丢掉 `color`、`notes` 之类的多余键）；
//! * 对象 / 数组被序列化成字符串时先解回来。
//!
//! 这些修正只放宽「表达方式」，不放宽乐理与资源限制：真正的校验仍然由
//! `validate_score` / `validate_project` 负责。

use serde_json::{json, Map, Value};

/// 模型有时把对象 / 数组塞进字符串（`"{\"bars\":8}"`），先尝试解回来
pub fn unwrap_json(v: &Value) -> Value {
    if let Value::String(s) = v {
        let t = s.trim();
        let looks_json = (t.starts_with('{') && t.ends_with('}')) || (t.starts_with('[') && t.ends_with(']'));
        if looks_json {
            if let Ok(parsed) = serde_json::from_str::<Value>(t) {
                return parsed;
            }
        }
    }
    v.clone()
}

fn as_object(v: &Value) -> Option<Map<String, Value>> {
    match unwrap_json(v) {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

fn as_array(v: &Value) -> Option<Vec<Value>> {
    match unwrap_json(v) {
        Value::Array(a) => Some(a),
        Value::Object(_) => None,
        other => Some(vec![other]),
    }
}

fn num(v: &Value) -> Option<f64> {
    match unwrap_json(v) {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().trim_end_matches('%').parse::<f64>().ok(),
        Value::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn uint(v: &Value) -> Option<u64> {
    num(v).filter(|n| n.is_finite() && *n >= 0.0).map(|n| n.round() as u64)
}

fn text(v: &Value) -> Option<String> {
    match unwrap_json(v) {
        Value::String(s) => {
            let t = s.trim().to_string();
            if t.is_empty() { None } else { Some(t) }
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn boolish(v: &Value) -> Option<bool> {
    match unwrap_json(v) {
        Value::Bool(b) => Some(b),
        Value::Number(n) => Some(n.as_f64().unwrap_or(0.0) != 0.0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" | "是" => Some(true),
            "false" | "0" | "no" | "off" | "否" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// 字符串列表：数组里的数字转成字符串；单个字符串按 `,` `;` `/` `、` 空格拆开
pub fn string_list(v: &Value) -> Option<Vec<String>> {
    match unwrap_json(v) {
        Value::Array(items) => Some(items.iter().filter_map(text).collect()),
        Value::String(s) => {
            let parts: Vec<String> = s
                .split(|c: char| c == ',' || c == ';' || c == '、' || c == '/' || c.is_whitespace())
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect();
            Some(parts)
        }
        Value::Number(n) => Some(vec![n.to_string()]),
        _ => None,
    }
}

/// 音名 → MIDI（C4 = 60；也接受 60 / "60" / "C#4" / "Db3"）
pub fn pitch(v: &Value) -> Option<f64> {
    if let Some(n) = num(v) {
        return Some(n);
    }
    let s = text(v)?;
    let s = s.trim();
    let mut chars = s.chars().peekable();
    let letter = chars.next()?.to_ascii_uppercase();
    let base = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let mut accidental = 0;
    if let Some(&c) = chars.peek() {
        if c == '#' || c == '♯' {
            accidental = 1;
            chars.next();
        } else if c == 'b' || c == '♭' {
            accidental = -1;
            chars.next();
        }
    }
    let rest: String = chars.collect();
    let octave: f64 = rest.trim().parse().ok()?;
    Some((octave + 1.0) * 12.0 + (base + accidental) as f64)
}

/// 调名 → 0..11（C / C# / Db / 3 / "3"）
pub fn key(v: &Value) -> Option<i64> {
    if let Some(n) = num(v) {
        return Some(((n.round() as i64) % 12 + 12) % 12);
    }
    let s = text(v)?;
    match s.trim().to_ascii_uppercase().as_str() {
        "C" | "C大调" => Some(0),
        "C#" | "DB" => Some(1),
        "D" => Some(2),
        "D#" | "EB" => Some(3),
        "E" => Some(4),
        "F" => Some(5),
        "F#" | "GB" => Some(6),
        "G" => Some(7),
        "G#" | "AB" => Some(8),
        "A" => Some(9),
        "A#" | "BB" => Some(10),
        "B" => Some(11),
        _ => pitch(&json!(s)).map(|p| ((p.round() as i64) % 12 + 12) % 12),
    }
}

/// 拍号：4 / "4" / "4/4" / "3/4" / [3, 4] → [分子, 分母]
pub fn time_sig(v: &Value) -> Option<[u8; 2]> {
    match unwrap_json(v) {
        Value::Array(items) => {
            let n = items.first().and_then(num)?;
            let d = items.get(1).and_then(num).unwrap_or(4.0);
            Some([n.round().clamp(1.0, 16.0) as u8, d.round().clamp(1.0, 16.0) as u8])
        }
        Value::String(s) => {
            let parts: Vec<&str> = s.split(['/', '比', '：', ':']).collect();
            let n = parts.first()?.trim().parse::<f64>().ok()?;
            let d = parts.get(1).and_then(|p| p.trim().parse::<f64>().ok()).unwrap_or(4.0);
            Some([n.round().clamp(1.0, 16.0) as u8, d.round().clamp(1.0, 16.0) as u8])
        }
        other => {
            let n = num(&other)?;
            Some([n.round().clamp(1.0, 16.0) as u8, 4])
        }
    }
}

fn energy(v: &Value) -> Option<String> {
    let s = text(v)?.to_ascii_lowercase();
    let mapped = match s.as_str() {
        "gentle" | "soft" | "calm" | "温和" | "柔和" | "轻柔" => "gentle",
        "balanced" | "medium" | "mid" | "平衡" | "中等" | "适中" => "balanced",
        "intense" | "strong" | "energetic" | "强烈" | "激烈" | "有力量" => "intense",
        "auto" | "自动" => "",
        _ => return Some(s),
    };
    Some(mapped.to_string())
}

/// Event：只保留 Schema 字段并把常见类型错误修正
pub fn event(raw: &Value) -> Value {
    let Some(m) = as_object(raw) else { return raw.clone() };
    let mut o = Map::new();
    let id = m.get("id").and_then(text).unwrap_or_else(|| mc_core::model::new_id());
    o.insert("id".into(), json!(id));
    if let Some(v) = m.get("start").and_then(num) { o.insert("start".into(), json!(v)); }
    if let Some(v) = m.get("duration").and_then(num) { o.insert("duration".into(), json!(v)); }
    if let Some(v) = m.get("pitch").and_then(pitch) { o.insert("pitch".into(), json!(v)); }
    if let Some(v) = m.get("velocity").and_then(num) { o.insert("velocity".into(), json!(v)); }
    if let Some(v) = m.get("pan").and_then(num) { o.insert("pan".into(), json!(v)); }
    if let Some(v) = m.get("drum").and_then(text) {
        let low = v.to_ascii_lowercase();
        let mapped = match low.as_str() {
            "kick" | "底鼓" | "大鼓" => Some("kick"),
            "snare" | "军鼓" => Some("snare"),
            "hat" | "hihat" | "hi-hat" | "踩镲" | "闭镲" | "开镲" => Some("hat"),
            "tom" | "通鼓" | "嗵鼓" => Some("tom"),
            "cymbal" | "crash" | "ride" | "镲" | "吊镲" | "叮叮镲" => Some("cymbal"),
            "unknown_percussion" | "perc" | "打击乐" => Some("unknown_percussion"),
            _ => Some(low.as_str()),
        };
        if let Some(d) = mapped {
            o.insert("drum".into(), json!(d));
        }
    }
    if let Some(v) = m.get("drum").and_then(num) {
        // 少数模型会把 GM 键位当 drum 传：转成类别
        let cls = mc_core::theory::drum_class_of(v.round() as i64).id();
        o.insert("drum".into(), json!(cls));
    }
    Value::Object(o)
}

/// ScoreTrack：丢掉多余字段，修正 id / pitch / 事件的常见类型错误
pub fn score_track(raw: &Value) -> Value {
    let Some(m) = as_object(raw) else { return raw.clone() };
    let mut o = Map::new();
    let id = m
        .get("id")
        .or_else(|| m.get("track_id"))
        .and_then(text)
        .unwrap_or_else(|| mc_core::model::new_id());
    o.insert("id".into(), json!(id));
    if let Some(v) = m.get("name").and_then(text) { o.insert("name".into(), json!(v)); }
    if let Some(v) = m.get("synth").and_then(text) { o.insert("synth".into(), json!(v)); }
    let inst = m.get("instrument_id").or_else(|| m.get("instrument")).or_else(|| m.get("inst")).and_then(text);
    if let Some(v) = inst { o.insert("instrument_id".into(), json!(v)); }
    if let Some(v) = m.get("is_drum").and_then(boolish) { o.insert("is_drum".into(), json!(v)); }
    if let Some(v) = m.get("gain").and_then(num) { o.insert("gain".into(), json!(v)); }
    if let Some(v) = m.get("pan").and_then(num) { o.insert("pan".into(), json!(v)); }
    if let Some(v) = m.get("mute").and_then(boolish) { o.insert("mute".into(), json!(v)); }
    if let Some(v) = m.get("solo").and_then(boolish) { o.insert("solo".into(), json!(v)); }
    if let Some(arr) = m.get("events").and_then(as_array) {
        o.insert("events".into(), Value::Array(arr.iter().map(event).collect()));
    }
    Value::Object(o)
}

/// Score（v3）：修正顶层类型 + 逐轨清理
pub fn score(raw: &Value) -> Value {
    let Some(m) = as_object(raw) else { return raw.clone() };
    let mut o = Map::new();
    if let Some(v) = m.get("schema_version").and_then(uint) { o.insert("schema_version".into(), json!(v)); }
    if let Some(v) = m.get("title").and_then(text) { o.insert("title".into(), json!(v)); }
    for k in ["timebase", "origin", "review_status"] {
        if let Some(v) = m.get(k).and_then(text) { o.insert(k.into(), json!(v)); }
    }
    for k in ["bpm", "duration", "source_offset_seconds"] {
        if let Some(v) = m.get(k).and_then(num) { o.insert(k.into(), json!(v)); }
    }
    if let Some(v) = m.get("seed").and_then(uint) { o.insert("seed".into(), json!(v)); }
    let tracks: Vec<Value> = m
        .get("tracks")
        .and_then(as_array)
        .map(|a| a.iter().map(score_track).collect())
        .unwrap_or_default();
    o.insert("tracks".into(), Value::Array(tracks));
    Value::Object(o)
}

/// 把模型写在 spec 顶层的字段并进 spec（`{"bars":8,"style":"jazz"}` 这种写法很常见）
pub fn compose_spec(raw: &Value, extra: Option<&Value>) -> Value {
    let mut m = as_object(raw).unwrap_or_default();
    if let Some(Value::Object(top)) = extra.map(unwrap_json) {
        for (k, v) in top {
            if m.contains_key(&k) {
                continue;
            }
            m.insert(k, v);
        }
    }
    for k in ["bpm", "seconds", "swing"] {
        if let Some(v) = m.get(k).and_then(num) {
            m.insert(k.into(), json!(v));
        }
    }
    for k in ["bars", "seed"] {
        if let Some(v) = m.get(k).and_then(uint) {
            m.insert(k.into(), json!(v));
        }
    }
    if let Some(v) = m.get("key").and_then(key) {
        m.insert("key".into(), json!(v));
    }
    if let Some(v) = m.get("time_sig").or_else(|| m.get("timesig")).or_else(|| m.get("time_signature")).and_then(time_sig) {
        m.insert("time_sig".into(), json!(v));
    }
    for k in ["layers", "add_layers", "skip_layers"] {
        if let Some(v) = m.get(k).and_then(string_list) {
            m.insert(k.into(), json!(v));
        }
    }
    for k in ["energy", "mood"] {
        if let Some(v) = m.get(k).and_then(energy) {
            m.insert(k.into(), json!(v));
        }
    }
    if let Some(inst) = m.get("instruments").cloned() {
        match unwrap_json(&inst) {
            Value::Object(_) => {}
            Value::String(s) => {
                m.insert("instruments".into(), json!({"melody": s, "chords": s}));
            }
            _ => {}
        }
    }
    for k in ["style", "substyle", "structure", "drum_pattern", "comping", "bass_style", "title", "brief", "scale"] {
        if let Some(v) = m.get(k).and_then(text) {
            m.insert(k.into(), json!(v));
        }
    }
    Value::Object(m)
}

/// PolishRequest：track_ids / operations[].tracks 允许数字；数值字段允许字符串
pub fn polish_request(params: &Value) -> Value {
    let Some(m) = as_object(params) else { return params.clone() };
    let mut o = m.clone();
    if let Some(v) = m.get("track_ids").and_then(string_list) {
        o.insert("track_ids".into(), json!(v));
    }
    if let Some(v) = m.get("preset").and_then(text) {
        o.insert("preset".into(), json!(v));
    }
    if let Some(v) = m.get("seed").and_then(uint) {
        o.insert("seed".into(), json!(v));
    }
    if let Some(ops) = m.get("operations").and_then(as_array) {
        let cleaned: Vec<Value> = ops
            .iter()
            .map(|op| {
                let Some(om) = as_object(op) else { return op.clone() };
                let mut x = Map::new();
                if let Some(v) = om.get("op").and_then(text) { x.insert("op".into(), json!(v)); }
                if let Some(v) = om.get("tracks").and_then(string_list) { x.insert("tracks".into(), json!(v)); }
                for k in ["amount", "semitones"] {
                    if let Some(v) = om.get(k).and_then(num) { x.insert(k.into(), json!(v)); }
                }
                if let Some(v) = om.get("bars").and_then(uint) { x.insert("bars".into(), json!(v)); }
                for k in ["instrument", "style", "direction", "name"] {
                    if let Some(v) = om.get(k).and_then(text) { x.insert(k.into(), json!(v)); }
                }
                Value::Object(x)
            })
            .collect();
        o.insert("operations".into(), Value::Array(cleaned));
    }
    Value::Object(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_and_key_forms() {
        assert_eq!(pitch(&json!("C4")), Some(60.0));
        assert_eq!(pitch(&json!("F#3")), Some(54.0));
        assert_eq!(pitch(&json!("60")), Some(60.0));
        assert_eq!(key(&json!("C#")), Some(1));
        assert_eq!(key(&json!(3)), Some(3));
        assert_eq!(time_sig(&json!(4)), Some([4, 4]));
        assert_eq!(time_sig(&json!("3/4")), Some([3, 4]));
    }

    #[test]
    fn compose_spec_tolerates_model_shapes() {
        let raw = json!({
            "bars": "8", "bpm": "80", "time_sig": 4, "key": "C",
            "layers": "melody, chords bass", "energy": "温和", "instruments": "piano"
        });
        let spec = compose_spec(&raw, Some(&json!({"style": "jazz"})));
        assert_eq!(spec["bars"], 8);
        assert_eq!(spec["bpm"], 80.0);
        assert_eq!(spec["time_sig"], json!([4, 4]));
        assert_eq!(spec["key"], 0);
        assert_eq!(spec["style"], "jazz");
        assert_eq!(spec["energy"], "gentle");
        assert_eq!(spec["layers"], json!(["melody", "chords", "bass"]));
        assert_eq!(spec["instruments"]["melody"], "piano");
    }

    #[test]
    fn score_track_drops_unknown_fields_and_coerces() {
        let raw = json!({
            "id": 7, "name": "主旋律", "color": "#fff", "instrument": "lead",
            "gain": "0.8", "is_drum": "false",
            "events": [{"id": 1, "start": "0", "duration": "1.5", "pitch": "C4", "velocity": "0.9", "extra": 1}]
        });
        let st = score_track(&raw);
        assert_eq!(st["id"], "7");
        assert_eq!(st["instrument_id"], "lead");
        assert!(st.get("color").is_none());
        assert_eq!(st["gain"], 0.8);
        assert_eq!(st["is_drum"], false);
        assert_eq!(st["events"][0]["id"], "1");
        assert_eq!(st["events"][0]["pitch"], 60.0);
        assert!(st["events"][0].get("extra").is_none());
    }

    #[test]
    fn stringified_json_is_unwrapped() {
        let raw = json!("{\"schema_version\":3,\"duration\":8,\"tracks\":[]}");
        let s = score(&raw);
        assert_eq!(s["schema_version"], 3);
        assert_eq!(s["duration"], 8.0);
    }
}

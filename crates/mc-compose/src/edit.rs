//! 指定音轨编辑：把对某条轨道的自然语言要求解析为润色操作序列并执行。
//!
//! 这是「指定音轨编辑」的本地（无大模型）路径：识别乐器、移调、八度、力度、织体、
//! 节奏密度、加鼓 / 低音 / 铺底、变奏重写等意图；无法识别时返回支持的操作清单，
//! 由调用方交给大模型路径（`music_put_track` 直接写谱）。

use mc_core::convert::ProjectChanges;
use mc_core::model::{Project, Track};
use mc_core::theory;
use serde::{Deserialize, Serialize};

use crate::polish::{is_polish_op, polish, PolishOp, PolishRequest};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EditRequest {
    pub track_id: String,
    pub instruction: String,
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EditOutcome {
    pub changes: ProjectChanges,
    pub log: Vec<String>,
    /// 识别出的操作序列（可展示给用户确认）
    pub operations: Vec<PolishOp>,
    pub project: Project,
}

/// 乐器关键词 → 乐器 id
const INSTRUMENT_WORDS: &[(&str, &[&str])] = &[
    ("piano", &["钢琴", "piano", "琴"]),
    ("epiano", &["电钢琴", "epiano", "e-piano", "rhodes"]),
    ("organ", &["风琴", "organ"]),
    ("musicbox", &["音乐盒", "八音盒", "music box", "musicbox"]),
    ("strings", &["弦乐", "小提琴", "strings", "violin", "弦乐组"]),
    ("pad", &["铺底", "合成铺底", "pad", "氛围垫"]),
    ("bass", &["指弹贝斯", "原声贝斯", "fingered bass", "贝斯"]),
    ("synthbass", &["合成贝斯", "synth bass", "synthbass"]),
    ("lead", &["锯齿", "主音", "lead", "锯齿主音"]),
    ("square", &["方波", "square", "8bit", "8-bit"]),
    ("flute", &["长笛", "笛", "flute"]),
    ("guitar", &["吉他", "尼龙", "guitar"]),
    ("pluck", &["拨弦", "pluck", "合成拨弦"]),
    ("drums", &["标准鼓", "鼓组", "原声鼓", "drums"]),
    ("drums808", &["808", "电子鼓", "808鼓"]),
];

const STYLE_WORDS: &[(&str, &[&str])] = &[
    ("pop", &["流行", "pop"]),
    ("rock", &["摇滚", "rock"]),
    ("jazz", &["爵士", "jazz"]),
    ("hiphop", &["嘻哈", "hip", "boombap"]),
    ("trap", &["trap", "陷阱"]),
    ("edm", &["电子", "edm", "舞曲", "四踩"]),
    ("lofi", &["lofi", "lo-fi", "低保真"]),
    ("funk", &["放克", "funk"]),
    ("reggae", &["雷鬼", "reggae"]),
    ("latin", &["拉丁", "latin", "波萨", "bossa"]),
    ("blues", &["蓝调", "布鲁斯", "blues", "shuffle", "摇摆"]),
    ("folk", &["民谣", "folk"]),
    ("ballad", &["抒情", "ballad"]),
    ("epic", &["史诗", "epic"]),
    ("house", &["浩室", "house"]),
    ("dnb", &["drum and bass", "dnb", "鼓打贝斯"]),
];

const DRUM_PATTERN_WORDS: &[(&str, &[&str])] = &[
    ("four_on_floor", &["四踩", "four on the floor", "four-on-floor"]),
    ("rock_beat", &["摇滚鼓", "rock beat"]),
    ("pop_beat", &["流行鼓", "pop beat"]),
    ("hiphop_boombap", &["boombap", "boom bap", "boom-bap"]),
    ("trap", &["trap鼓", "trap 鼓", "陷阱鼓"]),
    ("jazz_ride", &["爵士鼓", "ride", "叮叮"]),
    ("bossa", &["波萨", "bossa"]),
    ("funk", &["放克鼓", "funk鼓"]),
    ("half_time", &["半拍", "half time", "half-time"]),
    ("epic", &["史诗鼓", "epic鼓", "大鼓"]),
    ("lofi", &["lofi鼓", "lo-fi鼓"]),
    ("dnb", &["dnb鼓", "drum and bass"]),
    ("double_kick", &["双踩", "double kick"]),
    ("eight_bit", &["8bit鼓", "芯片鼓"]),
];

const COMPING_WORDS: &[(&str, &[&str])] = &[
    ("alberti", &["阿尔贝蒂", "alberti"]),
    ("arpeggio_8", &["八分琶音", "琶音伴奏"]),
    ("arpeggio_16", &["十六分琶音"]),
    ("offbeat_pluck", &["反拍", "offbeat", "ska"]),
    ("om_pah", &["蓬恰", "om pah", "oom-pah", "进行曲"]),
    ("stride", &["跨步", "stride"]),
    ("montuno", &["蒙特诺", "montuno"]),
    ("sustain_pad", &["持续和弦", "长和弦", "铺满"]),
    ("broken", &["分解和弦", "抒情伴奏"]),
    ("riff", &["riff", "强力和弦", "power chord"]),
    ("comp_sync", &["切分伴奏", "爵士伴奏", "comping"]),
    ("fingerpick", &["指弹", "fingerpick", "fingerpicking", "分解弹拨"]),
    ("shuffle", &["shuffle", "摇摆律动"]),
    ("block", &["柱式", "block", "长音和弦"]),
    ("eighths", &["八分律动", "八分", "eighths"]),
];

fn has(text: &str, words: &[&str]) -> bool {
    let lower = text.to_lowercase();
    words.iter().any(|w| lower.contains(&w.to_lowercase()))
}

fn first_number(text: &str) -> Option<i64> {
    let mut digits = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse().ok()
}

/// 解析对一条轨道的指令为操作序列；一条都识别不出时返回 `None`
pub fn parse_instruction(instruction: &str, track: &Track, project: &Project) -> Option<Vec<PolishOp>> {
    let text = instruction.trim();
    if text.is_empty() {
        return None;
    }
    let lower = text.to_lowercase();
    let tid = track.id.clone();
    let op = |name: &str| PolishOp { op: name.to_string(), tracks: vec![tid.clone()], ..Default::default() };
    let mut ops: Vec<PolishOp> = Vec::new();
    let is_drum = track.is_drum();
    let style = STYLE_WORDS.iter().find(|(_, w)| has(text, w)).map(|(id, _)| id.to_string());

    // 乐器：只在出现明确的更换动词时才改音色（避免把“加铺底”当成换乐器）
    if has(text, &["换成", "改为", "改用", "改成", "换一下", "音色", "乐器", "instrument", "sound"]) {
        if let Some((inst, _)) = INSTRUMENT_WORDS.iter().find(|(_, w)| has(text, w)) {
            let drum_switch = theory::instrument(inst).map(|i| i.drums).unwrap_or(false) != is_drum;
            if !drum_switch && *inst != track.inst {
                ops.push(PolishOp { op: "instrument".into(), instrument: Some(inst.to_string()), tracks: vec![tid.clone()], ..Default::default() });
            }
        }
    }
    // 移调 / 八度 / 音区
    if has(text, &["升八度", "高八度", "octave up", "上移八度"]) {
        ops.push(PolishOp { semitones: Some(12), ..op("transpose") });
    } else if has(text, &["降八度", "低八度", "octave down", "下移八度"]) {
        ops.push(PolishOp { semitones: Some(-12), ..op("transpose") });
    } else if has(text, &["移调", "升", "降", "transpose", "semitone", "半音", "全音"]) {
        let n = first_number(text).unwrap_or(2);
        let n = if has(text, &["全音"]) { n * 2 } else { n };
        let sign = if has(text, &["降", "下移", "低", "down", "flat", "-"]) { -1 } else { 1 };
        ops.push(PolishOp { semitones: Some(sign * n), ..op("transpose") });
    } else if has(text, &["高一点", "更高", "音区高", "高一些"]) {
        ops.push(PolishOp { semitones: Some(3), ..op("transpose") });
    } else if has(text, &["低一点", "更低", "音区低", "低一些"]) {
        ops.push(PolishOp { semitones: Some(-3), ..op("transpose") });
    }
    if has(text, &["八度叠加", "加八度", "叠八度", "double octave", "加一个八度"]) {
        ops.push(PolishOp { direction: Some(if has(text, &["低八度", "下方"]) { "down".into() } else { "up".into() }), ..op("octave_double") });
    }
    if has(text, &["加厚", "三度", "六度", "平行", "thicken", "harmonize in thirds"]) && !has(text, &["配和声", "和声伴奏"]) {
        ops.push(op("thicken"));
    }
    // 力度 / 时值 / 节奏
    if has(text, &["人性化", "humanize", "自然一点", "松动"]) {
        ops.push(PolishOp { amount: Some(0.4), ..op("humanize") });
    }
    if has(text, &["量化", "quantize", "对齐网格", "对齐拍子"]) {
        ops.push(op("quantize"));
    }
    if has(text, &["连奏", "legato", "更连贯"]) {
        ops.push(op("legato"));
    }
    if has(text, &["断奏", "staccato", "更短", "跳跃"]) {
        ops.push(PolishOp { amount: Some(0.5), ..op("staccato") });
    }
    if has(text, &["更密", "加密", "加花", "经过音", "填满", "denser", "fill"]) {
        ops.push(PolishOp { amount: Some(0.7), ..op("densify") });
    }
    if has(text, &["更稀", "稀疏", "简化", "删减", "留白", "sparser", "simpler", "简单"]) {
        ops.push(PolishOp { amount: Some(0.5), ..op("thin") });
    }
    if has(text, &["更轻", "轻一点", "柔和", "softer", "轻柔"]) {
        ops.push(PolishOp { amount: Some(-0.35), ..op("velocity") });
    }
    if has(text, &["更重", "重一点", "有力", "强一点", "louder", "更有冲击"]) {
        ops.push(PolishOp { amount: Some(0.35), ..op("velocity") });
    }
    if has(text, &["摇摆", "swing", "groove", "律动"]) && !is_drum {
        ops.push(PolishOp { amount: Some(0.15), ..op("swing") });
    }
    if has(text, &["琶音", "arpeggio", "分解"]) && !is_drum {
        let rate = if has(text, &["十六分", "16"]) { 16 } else { 8 };
        ops.push(PolishOp { amount: Some(if rate == 16 { 0.8 } else { 0.3 }), ..op("arpeggiate") });
    }
    if has(text, &["柱式", "合拢", "block", "同时响"]) && !is_drum {
        ops.push(op("chordify"));
    }
    // 混音
    if has(text, &["混响", "reverb", "空间感"]) {
        ops.push(PolishOp { amount: Some(0.4), ..op("reverb") });
    }
    if let Some(_) = text.find("声像").or_else(|| lower.find("pan")) {
        let v = if has(text, &["左", "left"]) { -0.4 } else if has(text, &["右", "right"]) { 0.4 } else { 0.0 };
        ops.push(PolishOp { amount: Some(v), ..op("pan") });
    }
    if has(text, &["音量", "volume"]) {
        let v = if has(text, &["小", "低", "轻"]) { 0.45 } else { 0.8 };
        ops.push(PolishOp { amount: Some(v), ..op("volume") });
    }
    // 织体 / 角色
    if let Some((c, _)) = COMPING_WORDS.iter().find(|(_, w)| has(text, w)) {
        if is_drum {
            // 鼓轨：用风格重新生成
            let _ = c;
        } else {
            ops.push(PolishOp { style: Some(c.to_string()), ..op("regenerate") });
        }
    }
    if has(text, &["低音", "根音", "bass line", "bassline"]) && !is_drum && !has(text, &["加低音", "加贝斯", "添加低音", "add bass"]) {
        ops.push(PolishOp { style: style.clone(), ..op("to_bass") });
    }
    if has(text, &["改成旋律", "变奏", "重新写", "改写", "重写", "换一段", "rewrite", "vary", "variation", "另一个版本", "regenerate"]) {
        if is_drum {
            let pattern = DRUM_PATTERN_WORDS.iter().find(|(_, w)| has(text, w)).map(|(id, _)| id.to_string()).or_else(|| style.clone()).or_else(|| Some("pop_beat".into()));
            ops.push(PolishOp { style: pattern, ..op("regenerate") });
        } else {
            ops.push(PolishOp { style: style.clone(), ..op("regenerate") });
        }
    }
    if is_drum {
        if let Some((pat, _)) = DRUM_PATTERN_WORDS.iter().find(|(_, w)| has(text, w)) {
            ops.push(PolishOp { style: Some(pat.to_string()), ..op("regenerate") });
        } else if style.is_some() && has(text, &["换成", "换", "风格", "节奏"]) {
            ops.push(PolishOp { style: style.clone(), ..op("regenerate") });
        }
    }
    // 新增层（这些不作用于目标轨本身）
    if has(text, &["加鼓", "添加鼓", "来点鼓", "带上鼓", "add drums", "加个鼓"]) {
        ops.push(PolishOp { style: DRUM_PATTERN_WORDS.iter().find(|(_, w)| has(text, w)).map(|(id, _)| id.to_string()).or(style.clone()), ..PolishOp::default() });
        ops.last_mut().unwrap().op = "add_drums".into();
    }
    if has(text, &["加低音", "添加低音", "加贝斯", "add bass"]) {
        ops.push(PolishOp { style: style.clone(), ..PolishOp::default() });
        ops.last_mut().unwrap().op = "add_bass".into();
    }
    if (has(text, &["铺底", "pad", "弦乐"]) || has(text, &["加弦乐"])) && has(text, &["加", "添加", "来点", "带", "add"]) && !has(text, &["换成", "改为", "改用"]) {
        ops.push(PolishOp { instrument: Some(if has(text, &["弦乐"]) { "strings".into() } else { "pad".into() }), ..PolishOp::default() });
        ops.last_mut().unwrap().op = "add_pad".into();
    }
    if has(text, &["琶音", "arp"]) && has(text, &["加", "添加", "来点", "add"]) && !has(text, &["分解"]) {
        ops.push(PolishOp { ..PolishOp::default() });
        ops.last_mut().unwrap().op = "add_arp".into();
    }
    if has(text, &["对位", "副旋律", "counter"]) && has(text, &["加", "添加", "来点", "add"]) {
        ops.push(PolishOp { ..PolishOp::default() });
        ops.last_mut().unwrap().op = "add_counter".into();
    }
    if has(text, &["配和声", "和声伴奏", "加和弦伴奏", "harmonize"]) {
        ops.push(PolishOp { ..PolishOp::default() });
        ops.last_mut().unwrap().op = "harmonize".into();
    }
    // 重命名：「改名为 X」或「叫 X」
    if let Some(pos) = text.find("改名").or_else(|| text.find("叫")) {
        let rest = text[pos..].trim_start_matches("改名为").trim_start_matches("改名为").trim_start_matches("叫").trim_start_matches("成").trim();
        let rest = rest.trim_matches(|c| c == '「' || c == '」' || c == '《' || c == '》' || c == '"' || c == '"' || c == ' ');
        if !rest.is_empty() && rest.len() <= 20 {
            ops.push(PolishOp { name: Some(rest.to_string()), tracks: vec![tid.clone()], ..PolishOp::default() });
            ops.last_mut().unwrap().op = "rename".into();
        }
    }
    let _ = project;
    if ops.is_empty() {
        None
    } else {
        Some(ops)
    }
}

/// 执行指定音轨编辑
pub fn edit_track(project: &Project, req: &EditRequest) -> Result<EditOutcome, String> {
    let Some(track) = project.track(&req.track_id) else {
        return Err(format!("轨道不存在：{}", req.track_id));
    };
    let Some(ops) = parse_instruction(&req.instruction, track, project) else {
        return Err(format!("无法从「{}」识别可执行的编辑；支持：换乐器、移调 / 升降八度、八度叠加、加厚、人性化、量化、连奏 / 断奏、加密 / 稀疏、更轻 / 更重、琶音 / 柱式、织体名、低音 / 旋律改写、鼓模板名、加鼓 / 低音 / 铺底 / 琶音 / 对位、配和声、混音、重命名", req.instruction));
    };
    let names: Vec<String> = ops.iter().map(|o| o.op.clone()).collect();
    for n in &names {
        if !is_polish_op(n) {
            return Err(format!("内部错误：未知操作 {n}"));
        }
    }
    let out = polish(project, &PolishRequest { operations: ops.clone(), seed: req.seed, ..Default::default() })?;
    let applied_any = out.log.iter().any(|l| !l.contains("跳过"));
    if !applied_any {
        return Err(format!("操作均未生效：{}", out.log.join("；")));
    }
    Ok(EditOutcome { changes: out.changes, log: out.log, operations: ops, project: out.project })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::{compose, ComposeSpec};

    fn project() -> Project {
        compose(&ComposeSpec { style: "pop".into(), bars: Some(16), seed: Some(11), ..Default::default() }).unwrap().0
    }

    #[test]
    fn parse_various_instructions() {
        let p = project();
        let melody = p.tracks.iter().find(|t| t.id == "mc3_melody").unwrap();
        let ops = parse_instruction("换成长笛，升八度，更轻一点", melody, &p).unwrap();
        let names: Vec<&str> = ops.iter().map(|o| o.op.as_str()).collect();
        assert_eq!(names, vec!["instrument", "transpose", "velocity"]);
        assert_eq!(ops[0].instrument.as_deref(), Some("flute"));
        assert_eq!(ops[1].semitones, Some(12));
        assert!(ops[2].amount.unwrap() < 0.0);
        let ops = parse_instruction("加厚三度并人性化", melody, &p).unwrap();
        assert_eq!(ops.len(), 2);
        assert!(parse_instruction("请把这条轨道变得更有故事感", melody, &p).is_none());
        let drums = p.tracks.iter().find(|t| t.id == "mc3_drums").unwrap();
        let ops = parse_instruction("鼓点换成 trap", drums, &p).unwrap();
        assert_eq!(ops[0].op, "regenerate");
        assert_eq!(ops[0].style.as_deref(), Some("trap"));
        let ops = parse_instruction("换成鼓组", melody, &p);
        assert!(ops.is_none(), "switching a pitched track to a drum kit is rejected at parse level");
        let ops = parse_instruction("加鼓加低音，再加点铺底", melody, &p).unwrap();
        let names: Vec<&str> = ops.iter().map(|o| o.op.as_str()).collect();
        assert_eq!(names, vec!["add_drums", "add_bass", "add_pad"]);
        let ops = parse_instruction("改名为「主题」", melody, &p).unwrap();
        assert_eq!(ops[0].op, "rename");
        assert_eq!(ops[0].name.as_deref(), Some("主题"));
        let ops = parse_instruction("分解成十六分琶音", melody, &p).unwrap();
        assert_eq!(ops[0].op, "arpeggiate");
    }

    #[test]
    fn edit_track_applies_changes() {
        let p = project();
        let melody = p.tracks.iter().find(|t| t.id == "mc3_melody").unwrap().id.clone();
        let out = edit_track(&p, &EditRequest { track_id: melody.clone(), instruction: "移调 3 半音，然后人性化".into(), seed: Some(5) }).unwrap();
        assert_eq!(out.changes.replace_tracks.len(), 1);
        assert!(out.changes.add_tracks.is_empty());
        assert!(out.log.iter().all(|l| !l.contains("跳过")), "{:?}", out.log);
        let edited = out.project.track(&melody).unwrap();
        let original = p.track(&melody).unwrap();
        assert_ne!(edited, original);
        assert_eq!(edited.inst, original.inst, "pitched edits keep the instrument");
        // 不可识别
        let err = edit_track(&p, &EditRequest { track_id: melody.clone(), instruction: "随便".into(), seed: None }).unwrap_err();
        assert!(err.contains("无法从"));
        assert!(edit_track(&p, &EditRequest { track_id: "nope".into(), instruction: "量化".into(), seed: None }).is_err());
        // 加层：目标轨不变，新增鼓 / 低音
        let out = edit_track(&p, &EditRequest { track_id: melody.clone(), instruction: "加低音，加铺底".into(), seed: None }).unwrap();
        assert!(out.changes.replace_tracks.is_empty());
        assert_eq!(out.changes.add_tracks.len(), 2);
        // 鼓轨换模板
        let drums = p.tracks.iter().find(|t| t.id == "mc3_drums").unwrap().id.clone();
        let out = edit_track(&p, &EditRequest { track_id: drums.clone(), instruction: "换成四踩".into(), seed: None }).unwrap();
        assert_eq!(out.changes.replace_tracks.len(), 1);
        assert!(out.log[0].contains("regenerate"));
        let d = out.project.track(&drums).unwrap();
        assert!(d.is_drum());
    }
}

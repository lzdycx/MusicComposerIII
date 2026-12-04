//! 作曲总控：`ComposeSpec` → 结构 → 和弦 → 各声部 → 工程；以及从自然语言需求到规格的启发式解析。

use serde::{Deserialize, Serialize};

use mc_core::model::{Project, Track};
use mc_core::theory;

use crate::melody::{gen_counter_melody, gen_melody_section, params_for_section, Motif};
use crate::palette::{chord_timeline, plan_structure, style_by_id, ChordSpan, Section, SectionKind, StyleProfile};
use crate::parts::{gen_arp, gen_bass, gen_comping, gen_drums, gen_pad, section_of_bar, section_start_bars, AbsNote, GenContext};
use crate::rng::{seed_from_text, Rng};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InstrumentSpec {
    pub melody: Option<String>,
    pub chords: Option<String>,
    pub bass: Option<String>,
    pub pad: Option<String>,
    pub arp: Option<String>,
    pub counter: Option<String>,
    pub drums: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ComposeSpec {
    pub title: String,
    /// 风格 id 或别名；auto / 空 → pop
    pub style: String,
    pub substyle: Option<String>,
    pub bpm: Option<f64>,
    /// 0..11
    pub key: Option<i64>,
    /// 前端音阶 id（major / minor / dorian ...）
    pub scale: Option<String>,
    pub time_sig: Option<[u8; 2]>,
    pub bars: Option<usize>,
    /// 目标秒数（与 bars 二选一，优先 bars）
    pub seconds: Option<f64>,
    /// intro-A-B-outro 形式；缺省用风格默认
    pub structure: Option<String>,
    /// gentle | balanced | intense
    pub energy: Option<String>,
    pub mood: Option<String>,
    /// melody chords bass pad arp drums counter；显式给出时替换风格默认
    pub layers: Option<Vec<String>>,
    /// 在风格默认层之上追加（“带琶音”“带弦乐”）
    pub add_layers: Vec<String>,
    /// 剔除的层（“无鼓”）
    pub skip_layers: Vec<String>,
    pub instruments: Option<InstrumentSpec>,
    pub seed: Option<u64>,
    pub swing: Option<f64>,
    pub drum_pattern: Option<String>,
    pub comping: Option<String>,
    pub bass_style: Option<String>,
    pub brief: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SectionReport {
    pub label: String,
    pub kind: String,
    pub bars: usize,
    pub start_bar: usize,
    pub energy: f64,
    pub progression: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComposeReport {
    pub title: String,
    pub style: String,
    pub style_title: String,
    pub bpm: f64,
    pub key: i64,
    pub scale: String,
    pub key_label: String,
    pub time_sig: [u8; 2],
    pub bars: usize,
    pub seconds: f64,
    pub seed: u64,
    pub sections: Vec<SectionReport>,
    pub layers: Vec<String>,
    pub tracks: Vec<String>,
    pub note_count: usize,
    pub chord_timeline: Vec<String>,
    pub warnings: Vec<String>,
}

/// 一段生成用的上下文切片
struct SecCtx<'a> {
    sob: Vec<usize>,
    starts: Vec<usize>,
    timeline: &'a [ChordSpan],
    total_bars: usize,
}

impl<'a> SecCtx<'a> {
    /// 某一段落的生成上下文：和弦时间线只包含该段落的和弦（时间线按段落顺序排列）
    fn ctx(&self, si: usize, bpm: f64, beats_per_bar: f64, swing: f64, key: i64, scale_id: &'a str, energy: f64, sevenths: bool) -> GenContext<'a> {
        let e = energy.min(1.0);
        let start = self.timeline.partition_point(|c| c.section < si);
        let end = self.timeline.partition_point(|c| c.section <= si);
        GenContext { bpm, beats_per_bar, swing, energy: e, key, scale_id, timeline: &self.timeline[start..end], total_bars: self.total_bars, sevenths }
    }

    /// 整首曲子的上下文（对位旋律等需要看到全部和弦）
    fn full_ctx(&self, bpm: f64, beats_per_bar: f64, swing: f64, key: i64, scale_id: &'a str, energy: f64, sevenths: bool) -> GenContext<'a> {
        GenContext { bpm, beats_per_bar, swing, energy: energy.min(1.0), key, scale_id, timeline: self.timeline, total_bars: self.total_bars, sevenths }
    }
}

const LAYER_NAMES: &[(&str, &str, f64, f64)] = &[
    ("melody", "旋律", 0.78, 0.0),
    ("chords", "和弦", 0.6, -0.1),
    ("bass", "低音", 0.74, 0.0),
    ("pad", "铺底", 0.5, -0.2),
    ("arp", "琶音", 0.55, 0.25),
    ("drums", "鼓", 0.8, 0.0),
    ("counter", "对位", 0.55, 0.18),
];

fn layer_meta(layer: &str) -> (&'static str, f64, f64) {
    LAYER_NAMES.iter().find(|l| l.0 == layer).map(|l| (l.1, l.2, l.3)).unwrap_or(("声部", 0.6, 0.0))
}

fn sanitize_instrument(id: Option<&str>, fallback: &str) -> String {
    id.and_then(theory::instrument).map(|i| i.id.to_string()).unwrap_or_else(|| fallback.to_string())
}

fn push_layer(layer: &str, inst: &str, notes: Vec<AbsNote>, tracks: &mut Vec<Track>) {
    if notes.is_empty() {
        return;
    }
    let (name, vol, pan) = layer_meta(layer);
    let mut tr = mc_core::convert::track_from_abs_notes(inst, name, notes);
    tr.vol = vol;
    tr.pan = pan;
    tr.id = format!("mc3_{layer}");
    tracks.push(tr);
}

/// 合并两个字符串列表（去重、保持顺序）
pub fn merge_vec(a: &[String], b: &[String]) -> Vec<String> {
    let mut out = a.to_vec();
    for x in b {
        if !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

/// 解析后的作曲计划
#[derive(Debug, Clone)]
pub struct Plan {
    pub style: &'static StyleProfile,
    pub bpm: f64,
    pub key: i64,
    pub scale_id: String,
    pub time_sig: [u8; 2],
    pub sections: Vec<Section>,
    pub total_bars: usize,
    pub layers: Vec<String>,
    pub swing: f64,
    pub seed: u64,
    pub energy_scale: f64,
    pub sevenths: bool,
    pub title: String,
    pub instruments: InstrumentSpec,
    pub drum_pattern: String,
    pub comping: String,
    pub bass_style: String,
}

pub const ALL_LAYERS: &[&str] = &["melody", "chords", "bass", "pad", "arp", "drums", "counter"];

/// 把规格解析为计划（不生成音符）
pub fn resolve_plan(spec: &ComposeSpec) -> Result<Plan, String> {
    let style = style_by_id(if spec.style.is_empty() { "pop" } else { &spec.style }).ok_or_else(|| format!("未知风格：{}", spec.style))?;
    let mut bpm = spec.bpm.filter(|b| b.is_finite() && *b >= 40.0 && *b <= 220.0).unwrap_or(style.default_bpm);
    if bpm < style.bpm.0 * 0.85 || bpm > style.bpm.1 * 1.15 {
        bpm = bpm.clamp(style.bpm.0 * 0.85, style.bpm.1 * 1.15);
    }
    let seed = spec.seed.unwrap_or_else(|| seed_from_text(if spec.title.is_empty() { &spec.brief } else { &spec.title }) ^ 0x5eed);
    let mut rng = Rng::new(seed);
    let scale_id = spec.scale.clone().filter(|s| theory::scale_by_id(s).id == s.as_str()).unwrap_or_else(|| if style.minor { "minor".into() } else { "major".into() });
    let minor = theory::is_minorish(&scale_id);
    let key = spec.key.filter(|k| (0..=11).contains(k)).unwrap_or_else(|| {
        let pool: &[i64] = if minor { &[9, 4, 2, 7, 0, 5] } else { &[0, 2, 4, 7, 9, 5] };
        *rng.pick(pool).unwrap_or(&0)
    });
    let time_sig = spec.time_sig.filter(|t| [4u8, 3, 2, 6, 5].contains(&t[0]) && t[1] == 4).unwrap_or([4, 4]);
    let beats_per_bar = time_sig[0] as f64;
    let bars_hint = match (spec.bars, spec.seconds) {
        (Some(b), _) if b >= 4 => b,
        (None, Some(s)) if s > 0.0 => ((s * bpm / 60.0) / beats_per_bar).round().max(4.0) as usize,
        _ => 0,
    };
    let structure = spec.structure.clone().unwrap_or_else(|| style.structure.to_string());
    let mut sections = plan_structure(&structure, bars_hint, if bars_hint >= 32 { 8 } else { 4 });
    let energy_scale = match spec.energy.as_deref().map(str::to_lowercase).as_deref() {
        Some("gentle") | Some("温和") | Some("柔") => 0.75,
        Some("intense") | Some("强烈") | Some("激烈") => 1.2,
        _ => 1.0,
    };
    for s in sections.iter_mut() {
        s.energy = (s.energy * energy_scale * (0.8 + 0.3 * style.energy)).clamp(0.15, 1.0);
    }
    let total_bars: usize = sections.iter().map(|s| s.bars).sum();
    // 层：显式 layers 替换风格默认；add_layers 在默认之上追加（“带琶音”“带弦乐”）
    let layers: Vec<String> = spec
        .layers
        .clone()
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| style.layers.iter().map(|s| s.to_string()).collect())
        .into_iter()
        .chain(spec.add_layers.iter().cloned())
        .filter(|l| ALL_LAYERS.contains(&l.as_str()))
        .filter(|l| !spec.skip_layers.contains(l))
        .fold(Vec::new(), |mut acc, l| {
            if !acc.contains(&l) {
                acc.push(l);
            }
            acc
        });
    let layers = if layers.is_empty() { vec!["melody".into(), "chords".into(), "bass".into()] } else { layers };
    let instruments = spec.instruments.clone().unwrap_or_default();
    let title = if spec.title.trim().is_empty() { format!("{} · {}", style.title, theory::key_label(key, &scale_id)) } else { spec.title.trim().to_string() };
    Ok(Plan {
        bpm,
        key,
        scale_id,
        time_sig,
        sections,
        total_bars,
        layers,
        swing: spec.swing.filter(|s| *s >= 0.0 && *s <= 0.4).unwrap_or(style.swing),
        seed,
        energy_scale,
        sevenths: style.sevenths,
        title,
        instruments,
        drum_pattern: spec.drum_pattern.clone().unwrap_or_else(|| style.drums.to_string()),
        comping: spec.comping.clone().unwrap_or_else(|| style.comping.to_string()),
        bass_style: spec.bass_style.clone().unwrap_or_else(|| style.bass.to_string()),
        style,
    })
}

/// 由规格作曲，返回工程与报告
pub fn compose(spec: &ComposeSpec) -> Result<(Project, ComposeReport), String> {
    let plan = resolve_plan(spec)?;
    compose_with_plan(&plan)
}

pub fn compose_with_plan(plan: &Plan) -> Result<(Project, ComposeReport), String> {
    let style = plan.style;
    let mut rng = Rng::new(plan.seed);
    let timeline = chord_timeline(&plan.sections, plan.key, theory::is_minorish(&plan.scale_id), style, plan.time_sig[0] as f64);
    let beats_per_bar = plan.time_sig[0] as f64;
    // 和弦时间线可能追加了一小节主和弦收束，总小节数取二者较大者
    let tl_bars = (timeline.last().map(|c| c.start + c.beats).unwrap_or(0.0) / beats_per_bar).ceil() as usize;
    let total_bars = plan.total_bars.max(tl_bars);
    let sob = section_of_bar(&plan.sections, total_bars);
    let starts = section_start_bars(&plan.sections);
    let sc = SecCtx { sob, starts, timeline: &timeline, total_bars };
    let starts: &Vec<usize> = &sc.starts;
    let mut warnings = Vec::new();

    let mut tracks: Vec<Track> = Vec::new();

    // 旋律（先生成，以便对位参考）
    let mut melody_all: Vec<AbsNote> = Vec::new();
    let mut motifs: Vec<Option<Motif>> = vec![None; plan.sections.len()];
    if plan.layers.iter().any(|l| l == "melody" || l == "counter") {
        let base_reg = match style.melody_inst {
            "flute" => (67, 91),
            "musicbox" => (72, 96),
            "square" => (67, 91),
            "strings" => (55, 79),
            "guitar" => (55, 79),
            "lead" => (62, 86),
            _ => (60, 84),
        };
        let mut verse_motif: Option<Motif> = None;
        let mut chorus_motif: Option<Motif> = None;
        for (si, sec) in plan.sections.iter().enumerate() {
            let mut params = params_for_section(sec.kind, sec.energy, base_reg);
            if matches!(sec.kind, SectionKind::Intro | SectionKind::Outro | SectionKind::Break | SectionKind::Build) {
                params.density = params.density.min(0.4);
            }
            if matches!(sec.kind, SectionKind::Build) {
                params.leap_chance = 0.2;
            }
            let motif = match sec.kind {
                SectionKind::Chorus | SectionKind::Drop => chorus_motif.as_ref().or(verse_motif.as_ref()),
                SectionKind::Intro | SectionKind::Outro | SectionKind::Break | SectionKind::Interlude | SectionKind::Build => verse_motif.as_ref(),
                SectionKind::Bridge => None,
                _ => verse_motif.as_ref(),
            };
            let (notes, m) = gen_melody_section(&sc.ctx(si, plan.bpm, beats_per_bar, plan.swing, plan.key, &plan.scale_id, sec.energy, plan.sevenths), sec, starts[si], &mut rng, &params, motif);
            motifs[si] = Some(m.clone());
            match sec.kind {
                SectionKind::Verse if verse_motif.is_none() => verse_motif = Some(m),
                SectionKind::Chorus | SectionKind::Drop if chorus_motif.is_none() => chorus_motif = Some(m),
                _ => {}
            }
            melody_all.extend(notes);
        }
        // 尾声：末尾加一个长主音（若旋律结束不是长音）
        if let Some(last) = melody_all.last_mut() {
            if last.1 < mc_core::theory::PPQ * 2 {
                last.1 = mc_core::theory::PPQ * 2;
            }
        }
    }

    for layer in &plan.layers {
        match layer.as_str() {
            "melody" => {
                if melody_all.is_empty() {
                    warnings.push("旋律层为空".into());
                }
                let inst = sanitize_instrument(plan.instruments.melody.as_deref(), style.melody_inst);
                push_layer("melody", &inst, std::mem::take(&mut melody_all), &mut tracks);
            }
            "chords" => {
                let inst = sanitize_instrument(plan.instruments.chords.as_deref(), style.chord_inst);
                let mut notes = Vec::new();
                for (si, sec) in plan.sections.iter().enumerate() {
                    let ctx = sc.ctx(si, plan.bpm, beats_per_bar, plan.swing, plan.key, &plan.scale_id, sec.energy, plan.sevenths);
                    notes.extend(gen_comping(&ctx, &plan.comping, &mut rng));
                }
                push_layer("chords", &inst, notes, &mut tracks);
            }
            "bass" => {
                let inst = sanitize_instrument(plan.instruments.bass.as_deref(), style.bass_inst);
                let mut notes = Vec::new();
                for (si, sec) in plan.sections.iter().enumerate() {
                    let ctx = sc.ctx(si, plan.bpm, beats_per_bar, plan.swing, plan.key, &plan.scale_id, sec.energy, plan.sevenths);
                    notes.extend(gen_bass(&ctx, &plan.bass_style, &mut rng));
                }
                push_layer("bass", &inst, notes, &mut tracks);
            }
            "pad" => {
                let inst = sanitize_instrument(plan.instruments.pad.as_deref(), style.pad_inst.unwrap_or("pad"));
                let mut notes = Vec::new();
                for (si, sec) in plan.sections.iter().enumerate() {
                    let ctx = sc.ctx(si, plan.bpm, beats_per_bar, plan.swing, plan.key, &plan.scale_id, sec.energy, plan.sevenths);
                    notes.extend(gen_pad(&ctx, &mut rng));
                }
                push_layer("pad", &inst, notes, &mut tracks);
            }
            "arp" => {
                let inst = sanitize_instrument(plan.instruments.arp.as_deref(), style.arp_inst.unwrap_or("pluck"));
                let mut notes = Vec::new();
                for (si, sec) in plan.sections.iter().enumerate() {
                    let ctx = sc.ctx(si, plan.bpm, beats_per_bar, plan.swing, plan.key, &plan.scale_id, sec.energy, plan.sevenths);
                    let rate = if plan.bpm < 100.0 { 8 } else { 16 };
                    notes.extend(gen_arp(&ctx, rate, "updown", &mut rng));
                }
                push_layer("arp", &inst, notes, &mut tracks);
            }
            "drums" => {
                if plan.drum_pattern == "none" {
                    warnings.push("该风格默认无鼓，已跳过鼓层".into());
                } else {
                    let inst = sanitize_instrument(plan.instruments.drums.as_deref(), style.drum_kit);
                    if !theory::instrument(&inst).map(|i| i.drums).unwrap_or(false) {
                        warnings.push(format!("鼓层乐器 {inst} 不是鼓组，已改用 {}", style.drum_kit));
                    }
                    let kit = if theory::instrument(&inst).map(|i| i.drums).unwrap_or(false) { inst } else { style.drum_kit.to_string() };
                    let ctx = sc.full_ctx(plan.bpm, beats_per_bar, plan.swing, plan.key, &plan.scale_id, 0.8, plan.sevenths);
                    let notes = gen_drums(&ctx, &plan.drum_pattern, &plan.sections, &sc.sob, &mut rng);
                    let mut tr = mc_core::convert::track_from_abs_notes(&kit, "鼓", notes);
                    tr.vol = 0.8;
                    tr.id = "mc3_drums".into();
                    tracks.push(tr);
                }
            }
            "counter" => {
                let inst = sanitize_instrument(plan.instruments.counter.as_deref(), if style.melody_inst == "flute" { "strings" } else { "flute" });
                let mut notes = Vec::new();
                let melody_ref = tracks.iter().find(|t| t.id == "mc3_melody").map(|t| t.clips.iter().flat_map(|c| c.notes.iter().map(move |n| (c.start + n.s, n.l, n.p, n.v))).collect::<Vec<AbsNote>>()).unwrap_or_default();
                let reg = (52, 71);
                let ctx = sc.full_ctx(plan.bpm, beats_per_bar, plan.swing, plan.key, &plan.scale_id, 0.7, plan.sevenths);
                notes.extend(gen_counter_melody(&ctx, &melody_ref, &mut rng, reg));
                push_layer("counter", &inst, notes, &mut tracks);
            }
            _ => {}
        }
    }

    // 组装工程
    let mut project = Project::new(&plan.title);
    project.bpm = (plan.bpm * 100.0).round() / 100.0;
    project.key = plan.key;
    project.scale = plan.scale_id.clone();
    project.time_sig = plan.time_sig;
    let end = total_bars as i64 * project.bar_ticks();
    project.loop_ = mc_core::model::LoopRegion { on: false, start: 0, end };
    let mut used_colors: Vec<String> = Vec::new();
    for tr in tracks.iter_mut() {
        tr.color = theory::pick_track_color(&used_colors).to_string();
        used_colors.push(tr.color.clone());
        // 片段终点按小节向上取齐，并裁到全曲终点
        let bar = project.bar_ticks();
        for c in tr.clips.iter_mut() {
            c.len = (((c.start + c.len + bar - 1) / bar) * bar - c.start).min(end - c.start).max(bar);
            for n in c.notes.iter_mut() {
                n.l = n.l.min(c.len - n.s).max(1);
            }
        }
        if tr.rev == 0.0 {
            tr.rev = theory::instrument(&tr.inst).map(|x| x.reverb).unwrap_or(0.2);
        }
        project.tracks.push(tr.clone());
    }
    let report = ComposeReport {
        title: plan.title.clone(),
        style: style.id.to_string(),
        style_title: style.title.to_string(),
        bpm: project.bpm,
        key: plan.key,
        scale: plan.scale_id.clone(),
        key_label: theory::key_label(plan.key, &plan.scale_id),
        time_sig: plan.time_sig,
        bars: total_bars,
        seconds: (end as f64 / mc_core::theory::PPQ as f64) * 60.0 / project.bpm,
        seed: plan.seed,
        sections: plan.sections.iter().enumerate().map(|(i, s)| SectionReport { label: s.kind.label().to_string(), kind: format!("{:?}", s.kind).to_lowercase(), bars: s.bars, start_bar: starts[i], energy: (s.energy * 100.0).round() / 100.0, progression: style.progressions.get(s.progression).unwrap_or(&style.progressions[0]).to_string() }).collect(),
        layers: plan.layers.clone(),
        tracks: project.tracks.iter().map(|t| format!("{}（{}，{} 音）", t.name, t.inst, t.note_count())).collect(),
        note_count: project.note_count(),
        chord_timeline: timeline.iter().map(|c| c.chord.symbol(false)).collect(),
        warnings,
    };
    mc_core::validate::validate_project(&project).map_err(|e| format!("生成的工程未通过校验：{e}"))?;
    Ok((project, report))
}

// ---------------------------------------------------------------------------
// 自然语言 → 规格
// ---------------------------------------------------------------------------

fn has_any(text: &str, words: &[&str]) -> bool {
    let lower = text.to_lowercase();
    words.iter().any(|w| lower.contains(&w.to_lowercase()))
}

/// “X分Y秒” / “X分半” → 总秒数（只有“X分钟”时返回 None，交给 number_near 处理）
fn cn_duration(lower: &str) -> Option<f64> {
    let m_pos = lower.find('分')?;
    let minutes = number_ending_before(lower, m_pos)?;
    let after = &lower[m_pos + '分'.len_utf8()..];
    if let Some(rel) = after.find('秒') {
        let secs = number_between(&after[..rel]).unwrap_or(0.0);
        Some(minutes * 60.0 + secs)
    } else if after.starts_with('半') {
        Some(minutes * 60.0 + 30.0)
    } else {
        None
    }
}

fn number_ending_before(text: &str, pos: usize) -> Option<f64> {
    let before: String = text[..pos].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ' ').take(10).collect::<String>().chars().rev().collect();
    before.trim().parse::<f64>().ok()
}

fn number_between(text: &str) -> Option<f64> {
    let digits: String = text.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    digits.parse::<f64>().ok()
}

/// 在关键词附近找一个数字（先看紧邻其前的数字，如 “90bpm / 40秒”，再看其后的 “bpm 90”）
fn number_near(text: &str, keywords: &[&str]) -> Option<f64> {
    let lower = text.to_lowercase();
    for kw in keywords {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(kw) {
            let pos = from + pos;
            // 之前
            let before: String = lower[..pos].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ' ').take(10).collect::<String>().chars().rev().collect();
            let before = before.trim().to_string();
            if !before.is_empty() && before.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                if let Ok(v) = before.parse::<f64>() {
                    return Some(v);
                }
            }
            // 之后
            let after: String = lower[pos + kw.len()..].chars().skip_while(|c| *c == ' ' || *c == ':' || *c == '：' || *c == '=').take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            if let Ok(v) = after.parse::<f64>() {
                if !after.is_empty() {
                    return Some(v);
                }
            }
            from = pos + kw.len();
            if from >= lower.len() {
                break;
            }
        }
    }
    None
}

const KEY_WORDS: &[(i64, &[&str])] = &[
    (0, &["c大调", "c major", "c 调", "c调", "c小调", "c minor", " cm ", "cm调"]),
    (1, &["c#小调", "c# major", "c#小调", "db大调", "c#大调", "db major", "db大调"]),
    (2, &["d大调", "d major", "d小调", "d minor", "d调", "dm ", "dm调"]),
    (3, &["eb大调", "d#小调", "eb小调", "d# major", "eb major", "ef"]),
    (4, &["e大调", "e major", "e小调", "e minor", "e调", "em ", "em调"]),
    (5, &["f大调", "f major", "f小调", "f minor", "f调", "fm ", "fm调"]),
    (6, &["f#小调", "f# minor", "gb大调", "gb major", "f#大调", "gb小调"]),
    (7, &["g大调", "g major", "g小调", "g minor", "g调", "gm ", "gm调"]),
    (8, &["ab大调", "g#小调", "g# minor", "ab major", "ab小调", "g#大调"]),
    (9, &["a大调", "a major", "a小调", "a minor", "a调", "am ", "am调", "a 小调"]),
    (10, &["bb大调", "a#小调", "bb major", "a# minor", "bb小调", "a#大调"]),
    (11, &["b大调", "b major", "b小调", "b minor", "b调", "bm ", "bm调"]),
];

/// 从中文 / 英文需求文本提取作曲规格
pub fn parse_brief(brief: &str) -> ComposeSpec {
    let text = brief.trim();
    let mut spec = ComposeSpec { brief: text.to_string(), ..Default::default() };
    let lower = text.to_lowercase();

    // 风格：越具体的词越靠前；pop 作为兜底放最后
    let style_words: &[(&str, &[&str])] = &[
        ("jazz", &["爵士", "jazz", "swing", "摇摆", "比波普", "bebop"]),
        ("blues", &["蓝调", "布鲁斯", "blues"]),
        ("funk", &["放克", "funk", "迪斯科", "disco"]),
        ("reggae", &["雷鬼", "reggae", "ska", "dub"]),
        ("salsa", &["萨尔萨", "salsa", "曼波", "mambo"]),
        ("latin", &["拉丁", "latin", "波萨", "bossa", "巴萨", "samba", "桑巴"]),
        ("rnb", &["r&b", "rnb", "r b", "灵魂", "soul", "节奏布鲁斯"]),
        ("trap", &["trap", "陷阱"]),
        ("lofi", &["lofi", "lo-fi", "lo fi", "低保真", "chillhop", "学习节拍"]),
        ("hiphop", &["嘻哈", "hip", "说唱", "rap", "boombap", "boom bap", "节拍", "beat"]),
        ("dnb", &["drum & bass", "drum and bass", "dnb", "jungle", "鼓打贝斯"]),
        ("house", &["浩室", "house"]),
        ("edm", &["电子", "edm", "舞曲", "dance", "techno", "trance", "dubstep", "夜店"]),
        ("ambient", &["氛围", "ambient", "环境音乐", "冥想", "meditation", "极简"]),
        ("gufeng", &["国风", "古风", "中国风", "武侠", "chinese", "笛子", "古筝"]),
        ("lullaby", &["摇篮曲", "lullaby", "音乐盒", "music box", "晚安"]),
        ("classical", &["古典", "室内乐", "classical", "巴洛克", "baroque", "莫扎特", "巴赫", "奏鸣曲"]),
        ("chiptune", &["8bit", "8-bit", "8 bit", "芯片", "红白机", "chiptune", "像素"]),
        ("game", &["游戏", "game", "关卡", "场景音乐", "rpg"]),
        ("epic", &["史诗", "epic", "预告片", "trailer", "宏伟", "大气"]),
        ("orchestral", &["管弦", "影视", "电影", "交响", "orchestral", "cinematic", "film score", "弦乐团"]),
        ("metal", &["金属", "metal", "重型", "硬核", "djent", " hardcore"]),
        ("rock", &["摇滚", "rock", "乐队", "朋克", "punk", "grunge"]),
        ("country", &["乡村", "country", "蓝草", "bluegrass"]),
        ("folk", &["民谣", "folk", "acoustic", "木吉他", "校园"]),
        ("ballad", &["抒情", "慢歌", "叙事", "ballad", "情歌", "钢琴独奏", "solo piano"]),
        ("pop", &["流行", "pop", "抖音", "口水歌"]),
    ];
    // 先匹配更具体的（长词组优先）
    let mut found: Option<&str> = None;
    for (id, words) in style_words {
        if words.iter().any(|w| lower.contains(w)) {
            found = Some(id);
            break;
        }
    }
    spec.style = found.unwrap_or("pop").to_string();

    // 情绪 → 能量 / 调式
    if has_any(text, &["激烈", "强烈", "燃", "高能", "intense", "energetic", "狂野", "炸"]) {
        spec.energy = Some("intense".into());
    } else if has_any(text, &["温柔", "温和", "轻柔", "柔和", "gentle", "soft", "安静", "平静", "舒缓", "放松", "治愈", "calm", "chill"]) {
        spec.energy = Some("gentle".into());
    }
    if has_any(text, &["悲伤", "伤感", "忧郁", "难过", "哀", "失", "孤独", "泪", "sad", "melanchol", "sorrow", "dark", "黑暗", "阴"]) {
        spec.scale = Some("minor".into());
    } else if has_any(text, &["开心", "欢快", "快乐", "明亮", "阳光", "愉悦", "happy", "bright", "joy", "uplift", "甜美"]) {
        spec.scale = Some("major".into());
    } else if has_any(text, &["梦幻", "空灵", "神秘", "dreamy", "ethereal", "mystic", "氛围"]) {
        if spec.style == "pop" {
            spec.style = "ambient".into();
        }
    } else if has_any(text, &["浪漫", "温情", "浪漫", "romantic", "love", "爱"]) && spec.style == "pop" {
        spec.style = "ballad".into();
    }
    spec.mood = Some(text.chars().take(40).collect());

    // 速度
    if let Some(bpm) = number_near(text, &["bpm", "速度", "拍"]) {
        if (40.0..=220.0).contains(&bpm) {
            spec.bpm = Some(bpm);
        }
    }
    if spec.bpm.is_none() {
        if has_any(text, &["慢", "slow", "缓慢", "悠"]) {
            spec.bpm = Some(72.0);
        } else if has_any(text, &["快", "fast", "快速", "迅"]) {
            spec.bpm = Some(140.0);
        } else if has_any(text, &["中速", "medium", "适中"]) {
            spec.bpm = Some(108.0);
        }
    }

    // 调性：先按音名定位主音，再由明确的“大调 / 小调”覆盖情绪推断
    for (k, words) in KEY_WORDS {
        if words.iter().any(|w| lower.contains(w)) {
            spec.key = Some(*k);
            break;
        }
    }
    if lower.contains("小调") || lower.contains("minor") {
        spec.scale = Some("minor".into());
    } else if lower.contains("大调") || lower.contains("major") {
        spec.scale = Some("major".into());
    }

    // 长度：“X分Y秒” 优先，其次“X秒”“X分钟”
    if let Some(total) = cn_duration(&lower) {
        if (5.0..=600.0).contains(&total) {
            spec.seconds = Some(total);
        }
    } else if let Some(sec) = number_near(text, &["秒", "second"]) {
        if (5.0..=600.0).contains(&sec) {
            spec.seconds = Some(sec);
        }
    } else if let Some(min) = number_near(text, &["分钟", "min"]) {
        if (0.2..=10.0).contains(&min) {
            spec.seconds = Some(min * 60.0);
        }
    }
    if let Some(bars) = number_near(text, &["小节", "bars", "bar "]) {
        if (4.0..=400.0).contains(&bars) {
            spec.bars = Some(bars as usize);
        }
    }
    if spec.bars.is_none() && spec.seconds.is_none() {
        if has_any(text, &["短", "short", "片段", "demo", "示例", "铃声"]) {
            spec.seconds = Some(30.0);
        } else if has_any(text, &["长", "long", "完整", "full"]) {
            spec.seconds = Some(150.0);
        } else {
            spec.seconds = Some(64.0);
        }
    }

    // 结构
    let structure = if has_any(text, &["aba", "a-b-a", "aba "]) {
        Some("A-B-A")
    } else if has_any(text, &["abab", "a-b-a-b"]) {
        Some("A-B-A-B")
    } else if has_any(text, &["主歌", "verse", "副歌", "chorus"]) {
        Some("intro-A-A-B-A-B-outro")
    } else if has_any(text, &["桥段", "bridge"]) {
        Some("intro-A-A-B-A-B-C-B-outro")
    } else if has_any(text, &["前奏", "intro"]) && has_any(text, &["尾声", "outro"]) {
        Some("intro-A-B-A-B-outro")
    } else {
        None
    };
    spec.structure = structure.map(|s| s.to_string());

    // 层：提到的乐器 / 织体在风格默认之上追加；纯钢琴独奏替换；无鼓时剔除鼓层
    let mut add: Vec<String> = Vec::new();
    let mut skip: Vec<String> = Vec::new();
    let inst = spec.instruments.get_or_insert_with(Default::default);
    if has_any(text, &["钢琴", "piano"]) {
        inst.melody = Some("piano".into());
        inst.chords = Some("piano".into());
    }
    if has_any(text, &["吉他", "guitar"]) {
        inst.chords = Some("guitar".into());
    }
    if has_any(text, &["弦乐", "strings", "小提琴"]) {
        inst.pad = Some("strings".into());
        add.push("pad".into());
    }
    if has_any(text, &["长笛", "flute", "笛"]) {
        inst.melody = Some("flute".into());
    }
    if has_any(text, &["音乐盒", "music box"]) {
        inst.melody = Some("musicbox".into());
    }
    if has_any(text, &["铺底", "pad", "氛围"]) {
        add.push("pad".into());
    }
    if has_any(text, &["琶音", "arpeggio", "arp"]) {
        add.push("arp".into());
    }
    if has_any(text, &["对位", "副旋律", "counter"]) {
        add.push("counter".into());
    }
    if has_any(text, &["无鼓", "不要鼓", "no drum", "without drums", "纯钢琴", "solo piano"]) {
        spec.drum_pattern = Some("none".into());
        skip.push("drums".into());
    }
    if has_any(text, &["纯钢琴", "solo piano", "钢琴独奏"]) {
        spec.layers = Some(vec!["melody".into(), "chords".into(), "bass".into()]);
        inst.bass = Some("piano".into());
        spec.drum_pattern = Some("none".into());
        spec.style = if spec.style == "pop" { "ballad".into() } else { spec.style };
    }
    add.retain(|l| !skip.contains(l));
    add.sort();
    add.dedup();
    spec.add_layers = add;
    spec.skip_layers = skip;

    // 标题：《》或 “” 中的文字
    if let (Some(a), Some(b)) = (text.find(|c| c == '《' || c == '“' || c == '"'), text.find(|c| c == '》' || c == '”' || c == '"').filter(|&b| b > text.find(|c| c == '《' || c == '“' || c == '"').unwrap_or(0))) {
        spec.title = text[a + '《'.len_utf8()..b].trim().to_string();
    }
    // 没有标题时由 resolve_plan 用实际选定的调性补全（“电子舞曲 · A 大调”）
    spec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_chinese_brief() {
        let s = parse_brief("写一首温暖的爵士钢琴曲，C大调，90bpm，大约40秒");
        assert_eq!(s.style, "jazz");
        assert_eq!(s.key, Some(0));
        assert_eq!(s.scale.as_deref(), Some("major"));
        assert_eq!(s.bpm, Some(90.0));
        assert_eq!(s.seconds, Some(40.0));
        assert_eq!(s.instruments.as_ref().unwrap().melody.as_deref(), Some("piano"));
        let s = parse_brief("一首悲伤的A小调抒情歌，带弦乐，2分钟，《雨后城市》");
        assert_eq!(s.style, "ballad");
        assert_eq!(s.key, Some(9));
        assert_eq!(s.scale.as_deref(), Some("minor"));
        assert_eq!(s.seconds, Some(120.0));
        assert_eq!(s.title, "雨后城市");
        assert!(s.add_layers.contains(&"pad".to_string()));
        let s = parse_brief("an energetic trap beat in F# minor, 32 bars");
        assert_eq!(s.style, "trap");
        assert_eq!(s.key, Some(6));
        assert_eq!(s.scale.as_deref(), Some("minor"));
        assert_eq!(s.bars, Some(32));
        assert_eq!(s.energy.as_deref(), Some("intense"));
        let s = parse_brief("安静的民谣吉他纯音乐");
        assert_eq!(s.style, "folk");
        assert_eq!(s.energy.as_deref(), Some("gentle"));
        let s = parse_brief("来点 Lo-Fi 学习节拍");
        assert_eq!(s.style, "lofi");
        let s = parse_brief("随便来一首");
        assert_eq!(s.style, "pop");
        assert!(s.title.is_empty(), "无标题时留给 resolve_plan 补全");
        let s = parse_brief("史诗管弦，D小调，2分30秒");
        assert_eq!(s.style, "epic");
        assert_eq!(s.seconds, Some(150.0));
    }

    #[test]
    fn compose_every_style_validates() {
        let mut total_notes = 0;
        for style in crate::palette::STYLES {
            let spec = ComposeSpec { style: style.id.to_string(), title: format!("test {}", style.id), bars: Some(24), ..Default::default() };
            let (p, r) = compose(&spec).unwrap_or_else(|e| panic!("{}: {e}", style.id));
            assert_eq!(p.tracks.len(), r.layers.len(), "{} layers", style.id);
            assert!(p.note_count() > 40, "{} produced {} notes", style.id, p.note_count());
            total_notes += p.note_count();
            assert!(r.bars == 24 || r.bars == 25, "{} bars {}", style.id, r.bars);
            assert_eq!(p.time_sig, [4, 4]);
            let end = p.song_end();
            assert!(end <= r.bars as i64 * p.bar_ticks(), "{} end {end}", style.id);
            for t in &p.tracks {
                assert!(theory::instrument(&t.inst).is_some(), "{} inst {}", style.id, t.inst);
                for c in &t.clips {
                    for n in &c.notes {
                        assert!((0..=127).contains(&n.p));
                        assert!(n.l >= 1);
                    }
                }
            }
        }
        assert!(total_notes > 5000);
        // 确定性（忽略带时间戳的 ID）
        let fp = |p: &Project| -> Vec<(String, i64, i64, i64, i64)> {
            p.tracks.iter().flat_map(|t| t.clips.iter().flat_map(move |c| c.notes.iter().map(move |n| (t.inst.clone(), c.start + n.s, n.l, n.p, n.v)))).collect()
        };
        let a = compose(&ComposeSpec { style: "pop".into(), seed: Some(42), bars: Some(16), ..Default::default() }).unwrap().0;
        let b = compose(&ComposeSpec { style: "pop".into(), seed: Some(42), bars: Some(16), ..Default::default() }).unwrap().0;
        assert_eq!(fp(&a), fp(&b));
        let c = compose(&ComposeSpec { style: "pop".into(), seed: Some(43), bars: Some(16), ..Default::default() }).unwrap().0;
        assert_ne!(fp(&a), fp(&c));
        // 同一位置不应出现重复音符（各声部生成只看自己段落的和弦）
        for t in &a.tracks {
            for c in &t.clips {
                let mut seen = std::collections::HashSet::new();
                for n in &c.notes {
                    assert!(seen.insert((n.s, n.p)), "{} duplicate note at s={} p={}", t.name, n.s, n.p);
                }
            }
        }
    }

    #[test]
    fn compose_respects_layers_and_time() {
        let spec = ComposeSpec { style: "pop".into(), layers: Some(vec!["melody".into(), "bass".into()]), seconds: Some(30.0), bpm: Some(120.0), key: Some(5), scale: Some("major".into()), ..Default::default() };
        let (p, r) = compose(&spec).unwrap();
        assert_eq!(p.tracks.len(), 2);
        assert_eq!(p.key, 5);
        assert_eq!(p.scale, "major");
        assert!((25.0..=35.0).contains(&r.seconds), "seconds {}", r.seconds);
        let spec = ComposeSpec { style: "jazz".into(), title: "Night".into(), bars: Some(32), time_sig: Some([3, 4]), ..Default::default() };
        let (p, _) = compose(&spec).unwrap();
        assert_eq!(p.time_sig, [3, 4]);
        assert_eq!(p.bar_ticks(), 1440);
        for t in &p.tracks {
            for c in &t.clips {
                for n in &c.notes {
                    assert!(n.s + n.l <= c.len + 1, "{} note s={} l={} clip start={} len={} song end={}", t.name, n.s, n.l, c.start, c.len, p.song_end());
                }
            }
        }
        assert!(compose(&ComposeSpec { style: "nope".into(), ..Default::default() }).is_err());
    }

    #[test]
    fn brief_to_project() {
        let spec = parse_brief("一首欢快的流行电子舞曲，128bpm，1分钟，带琶音");
        let (p, r) = compose(&spec).unwrap();
        assert_eq!(p.bpm, 128.0);
        assert!(r.layers.contains(&"arp".to_string()));
        assert!(p.tracks.iter().any(|t| t.name == "琶音"));
        assert!((55.0..=70.0).contains(&r.seconds));
    }
}

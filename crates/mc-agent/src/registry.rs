//! 工具分派：把 `music_*` 调用落到资料库 / 作曲引擎 / 和声 / 校验 / 渲染 / 导出上。
//!
//! 所有工具只接受 JSON 数据，不执行任何脚本；错误统一为 `{code, message}`。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use mc_compose::compose::{compose, parse_brief, ComposeSpec};
use mc_compose::edit::{edit_track, EditRequest};
use mc_compose::harmony::{harmonize_score, HarmonizeOptions};
use mc_compose::polish::{polish, PolishRequest};
use mc_core::convert::{score_to_project, ProjectChanges};
use mc_core::model::{Project, Score, ScoreTrack};
use mc_core::theory;
use mc_core::validate::{validate_project, validate_score};
use mc_core::zip::zip_store;
use mc_store::{ProjectRecord, Store, StoreError};
use serde::Serialize;
use serde_json::{json, Value};

use crate::guide;
use crate::jobs::JobRegistry;
use crate::tools;

pub const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ENGINE_NAME: &str = "mc3-rust";

#[derive(Debug, Clone, Serialize)]
pub struct ToolError {
    pub code: &'static str,
    pub message: String,
}

impl ToolError {
    pub fn new(code: &'static str, message: impl Into<String>) -> ToolError {
        ToolError { code, message: message.into() }
    }
    pub fn bad(message: impl Into<String>) -> ToolError {
        ToolError::new("INVALID_ARGUMENT", message)
    }
    pub fn not_found(message: impl Into<String>) -> ToolError {
        ToolError::new("NOT_FOUND", message)
    }
    pub fn state(message: impl Into<String>) -> ToolError {
        ToolError::new("INVALID_STATE", message)
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl From<StoreError> for ToolError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Conflict { expected, current } => ToolError::new("VERSION_CONFLICT", format!("版本冲突：基线 {expected} 不是当前版本 {current}；请重新读取项目后再提交")),
            StoreError::ProjectNotFound(id) => ToolError::not_found(format!("项目不存在：{id}")),
            StoreError::VersionNotFound(id) => ToolError::not_found(format!("版本不存在：{id}")),
            other => ToolError::new("STORE_ERROR", other.to_string()),
        }
    }
}

impl From<mc_core::ValidationError> for ToolError {
    fn from(e: mc_core::ValidationError) -> Self {
        ToolError::new("VALIDATION_FAILED", e.to_string())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderReport {
    pub sample_rate: u32,
    pub seconds: f64,
    pub bytes: usize,
    pub path: String,
    pub peak: f64,
    pub clipping: bool,
}

/// 离线渲染由宿主提供（mc-render），Agent 只依赖该 trait
pub trait Renderer: Send + Sync {
    fn render(&self, project: &Project, out: &Path) -> Result<RenderReport, String>;
}

pub struct NoRenderer;
impl Renderer for NoRenderer {
    fn render(&self, _project: &Project, _out: &Path) -> Result<RenderReport, String> {
        Err("当前构建未包含渲染引擎".into())
    }
}

pub struct ToolContext {
    pub store: Arc<Store>,
    pub jobs: Arc<JobRegistry>,
    pub renderer: Arc<dyn Renderer>,
    pub started_at: DateTime<Utc>,
    pub llm_configured: Box<dyn Fn() -> (bool, String, String) + Send + Sync>,
    /// 本机安装的音色库（未安装时为 None：工具会明确报错而不是假装有音色）
    pub timbres: Option<&'static mc_core::timbres::Bank>,
}

impl ToolContext {
    pub fn new(store: Arc<Store>, jobs: Arc<JobRegistry>, renderer: Arc<dyn Renderer>, llm_configured: Box<dyn Fn() -> (bool, String, String) + Send + Sync>) -> Arc<ToolContext> {
        Arc::new(ToolContext { store, jobs, renderer, started_at: Utc::now(), llm_configured, timbres: None })
    }
}

fn str_param<'a>(params: &'a Value, key: &str) -> Option<&'a str> {
    params.get(key).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
}

fn opt_bool(params: &Value, key: &str) -> bool {
    params.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn project_json(p: &Project) -> Value {
    serde_json::to_value(p).unwrap_or(Value::Null)
}

/// 音高覆盖提醒：音符落在音色的「明显移调 / 同一声音」区域时给模型一句提示（只提醒、不报错）。
/// 音色是单采样 / 稀疏采样 / 打击单件时，模型据此调整音域或键位，用户在结果里也能看到原因。
pub fn pitch_warnings(inst: &str, pitches: &[i64]) -> Vec<String> {
    let Some(pm) = mc_core::pitchmap::for_inst(inst) else { return Vec::new() };
    if pitches.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    match pm.kind.as_str() {
        "one_shot" => out.push(format!("音色 {inst} 是打击单件：所有琴键播放同一个声音，音高无意义；这条轨的音符可以统一写在同一个键位。")),
        "kit" => {
            let off: Vec<i64> = pitches.iter().copied().filter(|p| pm.key(*p) != mc_core::pitchmap::KEY_KIT).collect();
            if !off.is_empty() {
                out.push(format!("音色 {inst} 是鼓组：{} 个音符落在没有鼓件的键位上（{}），会播放最接近 C4 的那个鼓件。{}", off.len(), off.iter().take(6).map(|p| p.to_string()).collect::<Vec<_>>().join("/"), pm.note));
            }
        }
        "single" | "sparse" | "full" => {
            let far = pm.out_of_zone(pitches.iter().copied());
            if far > 0 {
                out.push(format!("音色 {inst} 有 {far} 个音符超出建议范围、会明显失真：{}", pm.note));
            }
        }
        "silent" => out.push(format!("音色 {inst} 没有可用采样，这条轨不会出声：{}", pm.note)),
        _ => {}
    }
    out
}

fn track_pitch_warnings(t: &mc_core::model::Track) -> Vec<String> {
    let pitches: Vec<i64> = t.clips.iter().flat_map(|c| c.notes.iter().map(|n| n.p)).collect();
    pitch_warnings(&t.inst, &pitches)
}

fn track_summaries(p: &Project) -> Vec<Value> {
    p.tracks
        .iter()
        .map(|t| {
            let notes: Vec<i64> = t.clips.iter().flat_map(|c| c.notes.iter().map(|n| n.p)).collect();
            let lo = notes.iter().min().copied().unwrap_or(0);
            let hi = notes.iter().max().copied().unwrap_or(0);
            json!({"id": t.id, "name": t.name, "instrument_id": t.inst, "is_drum": t.is_drum(), "events": t.note_count(), "range": [lo, hi], "mute": t.mute, "solo": t.solo, "gain": t.vol, "pan": t.pan, "end_bar": (t.end() + p.bar_ticks() - 1) / p.bar_ticks()})
        })
        .collect()
}

fn project_view(rec: &ProjectRecord, project: &Project, include_project: bool) -> Value {
    let score = mc_core::convert::project_to_score(project);
    let mut v = json!({
        "project": {"id": rec.id, "name": rec.name, "created_at": rec.created_at, "updated_at": rec.updated_at, "current_version": rec.current_version,
            "versions": rec.versions.iter().rev().take(30).collect::<Vec<_>>()},
        "current_version_id": rec.current_version,
        "score": serde_json::to_value(&score).unwrap_or(Value::Null),
        "tracks": track_summaries(project),
        "key": {"root": project.key, "scale": project.scale, "label": theory::key_label(project.key, &project.scale)},
        "bars": (project.song_end() + project.bar_ticks() - 1) / project.bar_ticks(),
    });
    if include_project {
        v["project_json"] = project_json(project);
    }
    v
}

/// 只返回一条音轨的乐谱视图：大工程整谱超出上下文时，模型可据此读取并改写单轨
fn track_view(rec: &ProjectRecord, project: &Project, track_id: &str) -> Result<Value, ToolError> {
    let track = project.track(track_id).ok_or_else(|| ToolError::not_found(format!("轨道不存在：{track_id}")))?;
    let mut score = mc_core::convert::project_to_score(project);
    let summary: Vec<Value> = score.tracks.iter().map(|t| json!({"id": t.id, "name": t.name, "events": t.events.len()})).collect();
    score.tracks.retain(|t| t.id == track_id);
    score.tracks = score.tracks.into_iter().map(|mut t| {
        if let Some(inst) = &t.instrument_id {
            t.synth = mc_core::theory::instrument(inst).map(|i| i.synth.to_string());
        }
        t
    }).collect();
    let v = json!({
        "project_id": rec.id,
        "current_version_id": rec.current_version,
        "track_id": track.id,
        "track_name": track.name,
        "track_instrument": track.inst,
        "track_summary": {"notes": track.note_count(), "clips": track.clips.len(), "is_drum": track.is_drum(), "vol": track.vol, "pan": track.pan,
            "bars": (project.song_end() + project.bar_ticks() - 1) / project.bar_ticks()},
        "all_tracks": summary,
        "score": serde_json::to_value(&score).unwrap_or(Value::Null),
        "bpm": project.bpm,
        "key": {"root": project.key, "scale": project.scale, "label": theory::key_label(project.key, &project.scale)},
        "hint": "score.tracks 只含这一条轨道，可直接修改后交给 music_put_track(track=score.tracks[0])；不要往 track 里加字段（Schema 严格）。",
    });
    Ok(v)
}

fn load_current(ctx: &ToolContext, project_id: &str) -> Result<(ProjectRecord, mc_store::VersionRecord, Project), ToolError> {
    let rec = ctx.store.get_project(project_id)?;
    let (v, p) = ctx.store.current(project_id)?;
    Ok((rec, v, p))
}

fn parse_score(params: &Value) -> Result<Score, ToolError> {
    let raw = params.get("score").cloned().ok_or_else(|| ToolError::bad("缺少 score"))?;
    let raw = crate::coerce::score(&raw);
    let score: Score = serde_json::from_value(raw).map_err(|e| ToolError::new("SCHEMA_INVALID", format!("乐谱 JSON 不符合 v3 Schema：{e}")))?;
    validate_score(&score)?;
    Ok(score)
}

fn score_schema() -> Value {
    json!({
        "schema_version": 3,
        "timebase": {"type": "string", "enum": ["musical", "absolute"], "default": "musical"},
        "units": {"musical": "四分音符拍（秒 = 拍 × 60 / bpm）", "absolute": "秒"},
        "score": {
            "type": "object", "additionalProperties": false,
            "required": ["schema_version", "duration"],
            "properties": {
                "schema_version": {"const": 3},
                "title": {"type": "string", "maxLength": 200},
                "timebase": {"type": "string", "enum": ["musical", "absolute"]},
                "bpm": {"type": "number", "minimum": 30, "maximum": 240, "default": 120},
                "duration": {"type": "number", "exclusiveMinimum": 0, "maximum": 2400, "description": "全曲长度（同 timebase 单位），且秒数 ≤ 600"},
                "seed": {"type": "integer", "minimum": 0},
                "source_offset_seconds": {"type": "number", "default": 0},
                "origin": {"type": "string", "enum": ["composition", "audio_transcription", "legacy"], "default": "composition"},
                "review_status": {"type": "string", "enum": ["needs_review", "reviewed"], "default": "needs_review"},
                "tracks": {"type": "array", "maxItems": 32, "items": {"$ref": "#/track"}}
            }
        },
        "track": {
            "type": "object", "additionalProperties": false,
            "required": ["id", "events"],
            "properties": {
                "id": {"type": "string", "minLength": 1, "maxLength": 100, "pattern": "^[a-zA-Z0-9_-]+$"},
                "name": {"type": "string", "maxLength": 100},
                "synth": {"type": "string", "enum": mc_core::model::SYNTH_ENUM},
                "instrument_id": {"type": "string", "enum": theory::INSTRUMENTS.iter().map(|i| i.id).collect::<Vec<_>>()},
                "is_drum": {"type": "boolean", "default": false},
                "gain": {"type": "number", "minimum": 0, "maximum": 1, "default": 1},
                "pan": {"type": "number", "minimum": -1, "maximum": 1, "default": 0},
                "mute": {"type": "boolean", "default": false},
                "solo": {"type": "boolean", "default": false},
                "events": {"type": "array", "items": {"$ref": "#/event"}}
            }
        },
        "event": {
            "type": "object", "additionalProperties": false,
            "required": ["id", "start", "duration", "pitch"],
            "properties": {
                "id": {"type": "string", "minLength": 1, "maxLength": 100, "pattern": "^[a-zA-Z0-9_-]+$", "description": "全曲唯一"},
                "start": {"type": "number", "minimum": 0},
                "duration": {"type": "number", "exclusiveMinimum": 0},
                "pitch": {"type": "number", "minimum": 0, "maximum": 127, "description": "MIDI 音号，允许小数；鼓轨为 GM 打击乐键位"},
                "velocity": {"type": "number", "minimum": 0, "maximum": 1, "default": 0.8},
                "pan": {"type": "number", "minimum": -1, "maximum": 1},
                "drum": {"type": "string", "enum": ["kick", "snare", "hat", "tom", "cymbal", "unknown_percussion"]}
            }
        },
        "limits": {"max_seconds": 600, "max_tracks": 32, "max_notes": 50000, "max_polyphony": 128, "bpm": [30, 240], "max_beats": 2400},
        "preferences_schema": {
            "genre": ["auto", "edm", "hiphop", "pop", "rock", "jazz", "orchestral", "ambient", "folk", "latin", "game"],
            "energy": ["auto", "gentle", "balanced", "intense"],
            "compose_styles": mc_compose::palette::STYLES.iter().map(|s| s.id).collect::<Vec<_>>(),
        },
        "drum_classes": ["kick", "snare", "hat", "tom", "cymbal", "unknown_percussion"],
        "drum_keys": theory::DRUM_KEYS.iter().map(|(k, n)| json!({"key": k, "name": n, "class": theory::drum_class_of(*k).id()})).collect::<Vec<_>>(),
    })
}

/// 音色目录：本机安装的音色库（内置采样音色 + 用户导入），未安装时回退到 15 个内置合成音色
fn timbres(ctx: &ToolContext, params: &Value) -> Result<Value, ToolError> {
    let query = str_param(params, "query").unwrap_or("");
    let is_drum = params.get("is_drum").and_then(|v| v.as_bool());
    let bank = str_param(params, "bank");
    let offset = params.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let limit = (params.get("limit").and_then(|v| v.as_u64()).unwrap_or(20) as usize).clamp(1, 50);
    let Some(bank_ref) = ctx.timbres else {
        // 未安装音色库：给内置合成音色的等价列表，并说明情况
        let mut items: Vec<Value> = theory::INSTRUMENTS
            .iter()
            .filter(|i| is_drum.map(|d| i.drums == d).unwrap_or(true))
            .filter(|i| query.is_empty() || i.id.contains(query) || i.name.contains(query))
            .map(|i| json!({"id": i.id, "name": i.name, "category": i.category, "is_drum": i.drums, "range": i.range, "synth": i.synth, "pitch_map": mc_core::timbres::pitch_json(&mc_core::pitchmap::for_synth(i))}))
            .collect();
        let total = items.len();
        items = items.into_iter().skip(offset).take(limit).collect();
        return Ok(json!({
            "installed": false, "total": total, "offset": offset, "limit": limit, "items": items,
            "note": "音色库未安装：当前只有内置合成音色。安装包会把 timbres/ 放在程序旁边，或用 --timbres 指定目录。",
        }));
    };
    let cat = bank_ref.catalog();
    let mut hits: Vec<&mc_core::timbres::Timbre> = cat.search(query);
    if let Some(d) = is_drum {
        hits.retain(|t| t.is_drum == d);
    }
    if let Some(b) = bank {
        hits.retain(|t| t.bank() == b);
    }
    let total = hits.len();
    let items: Vec<Value> = hits
        .iter()
        .skip(offset)
        .take(limit)
        .map(|t| {
            let (lo, hi) = t.range();
            let pm = t.pitch_map();
            json!({
                "id": t.id, "name": t.name, "category": t.category, "bank": t.bank(),
                "user": cat.is_user(&t.id),
                "is_drum": t.is_drum, "drum": t.drum, "envelope": t.envelope,
                "range": [lo, hi], "genres": t.genres, "tags": t.tags, "role": t.role,
                "zones": t.samples.len(), "description": t.description,
                // 音高覆盖说明：单采样 / 稀疏采样 / 打击单件 要提醒模型注意键位
                "pitch_map": mc_core::timbres::pitch_json(&pm),
            })
        })
        .collect();
    Ok(json!({
        "installed": true,
        "version": cat.version,
        "banks": cat.bank_counts().iter().map(|(id, title, n)| json!({"id": id, "title": title, "count": n})).collect::<Vec<_>>(),
        "sample_format": cat.sample_format,
        "total": total, "offset": offset, "limit": limit,
        "items": items,
        "pitch_map_note": "每个音色都带 pitch_map：kind=one_shot（打击单件，所有琴键同一声音，音高无意义）/ single（只有一个根音采样，其它键位移调，偏离越远越失真）/ sparse（采样只覆盖部分音域）/ kit（鼓组，不同琴键=不同鼓件）/ full 或 synth（全程可用）。写音符前先看 pitch_map.note 与 suggested 范围，超出 suggested 的音符会明显失真。",
    }))
}

/// 分派一次工具调用
pub fn dispatch(ctx: &Arc<ToolContext>, name: &str, params: Value) -> Result<Value, ToolError> {
    let params = if params.is_object() { params } else { json!({}) };
    match name {
        "music_status" => {
            let (configured, model, endpoint) = (ctx.llm_configured)();
            Ok(json!({
                "name": "Music Composer III", "version": HOST_VERSION, "engine": ENGINE_NAME,
                "library": ctx.store.root().to_string_lossy(), "pid": std::process::id(),
                "uptime_seconds": (Utc::now() - ctx.started_at).num_seconds(),
                "llm": {"configured": configured, "model": model, "endpoint": endpoint},
                "tools": tools::tool_names(),
                "limits": {"max_seconds": 600, "max_tracks": 32, "max_notes": 50000, "max_polyphony": 128},
                "render": {"format": "wav", "sample_rate": 44100, "bits": 16},
            }))
        }
        "music_guide" => Ok(guide::guide(str_param(&params, "brief").unwrap_or(""), params.get("preferences"))),
        "music_timbres" => timbres(ctx, &params),
        "music_score_schema" => Ok(score_schema()),
        "music_validate_score" => {
            let score = parse_score(&params)?;
            Ok(json!({"ok": true, "issues": [], "note_count": score.note_count(), "seconds": score.seconds(), "tracks": score.tracks.len()}))
        }
        "music_projects" => {
            match str_param(&params, "project_id") {
                Some(id) => {
                    let (rec, _, p) = load_current(ctx, id)?;
                    // track_id：只返回这一条音轨的乐谱（整谱过大时用它读单轨）
                    let v = match str_param(&params, "track_id") {
                        Some(tid) => track_view(&rec, &p, &tid)?,
                        None => project_view(&rec, &p, opt_bool(&params, "include_project")),
                    };
                    ctx.store.log_event("tool", &json!({"tool": name, "project_id": id}));
                    Ok(v)
                }
                None => {
                    let list = ctx.store.list_projects()?;
                    Ok(json!({"projects": list.iter().map(|r| json!({"id": r.id, "name": r.name, "updated_at": r.updated_at, "current_version": r.current_version, "versions": r.versions.len(), "last_note_count": r.versions.last().map(|v| v.note_count).unwrap_or(0)})).collect::<Vec<_>>()}))
                }
            }
        }
        "music_create_project" => {
            let title = str_param(&params, "title").ok_or_else(|| ToolError::bad("需要 title（1..200 字符）"))?;
            if title.chars().count() > 200 {
                return Err(ToolError::bad("title 最多 200 字符"));
            }
            let project = match params.get("score") {
                Some(raw) => {
                    let raw = crate::coerce::score(raw);
                    let score: Score = serde_json::from_value(raw).map_err(|e| ToolError::new("SCHEMA_INVALID", format!("乐谱 JSON 不符合 v3 Schema：{e}")))?;
                    validate_score(&score)?;
                    Some(score_to_project(&score, None))
                }
                None => None,
            };
            let (rec, v) = ctx.store.create_project(title, project, "agent")?;
            ctx.store.log_event("tool", &json!({"tool": name, "project_id": rec.id, "version_id": v.id}));
            Ok(json!({"project_id": rec.id, "version_id": v.id, "title": rec.name, "note_count": v.project.note_count()}))
        }
        "music_save_score" => {
            let project_id = str_param(&params, "project_id").ok_or_else(|| ToolError::bad("需要 project_id"))?;
            let score = parse_score(&params)?;
            let (_, _, template) = load_current(ctx, project_id)?;
            let project = score_to_project(&score, Some(&template));
            validate_project(&project)?;
            let label = str_param(&params, "label").unwrap_or("保存乐谱");
            let v = ctx.store.save_version(project_id, str_param(&params, "base_version_id"), project, label, "agent", str_param(&params, "command_id"), None)?;
            ctx.store.log_event("tool", &json!({"tool": name, "project_id": project_id, "version_id": v.id}));
            Ok(json!({"project_id": project_id, "version_id": v.id, "parent_id": v.parent_id, "note_count": v.project.note_count(), "tracks": v.project.tracks.len()}))
        }
        "music_put_track" => {
            let project_id = str_param(&params, "project_id").ok_or_else(|| ToolError::bad("需要 project_id"))?;
            let raw = params.get("track").cloned().ok_or_else(|| ToolError::bad("需要 track（整轨 JSON：{id, events:[…]}）。只做移调 / 换音色 / 力度等简单编辑时，请改用 music_edit_track(project_id, track_id, instruction)"))?;
            let st: ScoreTrack = serde_json::from_value(crate::coerce::score_track(&raw)).map_err(|e| ToolError::new("SCHEMA_INVALID", format!("音轨 JSON 不符合 Track Schema：{e}")))?;
            let (_, _, mut project) = load_current(ctx, project_id)?;
            // 用当前工程的时长 / 音符集合校验这条轨
            let mut score = mc_core::convert::project_to_score(&project);
            score.tracks.retain(|t| t.id != st.id);
            score.tracks.push(st.clone());
            if score.note_count() > mc_core::model::limits::MAX_NOTES {
                return Err(ToolError::bad(format!("音符总数超过 {}", mc_core::model::limits::MAX_NOTES)));
            }
            // 内核修复：模型常把音轨写长（尤其改节奏 / 加尾音），duration 不够时自动扩展，
            // 而不是把整条轨打回让模型重新试（旧行为会导致模型放弃写操作，只回文字）。
            let mut extended = 0.0f64;
            if let Err(e) = validate_score(&score) {
                let msg = e.to_string();
                if msg.contains("duration") {
                    let needed = st.events.iter().map(|ev| ev.start + ev.duration).fold(score.duration, f64::max);
                    if needed > score.duration {
                        extended = needed;
                        score.duration = (needed * 1000.0).ceil() / 1000.0;
                        validate_score(&score)?;
                    } else {
                        return Err(e.into());
                    }
                } else {
                    return Err(e.into());
                }
            }
            let new_track = mc_core::convert::score_track_to_track(&st, project.bpm, score.timebase, project.time_sig);
            let track_id = st.id.clone();
            let added = project.track(&track_id).is_none();
            // 音高覆盖提醒要在轨道进入工程前算（之后会被移动）
            let warnings = track_pitch_warnings(&new_track);
            match project.track_mut(&track_id) {
                Some(t) => {
                    let color = t.color.clone();
                    let vol = t.vol;
                    *t = new_track;
                    t.color = color;
                    t.vol = vol;
                }
                None => {
                    let used: Vec<String> = project.tracks.iter().map(|t| t.color.clone()).collect();
                    let mut nt = new_track;
                    nt.color = theory::pick_track_color(&used).to_string();
                    nt.name = project.unique_track_name(&nt.name);
                    project.tracks.push(nt);
                }
            }
            let v = ctx.store.save_version(project_id, str_param(&params, "base_version_id"), project, str_param(&params, "label").unwrap_or(if added { "新增音轨" } else { "替换音轨" }), "agent", str_param(&params, "command_id"), None)?;
            ctx.store.log_event("tool", &json!({"tool": name, "project_id": project_id, "version_id": v.id, "track_id": track_id}));
            Ok(json!({
                "project_id": project_id,
                "version_id": v.id,
                "track_id": track_id,
                "added": added,
                "duration_extended_to": if extended > 0.0 { json!(extended) } else { Value::Null },
                "note": if extended > 0.0 { format!("音轨比原 duration 长，已把全曲时长扩到 {extended:.3} 拍") } else { String::new() },
                "warnings": warnings,
                "tracks": track_summaries(&v.project),
            }))
        }
        "music_harmonize" => {
            let has_project = str_param(&params, "project_id").is_some();
            let has_score = params.get("score").is_some();
            if has_project == has_score {
                return Err(ToolError::bad("project_id 与 score 必须二选一"));
            }
            let save = opt_bool(&params, "save");
            if save && !has_project {
                return Err(ToolError::bad("保存需要 project_id"));
            }
            let (source, baseline, template) = if let Some(id) = str_param(&params, "project_id") {
                let (_, _, p) = load_current(ctx, id)?;
                (mc_core::convert::project_to_score(&p), Some(ctx.store.get_project(id)?.current_version), Some(p))
            } else {
                let score: Score = serde_json::from_value(crate::coerce::score(&params["score"])).map_err(|e| ToolError::new("SCHEMA_INVALID", format!("乐谱 JSON 不符合 v3 Schema：{e}")))?;
                validate_score(&score)?;
                (score, None, None)
            };
            if let Some(base) = str_param(&params, "base_version_id") {
                if let Some(cur) = &baseline {
                    if base != cur {
                        return Err(ToolError::from(StoreError::Conflict { expected: base.into(), current: cur.clone() }));
                    }
                }
            }
            let opts: HarmonizeOptions = serde_json::from_value(params.clone()).map_err(|e| ToolError::bad(format!("和声参数无效：{e}")))?;
            let res = harmonize_score(&source, &opts).map_err(|e| ToolError::new("HARMONY_FAILED", e.0))?;
            validate_score(&res.score)?;
            let mut out = json!({"score": serde_json::to_value(&res.score).unwrap_or(Value::Null), "analysis": serde_json::to_value(&res.analysis).unwrap_or(Value::Null), "listening_status": "not_evaluated"});
            if save {
                let project_id = str_param(&params, "project_id").unwrap();
                let mut project = template.unwrap();
                for st in [&res.harmony_track, &res.bass_track] {
                    let mut nt = mc_core::convert::score_track_to_track(st, project.bpm, source.timebase, project.time_sig);
                    let id = st.id.clone();
                    match project.track_mut(&id) {
                        Some(t) => {
                            let color = t.color.clone();
                            *t = nt;
                            t.color = color;
                        }
                        None => {
                            let used: Vec<String> = project.tracks.iter().map(|t| t.color.clone()).collect();
                            nt.color = theory::pick_track_color(&used).to_string();
                            project.tracks.push(nt);
                        }
                    }
                }
                let v = ctx.store.save_version(project_id, baseline.as_deref(), project, "配和声", "agent", str_param(&params, "command_id"), None)?;
                out["version_id"] = json!(v.id);
                out["tracks"] = json!(track_summaries(&v.project));
            }
            Ok(out)
        }
        "music_compose" => {
            let mut spec: ComposeSpec = {
                let raw = params.get("spec").cloned().unwrap_or(Value::Null);
                let repaired = crate::coerce::compose_spec(&raw, Some(&params));
                serde_json::from_value(repaired).map_err(|e| ToolError::bad(format!("spec 无效：{e}")))?
            };
            if let Some(brief) = str_param(&params, "brief") {
                let parsed = parse_brief(brief);
                // 关键词解析补齐 spec 里为空的字段
                if spec.title.is_empty() {
                    spec.title = parsed.title.clone();
                }
                if spec.style.is_empty() {
                    spec.style = parsed.style.clone();
                }
                spec.bpm = spec.bpm.or(parsed.bpm);
                spec.key = spec.key.or(parsed.key);
                spec.scale = spec.scale.or(parsed.scale);
                spec.bars = spec.bars.or(parsed.bars);
                spec.seconds = spec.seconds.or(parsed.seconds);
                spec.energy = spec.energy.or(parsed.energy);
                spec.structure = spec.structure.or(parsed.structure);
                spec.layers = spec.layers.or(parsed.layers);
                spec.add_layers = mc_compose::compose::merge_vec(&spec.add_layers, &parsed.add_layers);
                spec.skip_layers = mc_compose::compose::merge_vec(&spec.skip_layers, &parsed.skip_layers);
                if spec.instruments.is_none() {
                    spec.instruments = parsed.instruments.clone();
                }
                spec.drum_pattern = spec.drum_pattern.or(parsed.drum_pattern);
                spec.brief = brief.to_string();
            }
            if let Some(seed) = params.get("seed").and_then(|v| v.as_u64()) {
                spec.seed = Some(seed);
            }
            let (project, report) = compose(&spec).map_err(|e| ToolError::new("COMPOSE_FAILED", e))?;
            let mut out = json!({"report": serde_json::to_value(&report).unwrap_or(Value::Null), "tracks": track_summaries(&project)});
            let save = opt_bool(&params, "save");
            let replace = opt_bool(&params, "replace");
            if save {
                let (project_id, base_version, final_project, changes) = match str_param(&params, "project_id") {
                    Some(id) => {
                        let (_, _, current) = load_current(ctx, id)?;
                        let mut target = current.clone();
                        let mut ch = ProjectChanges::default();
                        if replace {
                            ch.remove_track_ids = target.tracks.iter().map(|t| t.id.clone()).collect();
                        }
                        // 作曲引擎的轨道 id 固定为 mc3_<层名>：不 replace 时如果工程里已有同 id 轨道
                        // （例如模型先预览了一次、再正式写一次），必须按 id 整轨替换，
                        // 而不是让 apply() 给它换 id 追加——那样会出现两条一模一样的音轨。
                        for t in project.tracks.clone() {
                            let exists = !replace && target.tracks.iter().any(|x| x.id == t.id);
                            if exists {
                                ch.replace_tracks.push(t);
                            } else {
                                ch.add_tracks.push(t);
                            }
                        }
                        ch.meta = Some(mc_core::MetaChanges { bpm: Some(project.bpm), key: Some(project.key), scale: Some(project.scale.clone()), time_sig: Some(project.time_sig), ..Default::default() });
                        ch.apply(&mut target);
                        (id.to_string(), ctx.store.get_project(id)?.current_version, target, ch)
                    }
                    None => {
                        let ch = ProjectChanges { add_tracks: project.tracks.clone(), meta: Some(mc_core::MetaChanges { bpm: Some(project.bpm), key: Some(project.key), scale: Some(project.scale.clone()), time_sig: Some(project.time_sig), ..Default::default() }), ..Default::default() };
                        (String::new(), String::new(), project.clone(), ch)
                    }
                };
                let label = format!("作曲：{}", report.title);
                let v = if project_id.is_empty() {
                    let (rec, v) = ctx.store.create_project(&report.title, Some(final_project), "agent")?;
                    ctx.store.log_event("tool", &json!({"tool": name, "project_id": rec.id, "version_id": v.id}));
                    out["project_id"] = json!(rec.id);
                    v
                } else {
                    let v = ctx.store.save_version(&project_id, str_param(&params, "base_version_id").or(Some(&base_version)), final_project, &label, "agent", str_param(&params, "command_id"), Some(serde_json::to_value(&changes).unwrap_or(Value::Null)))?;
                    out["project_id"] = json!(project_id);
                    ctx.store.log_event("tool", &json!({"tool": name, "project_id": project_id, "version_id": v.id}));
                    v
                };
                out["version_id"] = json!(v.id);
                out["changes"] = serde_json::to_value(&changes).unwrap_or(Value::Null);
            } else {
                out["project"] = project_json(&project);
            }
            Ok(out)
        }
        "music_polish" => {
            let project_id = str_param(&params, "project_id").ok_or_else(|| ToolError::bad("需要 project_id"))?;
            let (rec, _, project) = load_current(ctx, project_id)?;
            let req: PolishRequest = serde_json::from_value(crate::coerce::polish_request(&params)).map_err(|e| ToolError::bad(format!("润色参数无效：{e}")))?;
            let out = polish(&project, &req).map_err(|e| ToolError::new("POLISH_FAILED", e))?;
            validate_project(&out.project)?;
            let applied = out.log.iter().any(|l| !l.contains("跳过"));
            if !applied {
                return Err(ToolError::new("POLISH_NOOP", format!("操作均未生效：{}", out.log.join("；"))));
            }
            let mut v = json!({"log": out.log, "changes": serde_json::to_value(&out.changes).unwrap_or(Value::Null), "analysis": out.analysis, "tracks": track_summaries(&out.project)});
            if opt_bool(&params, "save") {
                let label = format!("润色：{}", req.preset.clone().unwrap_or_else(|| req.operations.iter().map(|o| o.op.clone()).collect::<Vec<_>>().join("+")));
                let ver = ctx.store.save_version(&rec.id, str_param(&params, "base_version_id"), out.project, &label, "agent", str_param(&params, "command_id"), Some(serde_json::to_value(&out.changes).unwrap_or(Value::Null)))?;
                v["version_id"] = json!(ver.id);
                ctx.store.log_event("tool", &json!({"tool": name, "project_id": rec.id, "version_id": ver.id}));
            }
            Ok(v)
        }
        "music_edit_track" => {
            let project_id = str_param(&params, "project_id").ok_or_else(|| ToolError::bad("需要 project_id"))?;
            let track_id = str_param(&params, "track_id").ok_or_else(|| ToolError::bad("需要 track_id"))?;
            let instruction = str_param(&params, "instruction").ok_or_else(|| ToolError::bad("需要 instruction"))?;
            let (rec, _, project) = load_current(ctx, project_id)?;
            if opt_bool(&params, "use_llm") {
                return crate::runtime::llm_edit_track(ctx, &rec, &project, track_id, instruction);
            }
            let out = edit_track(&project, &EditRequest { track_id: track_id.to_string(), instruction: instruction.to_string(), seed: params.get("seed").and_then(|v| v.as_u64()) }).map_err(|e| ToolError::new("EDIT_FAILED", e))?;
            validate_project(&out.project)?;
            let mut v = json!({"log": out.log, "operations": out.operations, "changes": serde_json::to_value(&out.changes).unwrap_or(Value::Null), "tracks": track_summaries(&out.project)});
            if opt_bool(&params, "save") {
                let track_name = project.track(track_id).map(|t| t.name.clone()).unwrap_or_default();
                let ver = ctx.store.save_version(&rec.id, str_param(&params, "base_version_id"), out.project, &format!("编辑音轨：{track_name}"), "agent", str_param(&params, "command_id"), Some(serde_json::to_value(&out.changes).unwrap_or(Value::Null)))?;
                v["version_id"] = json!(ver.id);
                ctx.store.log_event("tool", &json!({"tool": name, "project_id": rec.id, "version_id": ver.id}));
            }
            Ok(v)
        }
        "music_agent_run" => crate::runtime::start(ctx, params),
        "music_agent_jobs" => {
            let kind_filter = "agent";
            match str_param(&params, "job_id") {
                Some(id) => {
                    let job = ctx.jobs.get(id).ok_or_else(|| ToolError::not_found(format!("任务不存在：{id}")))?;
                    // action=accept/reject：把提案版本设为当前 / 回滚到基线（外部 Agent 也能闭环）
                    match str_param(&params, "action").as_deref() {
                        Some("accept") | Some("接受") => {
                            let mut v = crate::runtime::accept(ctx, &job)?;
                            v["current_version_id"] = json!(v["version_id"]);
                            Ok(v)
                        }
                        Some("reject") | Some("拒绝") => crate::runtime::reject(ctx, &job),
                        Some(other) => Err(ToolError::bad(format!("action 只能是 accept 或 reject（收到 {other}）"))),
                        None => Ok(job.to_json(true)),
                    }
                }
                None => Ok(json!({"jobs": ctx.jobs.list(20).iter().filter(|j| j.kind == kind_filter).map(|j| j.to_json(false)).collect::<Vec<_>>()})),
            }
        }
        "music_render" => {
            let project_id = str_param(&params, "project_id").ok_or_else(|| ToolError::bad("需要 project_id"))?;
            let request_id = str_param(&params, "request_id").ok_or_else(|| ToolError::bad("需要 request_id"))?;
            let version_id = match str_param(&params, "version_id") {
                Some(v) => v.to_string(),
                None => ctx.store.get_project(project_id)?.current_version,
            };
            let project = match version_id == ctx.store.get_project(project_id)?.current_version {
                true => ctx.store.current(project_id)?.1,
                false => ctx.store.get_version(project_id, &version_id)?.project,
            };
            let title = project.name.clone();
            let pid_dir = project_id.to_string();
            let ctx2 = ctx.clone();
            let job = ctx.jobs.spawn(
                "render",
                json!({"project_id": project_id, "version_id": version_id, "request_id": request_id}),
                move |job| {
                    job.log("info", format!("开始离线渲染「{title}」（{} 轨，{} 音）", project.tracks.len(), project.note_count()));
                    // 渲染文件跟工程走：工作区 `<ws>/.mc3/renders`，旧工程才落在资料库
                    let out = ctx2.store.artifact_dir(&pid_dir, "renders").join(format!("{}.wav", job.id));
                    let report = ctx2.renderer.render(&project, &out)?;
                    job.log("info", format!("渲染完成：{:.1} 秒，{} 字节", report.seconds, report.bytes));
                    Ok(json!({"job_id": job.id, "status": "succeeded", "wav_path": out.to_string_lossy(), "sample_rate": report.sample_rate, "seconds": report.seconds, "bytes": report.bytes, "peak": report.peak, "clipping": report.clipping, "listening_status": "not_evaluated"}))
                },
            );
            Ok(json!({"job_id": job.id, "status": "queued", "project_id": project_id, "version_id": version_id}))
        }
        "music_job" => {
            let id = str_param(&params, "job_id").ok_or_else(|| ToolError::bad("需要 job_id"))?;
            let job = ctx.jobs.get(id).ok_or_else(|| ToolError::not_found(format!("任务不存在：{id}")))?;
            Ok(job.to_json(true))
        }
        "music_cancel_job" => {
            let id = str_param(&params, "job_id").ok_or_else(|| ToolError::bad("需要 job_id"))?;
            let job = ctx.jobs.cancel(id).ok_or_else(|| ToolError::not_found(format!("任务不存在：{id}")))?;
            Ok(json!({"job_id": id, "status": job.status(), "cancel_requested": !job.status().is_terminal()}))
        }
        "music_export" => {
            let project_id = str_param(&params, "project_id").ok_or_else(|| ToolError::bad("需要 project_id"))?;
            let rec = ctx.store.get_project(project_id)?;
            let version_id = match str_param(&params, "version_id") {
                Some(v) => v.to_string(),
                None => rec.current_version.clone(),
            };
            let ver = ctx.store.get_version(project_id, &version_id)?;
            let score = mc_core::convert::project_to_score(&ver.project);
            let (issues, ok) = match validate_score(&score) {
                Ok(_) => (json!([]), true),
                Err(e) => (serde_json::to_value(&e.issues).unwrap_or(json!([])), false),
            };
            let mut members: Vec<(String, Vec<u8>)> = vec![
                ("score.json".into(), serde_json::to_vec_pretty(&score).unwrap_or_default()),
                ("project.json".into(), serde_json::to_vec_pretty(&ver.project).unwrap_or_default()),
            ];
            let mut report = json!({
                "engine": ENGINE_NAME, "version": HOST_VERSION, "project_id": project_id, "version_id": version_id, "title": ver.project.name,
                "label": ver.label, "origin": ver.origin, "created_at": ver.created_at, "note_count": ver.project.note_count(), "tracks": ver.project.tracks.len(),
                "bars": (ver.project.song_end() + ver.project.bar_ticks() - 1) / ver.project.bar_ticks(), "validation": {"ok": ok, "issues": issues},
                "listening_status": "not_evaluated", "members": [],
            });
            if let Some(ch) = &ver.changes {
                members.push(("changes.json".into(), serde_json::to_vec_pretty(ch).unwrap_or_default()));
            }
            if let Some(job_id) = str_param(&params, "job_id") {
                let job = ctx.jobs.get(job_id).ok_or_else(|| ToolError::not_found(format!("任务不存在：{job_id}")))?;
                if job.status() != crate::jobs::JobStatus::Succeeded {
                    return Err(ToolError::state(format!("任务 {job_id} 尚未成功（{:?}）", job.status())));
                }
                let res = job.to_json(true)["result"].clone();
                let path = res["wav_path"].as_str().ok_or_else(|| ToolError::state("渲染结果缺少 wav_path"))?;
                let wav = std::fs::read(path).map_err(|e| ToolError::state(format!("读取渲染文件失败：{e}")))?;
                report["render"] = res.clone();
                members.push(("render.wav".into(), wav));
            }
            // 先粗略序列化一次得到 report.json 的大小，再把完整成员清单写进报告
            let probe = serde_json::to_vec_pretty(&report).unwrap_or_default().len();
            report["members"] = json!(members.iter().map(|(n, d)| json!({"name": n, "bytes": d.len()})).chain(std::iter::once(json!({"name": "report.json", "bytes": probe}))).collect::<Vec<_>>());
            members.push(("report.json".into(), serde_json::to_vec_pretty(&report).unwrap_or_default()));
            let safe_title: String = ver.project.name.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_').take(40).collect();
            let file = ctx.store.artifact_dir(project_id, "exports").join(format!("{}-{}.zip", if safe_title.is_empty() { "untitled".into() } else { safe_title }, &version_id));
            std::fs::write(&file, zip_store(&members)).map_err(|e| ToolError::new("IO_ERROR", e.to_string()))?;
            ctx.store.log_event("tool", &json!({"tool": name, "project_id": project_id, "version_id": version_id, "zip": file.to_string_lossy()}));
            Ok(json!({"zip_path": file.to_string_lossy(), "bytes": std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0), "members": report["members"], "validation_ok": ok}))
        }
        other => Err(ToolError::new("UNKNOWN_TOOL", format!("未知工具: {other}"))),
    }
}

/// 导出路径（供 API 使用）
pub fn export_path(ctx: &ToolContext, project_id: &str, version_id: &str) -> PathBuf {
    ctx.store.artifact_dir(project_id, "exports").join(format!("{project_id}-{version_id}.zip"))
}

/// 项目 ID → 版本映射（供测试与状态面板）
pub fn version_index(ctx: &ToolContext, project_id: &str) -> Result<HashMap<String, mc_store::VersionSummary>, ToolError> {
    Ok(ctx.store.versions_map(project_id)?)
}

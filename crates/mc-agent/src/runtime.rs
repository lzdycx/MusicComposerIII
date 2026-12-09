//! 内置 Agent 的三种委托模式：独立作曲 / 辅助润色 / 指定音轨编辑。
//!
//! 每次运行是一个任务：解析请求 → 取基线工程 → 本地引擎或大模型路由 → 得到变更集 →
//! 保存为「提案版本」→ 任务结果（可接受 / 拒绝）。接受 = 当前版本指针停在提案；
//! 拒绝 = 指针回到基线。版本历史完整保留。

use std::collections::HashSet;
use std::sync::Arc;

use mc_compose::compose::{compose, parse_brief, ComposeSpec};
use mc_compose::edit::{edit_track, EditRequest};
use mc_compose::polish::{polish, PolishRequest};
use mc_core::convert::{diff_projects, ProjectChanges};
use mc_core::model::Project;
use mc_core::validate::validate_project;
use mc_store::{ProjectRecord, Store, StoreError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::jobs::{Job, JobStatus};
use crate::llm::{Guard, LlmClient, LlmConfig, Router};
use crate::registry::{dispatch, ToolContext, ToolError};
use crate::tools;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AgentRequest {
    /// compose | polish | edit_track
    pub mode: String,
    pub brief: String,
    pub project_id: Option<String>,
    pub base_version_id: Option<String>,
    /// 浏览器端工程快照（工程格式 JSON）
    pub project: Option<Value>,
    pub track_ids: Vec<String>,
    pub use_llm: Option<bool>,
    /// 模式相关参数：compose → ComposeSpec 字段；polish → PolishRequest 字段；edit_track → {instruction}
    pub options: Value,
    pub save: Option<bool>,
    pub label: Option<String>,
    /// 工作区目录（Agent 会话的 cwd；空 = 资料库下的 workspace/）
    pub workspace: Option<String>,
    /// 权限模式：bypass（默认）| workspace-write | read-only
    pub permission: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentResult {
    pub mode: String,
    pub summary: String,
    pub project_id: String,
    pub base_version_id: String,
    pub version_id: Option<String>,
    pub changes: ProjectChanges,
    pub project_name: String,
    pub note_count: usize,
    pub track_count: usize,
    pub report: Value,
    pub llm_steps: Vec<Value>,
    pub llm_used: bool,
    pub log: Vec<String>,
}

fn norm_mode(m: &str) -> Result<&'static str, ToolError> {
    match m.trim().to_lowercase().as_str() {
        "assistant" | "auto" | "助手" | "编曲助手" | "" => Ok("assistant"),
        "compose" | "composition" | "作曲" | "独立作曲" => Ok("compose"),
        "polish" | "润色" | "辅助润色" => Ok("polish"),
        "edit_track" | "edit-track" | "edittrack" | "编辑音轨" | "指定音轨编辑" => Ok("edit_track"),
        other => Err(ToolError::bad(format!("mode 只能是 assistant / compose / polish / edit_track，当前 {other}"))),
    }
}

/// `music_agent_run`：启动任务
pub fn start(ctx: &Arc<ToolContext>, params: Value) -> Result<Value, ToolError> {
    let req: AgentRequest = serde_json::from_value(params.clone()).map_err(|e| ToolError::bad(format!("参数无效：{e}")))?;
    let mode = norm_mode(&req.mode)?;
    let mut req = req;
    req.mode = mode.to_string();
    if req.brief.trim().is_empty() && req.options.is_null() {
        return Err(ToolError::bad("需要 brief 或 options"));
    }
    if mode == "edit_track" && req.track_ids.len() != 1 {
        return Err(ToolError::bad("edit_track 需要且只能指定一条目标音轨（track_ids）"));
    }
    let ctx2 = ctx.clone();
    let meta = json!({"mode": mode, "project_id": req.project_id, "track_ids": req.track_ids, "brief": req.brief.chars().take(80).collect::<String>()});
    let job = ctx.jobs.spawn("agent", meta, move |job| run(&ctx2, job, req).map_err(|e| e.0));
    Ok(json!({"job_id": job.id, "status": "queued", "mode": mode}))
}

fn llm_config(store: &Store) -> LlmConfig {
    let s = store.settings().llm;
    LlmConfig { provider: s.provider, api: s.api, endpoint: s.endpoint, model: s.model, api_key: s.api_key, temperature: s.temperature, max_steps: s.max_steps, timeout_secs: s.timeout_secs, reasoning_effort: s.reasoning_effort, stall_secs: if s.stall_secs == 0 { 300 } else { s.stall_secs } }
}

/// 解析基线：项目 ID → 当前版本；若带快照则先把快照存为「编辑器快照」版本
/// 任务内部错误：统一收敛为字符串
#[derive(Debug)]
pub struct E(pub String);
impl From<StoreError> for E {
    fn from(e: StoreError) -> Self { E(e.to_string()) }
}
impl From<ToolError> for E {
    fn from(e: ToolError) -> Self { E(e.to_string()) }
}
impl From<String> for E {
    fn from(e: String) -> Self { E(e) }
}
impl From<&str> for E {
    fn from(e: &str) -> Self { E(e.to_string()) }
}
impl From<serde_json::Error> for E {
    fn from(e: serde_json::Error) -> Self { E(e.to_string()) }
}
impl From<mc_core::ValidationError> for E {
    fn from(e: mc_core::ValidationError) -> Self { E(e.to_string()) }
}
impl std::fmt::Display for E {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}

fn resolve_baseline(ctx: &Arc<ToolContext>, job: &Job, req: &AgentRequest) -> Result<(ProjectRecord, String, Project), E> {
    match (&req.project_id, &req.project) {
        (Some(id), Some(snapshot)) => {
            let rec = ctx.store.get_project(id)?;
            let value = if snapshot.get("tracks").is_some() { snapshot.clone() } else { json!({}) };
            let project = mc_core::validate::normalize_project(&value);
            let (_, current) = ctx.store.current(id)?;
            if serde_json::to_value(&current).unwrap_or(Value::Null) != serde_json::to_value(&project).unwrap_or(Value::Null) {
                let base = req.base_version_id.clone().unwrap_or(rec.current_version.clone());
                let v = ctx.store.save_version(id, Some(&base), project, "编辑器快照", "editor", None, None)?;
                job.log("info", format!("已保存编辑器快照为版本 {}", v.id));
                let rec2 = ctx.store.get_project(id)?;
                let (_, p) = ctx.store.current(id)?;
                return Ok((rec2, v.id, p));
            }
            let (_, p) = ctx.store.current(id)?;
            let cur = rec.current_version.clone();
            Ok((rec, cur, p))
        }
        (Some(id), None) => {
            let rec = ctx.store.get_project(id)?;
            let version = req.base_version_id.clone().unwrap_or(rec.current_version.clone());
            let p = ctx.store.get_version(id, &version)?.project;
            Ok((rec, version, p))
        }
        (None, Some(snapshot)) => {
            let project = mc_core::validate::normalize_project(snapshot);
            let name = if project.name.is_empty() { "未命名工程".to_string() } else { project.name.clone() };
            let (rec, v) = ctx.store.create_project(&name, Some(project), "editor")?;
            job.log("info", format!("已从编辑器快照创建项目 {}（版本 {}）", rec.id, v.id));
            Ok((rec, v.id, v.project))
        }
        (None, None) => {
            let (rec, v) = ctx.store.create_project("Agent 新作品", None, "agent")?;
            Ok((rec, v.id, v.project))
        }
    }
}

fn run(ctx: &Arc<ToolContext>, job: Arc<Job>, req: AgentRequest) -> Result<Value, E> {
    let mode = req.mode.as_str();
    let (rec, base_version, base_project) = resolve_baseline(ctx, &job, &req)?;
    job.log("info", format!("基线：项目「{}」版本 {}（{} 轨，{} 音）", rec.name, base_version, base_project.tracks.len(), base_project.note_count()));
    let settings = ctx.store.settings();
    let mut use_llm = req.use_llm.unwrap_or_else(|| settings.llm.configured() && settings.default_mode != "local");
    // 统一助手没有本地实现：必须由模型自己选工具
    if mode == "assistant" {
        use_llm = true;
    }
    if use_llm && !settings.llm.configured() {
        job.log("warn", "尚未配置大模型，改用本地引擎");
    }
    let use_llm = use_llm && settings.llm.configured();
    if mode == "assistant" && !use_llm {
        return Err(E("统一助手需要先在设置里配置大模型".into()));
    }

    let (result_project, report, changes, llm_steps, summary, label): (Project, Value, ProjectChanges, Vec<Value>, String, String) = match (mode, use_llm) {
        ("compose", false) => {
            job.log("info", "本地作曲引擎：解析需求…");
            let mut spec: ComposeSpec = if req.options.is_object() { serde_json::from_value(req.options.clone()).map_err(|e| format!("options 无效：{e}"))? } else { ComposeSpec::default() };
            if !req.brief.trim().is_empty() {
                let parsed = parse_brief(&req.brief);
                if spec.title.is_empty() { spec.title = parsed.title.clone(); }
                if spec.style.is_empty() { spec.style = parsed.style.clone(); }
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
                if spec.instruments.is_none() { spec.instruments = parsed.instruments.clone(); }
                spec.drum_pattern = spec.drum_pattern.or(parsed.drum_pattern);
                spec.brief = req.brief.clone();
            }
            job.log("info", format!("需求解析：风格 {}，{}{}，结构 {}", spec.style, if spec.brief.is_empty() { "无描述".to_string() } else { format!("「{}」", spec.brief.chars().take(24).collect::<String>()) }, if spec.add_layers.is_empty() { String::new() } else { format!("，追加层 {}", spec.add_layers.join("/")) }, spec.structure.as_deref().unwrap_or("按风格默认")));
            let (project, rep) = compose(&spec)?;
            job.log("info", format!("生成 {} 轨、{} 音、{} 小节（层：{}）", project.tracks.len(), project.note_count(), rep.bars, rep.layers.join(" / ")));
            // 整体替换：移除旧轨、加入新轨、更新元信息
            let mut ch = ProjectChanges { remove_track_ids: base_project.tracks.iter().map(|t| t.id.clone()).collect(), add_tracks: project.tracks.clone(), ..Default::default() };
            ch.meta = Some(mc_core::MetaChanges { name: Some(project.name.clone()), bpm: Some(project.bpm), key: Some(project.key), scale: Some(project.scale.clone()), time_sig: Some(project.time_sig), loop_: Some(project.loop_.clone()) });
            let summary = format!("独立作曲《{}》：{}，{} BPM，{}，{} 段，{} 轨 {} 音；段落 {}。", project.name, rep.style_title, project.bpm as i64, rep.key_label, rep.sections.len(), project.tracks.len(), project.note_count(), rep.sections.iter().map(|s| format!("{}×{}", s.label, s.bars)).collect::<Vec<_>>().join(" / "));
            let label = format!("Agent 作曲：{}", project.name);
            (project, serde_json::to_value(&rep).map_err(|e| e.to_string())?, ch, vec![], summary, label)
        }
        ("polish", false) => {
            job.log("info", "本地润色引擎…");
            let mut preq: PolishRequest = if req.options.is_object() { serde_json::from_value(req.options.clone()).map_err(|e| format!("options 无效：{e}"))? } else { PolishRequest::default() };
            if preq.track_ids.is_empty() {
                preq.track_ids = req.track_ids.clone();
            }
            if preq.operations.is_empty() && preq.preset.is_none() {
                if !req.brief.trim().is_empty() {
                    preq.preset = preset_from_brief(&req.brief);
                }
                if preq.preset.is_none() {
                    preq.preset = Some("warm".into());
                }
            }
            let out = polish(&base_project, &preq)?;
            if out.changes.is_empty() {
                return Err(format!("润色没有产生改动：{}", out.log.join("；")).into());
            }
            job.log("info", format!("润色完成：{} 条轨道被修改 / 新增", out.changes.replace_tracks.len() + out.changes.add_tracks.len()));
            // 摘要：预设 / 操作名 + 生效项 + 不适用项，让人一眼看出做了什么
            let applied: Vec<String> = out.log.iter().filter(|l| !l.contains("跳过")).filter_map(|l| l.split('：').next()).map(mc_compose::polish::op_title).collect();
            let skipped = out.log.iter().filter(|l| l.contains("跳过")).count();
            let label = preq.preset.clone().unwrap_or_else(|| "自定义".into());
            let summary = format!(
                "辅助润色（{label}）：{} 条轨道，{} 项操作{}：{}。",
                out.changes.replace_tracks.len() + out.changes.add_tracks.len(),
                applied.len(),
                if skipped > 0 { format!("，{skipped} 项不适用") } else { String::new() },
                if applied.is_empty() { "无改动".to_string() } else { applied.join("、") },
            );
            (out.project, json!({"log": out.log, "analysis": out.analysis}), out.changes, vec![], summary, format!("Agent 润色：{}", preq.preset.unwrap_or_else(|| "custom".into())))
        }
        ("edit_track", false) => {
            let track_id = req.track_ids[0].clone();
            let instruction = instruction_of(&req)?;
            job.log("info", format!("本地解析音轨编辑指令：{instruction}"));
            let out = edit_track(&base_project, &EditRequest { track_id: track_id.clone(), instruction: instruction.clone(), seed: None })?;
            let track_name = base_project.track(&track_id).map(|t| t.name.clone()).unwrap_or_default();
            let ops: Vec<String> = out.operations.iter().map(|o| o.op.clone()).collect();
            let ops_cn: Vec<String> = out.operations.iter().map(|o| mc_compose::polish::op_title(&o.op)).collect();
            job.log("info", format!("操作：{}", ops_cn.join(" → ")));
            (out.project, json!({"log": out.log, "operations": ops}), out.changes, vec![], format!("编辑音轨「{track_name}」：{}", ops_cn.join("、")), format!("Agent 编辑音轨：{track_name}"))
        }
        (mode, true) => {
            // DSH 风格内核：工作区 + 权限（默认不询问）+ 必落盘 + 事件流
            let defaults = ctx.store.settings();
            let permission = crate::harness::Permission::parse(req.permission.as_deref().unwrap_or(if defaults.agent_permission.is_empty() { "bypass" } else { &defaults.agent_permission }));
            let project_workspace = ctx.store.workspace_of(&rec.id);
            let workspace = match req.workspace.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                Some(w) => std::path::PathBuf::from(w),
                None if !project_workspace.trim().is_empty() => std::path::PathBuf::from(project_workspace.trim()),
                None if !defaults.workspace.trim().is_empty() => std::path::PathBuf::from(defaults.workspace.trim()),
                None => ctx.store.root().join("workspace"),
            };
            job.log("info", format!("Agent 内核：{} · 工作区 {} · 模型 {}", permission.label(), workspace.display(), settings.llm.model));
            let default_track = if mode == "edit_track" { req.track_ids.first().cloned().unwrap_or_default() } else { String::new() };
            // 本地编辑引擎能直接执行的指令：不给整轨替换工具，避免模型复述上百个事件被截断
            let simple_edit = mode == "edit_track" && {
                let tid = req.track_ids.first().cloned().unwrap_or_default();
                let instr = instruction_of(&req).unwrap_or_default();
                !tid.is_empty()
                    && !instr.is_empty()
                    && edit_track(&base_project, &EditRequest { track_id: tid, instruction: instr, seed: None })
                        .map(|o| !o.changes.is_empty())
                        .unwrap_or(false)
            };
            if simple_edit {
                job.log("info", "本地引擎可以执行这条编辑：模型优先用 music_edit_track；需要重写音符时可用 music_put_track(bars=…) 分段替换");
            }
            let cfg = crate::harness::Config {
                workspace,
                permission,
                allowed: if simple_edit { Some(allowed_tools_simple_edit()) } else { allowed_tools(mode) },
                guard: track_guard(mode, &req.track_ids),
                defaults: json!({"project_id": rec.id, "track_id": default_track}),
                max_steps: 0, // 0 = 不限步数（用户要求取消思考 / 工具循环的步数限制）
                system_extra: mode_hint(mode),
            };
            let instruction = instruction_for_llm(mode, &req, &base_project);
            let r = crate::harness::run(ctx, job.clone(), LlmClient::new(llm_config(&ctx.store)), cfg, &instruction)?;
            let (_, mut final_project) = ctx.store.current(&rec.id)?;
            let mut changes = diff_projects(&base_project, &final_project);
            let mut report = json!({"model": r.model, "rounds": r.rounds, "final_text": r.final_text, "blocked": r.blocked});
            let mut summary = if r.final_text.trim().is_empty() { format!("模型完成了 {} 步工具调用", r.steps.len()) } else { r.final_text.chars().take(400).collect() };
            let mut label = format!("Agent（{}）：{}", settings.llm.model, if mode == "assistant" { "助手" } else if mode == "compose" { "作曲" } else if mode == "polish" { "润色" } else { "编辑音轨" });

            // 大模型一个字都没写进工程：用本地引擎兜底，至少把用户的编辑执行一次。
            // （否则界面只能看到「模型没有把任何修改写进工程」，工作白做。）
            // 只读权限下不能兜底：用户明确要求不改工程时，本地引擎也不许写。
            if changes.is_empty() && permission.can_write_project() {
                if let Some((fb_project, fb_changes, note)) = local_fallback(mode, &req, &base_project, &final_project) {
                    job.log("warn", format!("大模型没有产生改动，改用本地引擎兜底（{note}）"));
                    let (cur, _) = ctx.store.current(&rec.id)?;
                    let v = ctx.store.save_version(&rec.id, Some(&cur.id), fb_project.clone(), "本地兜底", "agent", None, serde_json::to_value(&fb_changes).ok())?;
                    job.log("info", format!("已保存本地兜底版本 {}（{note}）", v.id));
                    final_project = fb_project;
                    changes = diff_projects(&base_project, &final_project);
                    summary = format!("大模型未产生改动，已用本地引擎完成：{note}");
                    report["fallback"] = json!("local");
                    label = format!("Agent（{}）：本地兜底", settings.llm.model);
                }
            }
            if changes.is_empty() {
                let why = if r.last_error.is_empty() { String::new() } else { format!("最后一次工具错误：{}。", r.last_error) };
                return Err(if r.committed {
                    format!("模型提交的乐谱与当前版本完全一致，没有产生实际改动（{} 步工具调用）。{}", r.steps.len(), r.final_text).into()
                } else if r.blocked > 0 {
                    format!("模型试图改动非目标音轨，已拦截 {} 次调用，工程未修改。{}", r.blocked, r.final_text).into()
                } else {
                    format!("模型没有把任何修改写进工程（{} 步工具调用）。{why}{}", r.steps.len(), r.final_text).into()
                });
            }
            // 指定音轨编辑：校验只改了目标轨
            if mode == "edit_track" {
                let target = &req.track_ids[0];
                let touched: Vec<String> = changes.replace_tracks.iter().map(|t| t.id.clone()).chain(changes.add_tracks.iter().map(|t| t.id.clone())).chain(changes.remove_track_ids.iter().cloned()).collect();
                let foreign: Vec<String> = touched.iter().filter(|id| id.as_str() != target).cloned().collect();
                if !foreign.is_empty() || changes.meta.is_some() {
                    ctx.store.set_current(&rec.id, &base_version).map_err(|e| e.to_string())?;
                    return Err(format!("模型试图改动非目标音轨（{}），已回滚", foreign.join(", ")).into());
                }
            }
            (final_project, report, changes, r.steps, summary, label)
        }
        _ => return Err("不支持的模式".into()),
    };
    validate_project(&result_project).map_err(|e| e.to_string())?;

    // 保存提案版本（本地模式）；大模型模式已由工具保存，当前版本即提案
    let version_id = if use_llm {
        ctx.store.current(&rec.id)?.0.id
    } else {
        let mut target = base_project.clone();
        changes.apply(&mut target);
        let v = ctx.store.save_version(&rec.id, Some(&base_version), target, &label, "agent", None, Some(serde_json::to_value(&changes)?))?;
        job.log("info", format!("已保存提案版本 {}（{}）", v.id, label));
        v.id
    };
    // 摘要的 Markdown 渲染结果（模型常在最终回复里列要点 / 表格）
    let summary_html = mc_core::markdown::render(&summary);
    let result = AgentResult {
        mode: mode.to_string(),
        summary,
        project_id: rec.id.clone(),
        base_version_id: base_version.clone(),
        version_id: Some(version_id),
        changes,
        project_name: result_project.name.clone(),
        note_count: result_project.note_count(),
        track_count: result_project.tracks.len(),
        report,
        llm_steps,
        llm_used: use_llm,
        log: Vec::new(),
    };
    ctx.store.log_event("agent", &json!({"job_id": job.id, "mode": mode, "project_id": rec.id, "version_id": result.version_id, "llm": use_llm}));
    let mut v = serde_json::to_value(&result).map_err(|e| e.to_string())?;
    v["log"] = json!(job.to_json(false)["progress"].as_array().map(|a| a.iter().map(|e| e["message"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>()).unwrap_or_default());
    v["project"] = serde_json::to_value(&result_project).map_err(|e| e.to_string())?;
    v["summary_html"] = json!(summary_html);
    v["job_id"] = json!(job.id);
    Ok(v)
}

fn instruction_of(req: &AgentRequest) -> Result<String, String> {
    if let Some(s) = req.options.get("instruction").and_then(|v| v.as_str()) {
        if !s.trim().is_empty() {
            return Ok(s.to_string());
        }
    }
    if req.brief.trim().is_empty() {
        return Err("edit_track 需要 instruction 或 brief".into());
    }
    Ok(req.brief.clone())
}

/// 大模型没有产生改动时的本地兜底：用同一套本地引擎把用户的编辑至少执行一次。
/// 返回（在 `current` 上应用好变更的工程、变更集、说明）。
fn local_fallback(mode: &str, req: &AgentRequest, base: &Project, current: &Project) -> Option<(Project, ProjectChanges, String)> {
    let mut target = current.clone();
    let (changes, note) = match mode {
        "edit_track" => {
            let track_id = req.track_ids.first()?.clone();
            let instruction = instruction_of(req).ok()?;
            let out = edit_track(base, &EditRequest { track_id, instruction, seed: None }).ok()?;
            if out.changes.is_empty() {
                return None;
            }
            let titles: Vec<String> = out.operations.iter().map(|o| mc_compose::polish::op_title(&o.op)).collect();
            (out.changes, format!("本地编辑引擎：{}", titles.join(" → ")))
        }
        "polish" => {
            let mut preq: PolishRequest = if req.options.is_object() { serde_json::from_value(req.options.clone()).ok()? } else { PolishRequest::default() };
            if preq.track_ids.is_empty() {
                preq.track_ids = req.track_ids.clone();
            }
            if preq.operations.is_empty() && preq.preset.is_none() {
                preq.preset = preset_from_brief(&req.brief).or_else(|| Some("warm".into()));
            }
            let out = polish(base, &preq).ok()?;
            if out.changes.is_empty() {
                return None;
            }
            let n = out.changes.replace_tracks.len() + out.changes.add_tracks.len();
            (out.changes, format!("本地润色引擎：{n} 轨"))
        }
        "compose" => {
            let mut spec: ComposeSpec = if req.options.is_object() { serde_json::from_value(req.options.clone()).ok()? } else { ComposeSpec::default() };
            if !req.brief.trim().is_empty() {
                let parsed = parse_brief(&req.brief);
                if spec.title.is_empty() { spec.title = parsed.title; }
                if spec.style.is_empty() { spec.style = parsed.style; }
                spec.bpm = spec.bpm.or(parsed.bpm);
                spec.key = spec.key.or(parsed.key);
                spec.scale = spec.scale.or(parsed.scale);
                spec.bars = spec.bars.or(parsed.bars);
                spec.seconds = spec.seconds.or(parsed.seconds);
                spec.energy = spec.energy.or(parsed.energy);
                spec.brief = req.brief.clone();
            }
            let (project, rep) = compose(&spec).ok()?;
            let mut ch = ProjectChanges { remove_track_ids: current.tracks.iter().map(|t| t.id.clone()).collect(), add_tracks: project.tracks.clone(), ..Default::default() };
            ch.meta = Some(mc_core::MetaChanges { name: Some(project.name.clone()), bpm: Some(project.bpm), key: Some(project.key), scale: Some(project.scale.clone()), time_sig: Some(project.time_sig), loop_: Some(project.loop_.clone()) });
            (ch, format!("本地作曲引擎：{} 轨 {} 音", project.tracks.len(), rep.bars))
        }
        _ => return None,
    };
    changes.apply(&mut target);
    Some((target, changes, note))
}

fn preset_from_brief(brief: &str) -> Option<String> {
    let b = brief.to_lowercase();
    if let Some((id, _)) = mc_compose::polish::PRESETS.iter().find(|(id, name)| b.contains(*id) || b.contains(*name)) {
        return Some(id.to_string());
    }
    if b.contains("鼓") || b.contains("节奏") || b.contains("律动") {
        Some("groove".into())
    } else if b.contains("丰满") || b.contains("fuller") || b.contains("完整") || b.contains("配器") {
        Some("fuller".into())
    } else if b.contains("温暖") || b.contains("柔和") || b.contains("人性") {
        Some("warm".into())
    } else if b.contains("影视") || b.contains("史诗") || b.contains("大气") || b.contains("收束") || b.contains("结尾") {
        Some("cinematic".into())
    } else if b.contains("连贯") || b.contains("柔顺") || b.contains("混响") {
        Some("smooth".into())
    } else {
        None
    }
}
fn allowed_tools(mode: &str) -> Option<HashSet<&'static str>> {
    let names: &[&str] = match mode {
        "assistant" => &["music_status", "music_guide", "music_timbres", "music_score_schema", "music_projects", "music_validate_score", "music_compose", "music_polish", "music_edit_track", "music_put_track", "music_harmonize", "music_save_score"],
        "compose" => &["music_status", "music_guide", "music_timbres", "music_score_schema", "music_projects", "music_validate_score", "music_compose", "music_put_track", "music_polish", "music_harmonize", "music_save_score"],
        "polish" => &["music_status", "music_guide", "music_timbres", "music_score_schema", "music_projects", "music_validate_score", "music_polish", "music_harmonize", "music_put_track"],
        "edit_track" => &["music_status", "music_guide", "music_timbres", "music_score_schema", "music_projects", "music_validate_score", "music_edit_track", "music_put_track", "music_polish", "music_harmonize"],
        _ => &[],
    };
    Some(names.iter().copied().collect())
}

/// 本地解析器已经能执行这条编辑指令时，不再给模型 music_harmonize / music_save_score 这类大工具：
/// 换音色 / 移调 / 力度这类改动没必要复述上百个事件（还容易被输出上限截断）。
/// music_put_track 仍然提供：模型判断要重写音符时可用 bars 分段替换（曾经的失败：「和声改写」被判成简单编辑后
/// 整轨替换被禁，模型只能走嵌套大模型编辑，又因为看不到音符明细而放弃）。
fn allowed_tools_simple_edit() -> HashSet<&'static str> {
    let names: &[&str] = &["music_status", "music_guide", "music_timbres", "music_score_schema", "music_projects", "music_validate_score", "music_edit_track", "music_polish", "music_put_track"];
    names.iter().copied().collect()
}

fn track_guard(mode: &str, track_ids: &[String]) -> Option<Guard> {
    if mode != "edit_track" {
        return None;
    }
    let target = track_ids.first()?.clone();
    Some(Box::new(move |name: &str, args: &Value| {
        match name {
            "music_put_track" => {
                let id = args["track"]["id"].as_str().unwrap_or("");
                if id.is_empty() {
                    return Err(format!("music_put_track 缺少 track.id：目标音轨是 {target}，请写入 track.id=\"{target}\"；只做移调 / 换音色等简单编辑时请改用 music_edit_track(track_id=\"{target}\", instruction=…)"));
                }
                if id != target {
                    return Err(format!("只能编辑目标音轨 {target}，拒绝写入 {id}"));
                }
            }
            "music_polish" => {
                let ids: Vec<&str> = args["track_ids"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect()).unwrap_or_default();
                if !ids.is_empty() && !ids.iter().all(|i| *i == target) {
                    return Err(format!("track_ids 只能包含目标音轨 {target}"));
                }
                if ids.is_empty() {
                    return Err("编辑音轨模式必须把 track_ids 限定为目标音轨".into());
                }
                if let Some(ops) = args["operations"].as_array() {
                    for op in ops {
                        let t: Vec<&str> = op["tracks"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect()).unwrap_or_default();
                        if !t.iter().all(|i| *i == target) {
                            return Err(format!("operations[].tracks 只能包含目标音轨 {target}"));
                        }
                        if matches!(op["op"].as_str(), Some("add_drums") | Some("add_bass") | Some("add_pad") | Some("add_arp") | Some("add_counter") | Some("add_chords") | Some("harmonize") | Some("extend_ending") | Some("mix_balance")) {
                            return Err(format!("编辑音轨模式不允许会新增或改动其它轨道的操作 {}", op["op"]));
                        }
                    }
                }
            }
            "music_harmonize" => {
                if args["save"].as_bool() == Some(true) {
                    return Err("编辑音轨模式不允许保存和声（会新增轨道）".into());
                }
            }
            _ => {}
        }
        Ok(())
    }))
}

fn mode_hint(mode: &str) -> String {
    match mode {
        "assistant" => "\n## 本会话目标\n统一编曲助手：用户不会选模式，你根据需求自行选择工具——\n- 新写 / 整首重做：music_compose（内核会自动 save=true）；\n- 润色 / 加花 / 混音：先 music_projects 看轨道，再用 music_polish；\n- 改某条轨（换音色 / 移调 / 八度 / 力度 / 连奏断奏 / 量化 / 混响）：music_edit_track(project_id, track_id, instruction)；\n- 确实要重写音符：music_projects(project_id, track_id) 读该轨后 music_put_track(track=score.tracks[0])。\n不要反问用户用哪个模式，直接按需求执行；只改用户点名的部分。".to_string(),
        "compose" => "\n## 本会话目标\n独立作曲：用 music_compose 生成（内核会自动 save=true 落盘），必要时用 music_put_track 精修；最后用一两句话说明成果。".to_string(),
        "polish" => "\n## 本会话目标\n辅助润色：先读工程，再用 music_polish 修改（内核会自动 save=true）；只改用户要求的方面。".to_string(),
        "edit_track" => "\n## 本会话目标\n指定音轨编辑：只改目标轨。简单编辑（移调 / 升降八度 / 换音色 / 力度 / 连奏断奏 / 量化 / 加混响 / 人性化）优先用 music_edit_track(project_id, track_id, instruction)，不要为了改几个参数重写整轨；只有需要重写音符时才用 music_put_track 提交整轨。不要碰其它轨。".to_string(),
        _ => String::new(),
    }
}

fn instruction_for_llm(mode: &str, req: &AgentRequest, base: &Project) -> String {
    let tracks: Vec<String> = base.tracks.iter().map(|t| format!("{}（id={}，{}，{} 音，{}）", t.name, t.id, t.inst, t.note_count(), if t.is_drum() { "鼓" } else { "有音高" })).collect();
    let ctx = format!("工程「{}」：{} BPM，{}，{} 小节，{} 轨：{}。项目 ID：{}。", base.name, base.bpm as i64, mc_core::theory::key_label(base.key, &base.scale), (base.song_end() + base.bar_ticks() - 1) / base.bar_ticks(), base.tracks.len(), tracks.join("；"), req.project_id.clone().unwrap_or_default());
    match mode {
        "assistant" => format!("用户需求：{}\n{ctx}\n你是统一编曲助手：按需求自行选择 music_compose / music_polish / music_edit_track / music_put_track。上面的轨道列表里有 id，改哪条就传哪条的 id。做完用一两句话说明改了什么。", req.brief),
        "compose" => format!("用户需求：{}\n{ctx}\n请先用 music_guide 了解风格，再用 music_compose(save=false) 预览，满意后 music_compose(save=true, replace=true, project_id=当前项目) 或逐轨 music_put_track 精修。", req.brief),
        "polish" => format!("润色要求：{}\n{ctx}\n目标音轨：{}。\n请先用 music_projects 读取（工程较大时用 project_id + track_id 逐轨读），再用 music_polish(save=false) 预览变更，确认后 music_polish(save=true)。只做用户要求的改动。", req.brief, if req.track_ids.is_empty() { "全部（但尽量少改）".to_string() } else { req.track_ids.join(", ") }),
        "edit_track" => format!("编辑要求：{}\n{ctx}\n目标音轨：{}。\n优先用 music_edit_track(project_id=当前项目, track_id=目标, instruction=上面的编辑要求) 完成简单编辑（移调 / 八度 / 换音色 / 力度 / 连奏断奏 / 量化 / 混响等），它不需要你复述整条轨。\n要重写音符时：先 music_projects(project_id=当前项目, track_id=目标) 读该轨——音轨长时只返回开头一段小节，按返回的 next_bars 用 music_projects(project_id, track_id, bars=[起, 止]) 分段读（每段 ≤ 32 小节）；然后 music_put_track(project_id, track={{id, events}}, bars=[起, 止]) 分段替换，events 只写这一段的音符，其余小节自动保留；只有短轨才整轨 music_put_track(track=该轨 score.tracks[0])（必须保留 id，不要加字段）。你不能要求用户提供乐谱 JSON 或任何数据：读不到就按小节段读，读到了就写。其它音轨一律不要碰。", req.brief, req.track_ids.join(", ")),
        _ => req.brief.clone(),
    }
}

/// `music_edit_track(use_llm=true)`：同步运行大模型编辑（在任务里）。
/// 这是嵌套在工具调用里的模型循环：它盯着父任务（调用它的内核任务）的取消标志，
/// 用户在面板上点「停止」时父任务被取消，这里也会在 150ms 内停下，而不是把内核线程卡死在工具里。
pub fn llm_edit_track(ctx: &Arc<ToolContext>, rec: &ProjectRecord, project: &Project, track_id: &str, instruction: &str) -> Result<Value, ToolError> {
    if !project.track(track_id).is_some() {
        return Err(ToolError::not_found(format!("轨道不存在：{track_id}")));
    }
    let ctx2 = ctx.clone();
    let rec_id = rec.id.clone();
    let track = track_id.to_string();
    let instr = instruction.to_string();
    let project_id = rec.id.clone();
    let parent = crate::jobs::current_job();
    if let Some(p) = &parent {
        if p.is_cancelled() {
            return Err(ToolError::new("CANCELLED", "任务已取消"));
        }
    }
    let result = ctx.jobs.run_sync("agent", json!({"mode": "edit_track", "project_id": project_id, "track_ids": [track], "nested": parent.is_some()}), move |job| {
        let router = Router { ctx: &ctx2, llm: LlmClient::new(llm_config(&ctx2.store)), job: job.clone(), parent, mode: "edit_track", allowed: allowed_tools("edit_track"), guard: track_guard("edit_track", &[track.clone()]), subagent: false, defaults: json!({"project_id": rec_id}) };
        let r = router.run(&instruction_for_llm("edit_track", &AgentRequest { brief: instr.clone(), track_ids: vec![track.clone()], project_id: Some(rec_id.clone()), ..Default::default() }, project)).map_err(|e| e.to_string())?;
        let (v, final_project) = ctx2.store.current(&rec_id).map_err(|e| e.to_string())?;
        let changes = diff_projects(project, &final_project);
        if changes.is_empty() {
            return Err(format!("模型没有保存任何修改。{}", r.final_text));
        }
        let foreign = changes.replace_tracks.iter().chain(changes.add_tracks.iter()).any(|t| t.id != track) || !changes.remove_track_ids.is_empty() || changes.meta.is_some();
        if foreign {
            let _ = ctx2.store.set_current(&rec_id, &rec.current_version);
            return Err("模型试图改动非目标音轨，已回滚".into());
        }
        Ok(json!({"version_id": v.id, "changes": changes, "log": job.to_json(false)["progress"], "model": r.model, "final_text": r.final_text, "tracks": final_project.tracks.iter().map(|t| json!({"id": t.id, "name": t.name, "events": t.note_count()})).collect::<Vec<_>>()}))
    });
    match result {
        Ok(v) => Ok(v),
        Err(e) => Err(ToolError::new("LLM_EDIT_FAILED", e)),
    }
}

/// 接受提案：当前版本指针停在提案版本
pub fn accept(ctx: &Arc<ToolContext>, job: &Arc<Job>) -> Result<Value, ToolError> {
    if job.status() != JobStatus::Succeeded {
        return Err(ToolError::state(format!("任务状态为 {:?}，不能接受", job.status())));
    }
    let result = job.to_json(true)["result"].clone();
    let project_id = result["project_id"].as_str().ok_or_else(|| ToolError::state("结果缺少 project_id"))?;
    let version_id = result["version_id"].as_str().ok_or_else(|| ToolError::state("结果缺少 version_id"))?;
    ctx.store.set_current(project_id, version_id)?;
    ctx.store.log_event("agent", &json!({"job_id": job.id, "accepted": version_id}));
    Ok(json!({"accepted": true, "project_id": project_id, "version_id": version_id, "changes": result["changes"]}))
}

/// 拒绝提案：指针回到基线版本
pub fn reject(ctx: &Arc<ToolContext>, job: &Arc<Job>) -> Result<Value, ToolError> {
    let result = job.to_json(true)["result"].clone();
    let project_id = result["project_id"].as_str().ok_or_else(|| ToolError::state("结果缺少 project_id"))?;
    let base = result["base_version_id"].as_str().ok_or_else(|| ToolError::state("结果缺少 base_version_id"))?;
    ctx.store.set_current(project_id, base)?;
    ctx.store.log_event("agent", &json!({"job_id": job.id, "rejected": true, "base": base}));
    Ok(json!({"rejected": true, "project_id": project_id, "current_version_id": base}))
}

/// 直接调用某个工具（HTTP / MCP 共用）
pub fn call_tool(ctx: &Arc<ToolContext>, name: &str, params: Value) -> Result<Value, ToolError> {
    if tools::find_tool(name).is_none() {
        return Err(ToolError::new("UNKNOWN_TOOL", format!("未知工具: {name}")));
    }
    let out = dispatch(ctx, name, params.clone())?;
    ctx.store.log_event("tool", &json!({"tool": name, "ok": true}));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_core::model::{Clip, Note, Track};

    #[test]
    fn local_fallback_edit_track_transposes() {
        let mut p = Project::new("兜底测试");
        let mut tr = Track::new("piano", "主旋律", "#ff6b6b");
        tr.id = "t1".into();
        let mut c = Clip::new(0, 1920);
        c.notes.push(Note::new(60, 0, 480, 100));
        tr.clips.push(c);
        p.tracks.push(tr);
        let req = AgentRequest { mode: "edit_track".into(), brief: "升八度".into(), track_ids: vec!["t1".into()], ..Default::default() };
        let (project, changes, note) = local_fallback("edit_track", &req, &p, &p).expect("本地兜底应能执行升八度");
        assert!(!changes.is_empty());
        assert!(note.contains("本地编辑引擎"));
        assert_eq!(project.track("t1").unwrap().clips[0].notes[0].p, 72);
    }
}

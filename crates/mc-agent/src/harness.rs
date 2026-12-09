//! DSH 风格 Agent 内核（Rust 重写）。
//!
//! 参照 DeepSeek Harness 的 turn / step 生命周期，把「模型 + 工具 + 工作区 + 权限 + 事件」
//! 收成一个内核；Music Composer III 的三种 Agent 模式（作曲 / 润色 / 音轨编辑）都走这里。
//!
//! 与旧 `Router` 的差别：
//! * **必落盘**：写操作工具（`music_compose` / `music_polish` / `music_save_score` /
//!   `music_harmonize`）会自动补 `save: true`；模型只回文字没写过工程时，会追加一条
//!   「把修改写进工程」的提醒再跑一轮，而不是直接失败。
//! * **工作区**：每个会话绑定一个工作区目录，`workspace_list/read/write` 三个工具只能
//!   在目录内活动（路径做规范化 + 前缀校验）。
//! * **权限**：`bypass`（默认，不询问）/ `workspace-write` / `read-only`。
//! * **事件流**：每一步都写进任务日志（`type: assistant / tool / edit`），主机用 SSE
//!   推给界面，乐谱可以边改边显示。

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::jobs::Job;
use crate::llm::{Guard, LlmClient};
use crate::registry::{dispatch, ToolContext};
use crate::tools;

/// 会在工程里留下修改的工具
const MUTATING_TOOLS: [&str; 6] = ["music_compose", "music_polish", "music_put_track", "music_save_score", "music_harmonize", "music_edit_track"];
/// 需要 `save: true` 才会落盘的工具（内核自动补齐）
const SAVE_TOOLS: [&str; 5] = ["music_compose", "music_polish", "music_save_score", "music_harmonize", "music_edit_track"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// 不做任何询问 / 限制（DSH 的 danger-full-access + approval never）
    Bypass,
    /// 只能改工作区内的文件；工程类写操作照常
    WorkspaceWrite,
    /// 只读：禁止一切写操作
    ReadOnly,
}

impl Permission {
    pub fn parse(s: &str) -> Permission {
        match s.trim().to_ascii_lowercase().as_str() {
            "read-only" | "readonly" | "ro" => Permission::ReadOnly,
            "workspace-write" | "workspace" | "ww" => Permission::WorkspaceWrite,
            _ => Permission::Bypass,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Permission::Bypass => "bypass",
            Permission::WorkspaceWrite => "workspace-write",
            Permission::ReadOnly => "read-only",
        }
    }

    /// 界面 / 日志里的中文名（配置值与接口仍用 [`Permission::as_str`]）
    pub fn label(&self) -> &'static str {
        match self {
            Permission::Bypass => "全权限",
            Permission::WorkspaceWrite => "只改工作区",
            Permission::ReadOnly => "只读",
        }
    }

    pub(crate) fn can_write_project(&self) -> bool {
        !matches!(self, Permission::ReadOnly)
    }

    fn can_write_fs(&self) -> bool {
        !matches!(self, Permission::ReadOnly)
    }
}

/// 会话配置
pub struct Config {
    /// 工作区目录（必须存在；不存在会创建）
    pub workspace: PathBuf,
    pub permission: Permission,
    /// 允许的 music_* 工具；None = 全部
    pub allowed: Option<HashSet<&'static str>>,
    /// 越界守卫（指定音轨编辑用）
    pub guard: Option<Guard>,
    /// 模型漏填时的默认参数（如 project_id）
    pub defaults: Value,
    pub max_steps: u32,
    /// 追加在系统提示词后的说明（模式差异）
    pub system_extra: String,
}

pub struct Outcome {
    pub final_text: String,
    pub steps: Vec<Value>,
    pub rounds: u32,
    pub model: String,
    pub blocked: usize,
    /// 本会话是否真的把修改写进了工程
    pub committed: bool,
    pub nudges: u32,
    /// 最后一次工具错误（用于把「为什么没写进去」带给界面）
    pub last_error: String,
}

/// 工具调用结果里是否带工程修改
pub(crate) fn result_changed_project(name: &str, result: &Value) -> bool {
    if !MUTATING_TOOLS.contains(&name) {
        return false;
    }
    // 统一看主机返回的 changes / applied / saved 字段
    let saved = result.get("saved").and_then(|v| v.as_bool()).unwrap_or(true);
    let has_changes = result
        .get("changes")
        .map(|c| {
            ["replace_tracks", "add_tracks", "remove_track_ids", "meta"]
                .iter()
                .any(|k| c.get(*k).map(|v| v.as_array().map(|a| !a.is_empty()).unwrap_or(!v.is_null())).unwrap_or(false))
        })
        .unwrap_or(false);
    saved && (has_changes || result.get("project").is_some() || result.get("version_id").is_some() || name == "music_put_track")
}

fn prepare_args(name: &str, mut args: Value, defaults: &Value, permission: Permission) -> Value {
    let Value::Object(map) = &mut args else {
        return args;
    };
    if let Value::Object(def) = defaults {
        for (k, v) in def {
            if v.is_null() {
                continue;
            }
            match map.get(k) {
                Some(Value::Null) | None => {
                    map.insert(k.clone(), v.clone());
                }
                // 模型有时把 project_id 写成空串：当成没写
                Some(Value::String(s)) if s.trim().is_empty() => {
                    map.insert(k.clone(), v.clone());
                }
                _ => {}
            }
        }
    }
    // 版本号由内核/资料库自己维护：模型抄来的 base_version_id 往往是旧的，
    // 一旦对上就会 Conflict，整次写入白做。写操作一律以「当前版本」为父。
    if name.starts_with("music_") && (SAVE_TOOLS.contains(&name) || name == "music_put_track") {
        map.remove("base_version_id");
    }
    // 统一 track.id：模型常写成数字、或整个 id 漏掉（截图里的「拒绝写入 」就是这样）。
    // 指定音轨编辑只有一个目标轨，漏写时直接用会话目标兜底。
    let target_track = defaults.get("track_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if let Some(Value::Object(track)) = map.get_mut("track") {
        let id_missing = match track.get("id") {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.trim().is_empty(),
            _ => false,
        };
        if id_missing && !target_track.is_empty() {
            track.insert("id".into(), json!(target_track));
        } else if let Some(Value::Number(n)) = track.get("id").cloned() {
            track.insert("id".into(), json!(n.to_string()));
        }
    }
    if permission.can_write_project() && SAVE_TOOLS.contains(&name) {
        // 内核负责落盘：模型写 save=false / 不写 save 都按 true 处理
        map.insert("save".into(), json!(true));
    }
    args
}

/// 工作区路径校验：只允许相对路径 + 规范化后仍在根目录内
fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim();
    if rel.is_empty() || rel == "." {
        return Ok(root.to_path_buf());
    }
    // 绝对路径 / 盘符一律拒绝（Windows 的 `\foo`、`C:foo` 与 POSIX 的 `/foo`）
    if rel.starts_with('/') || rel.starts_with('\\') || rel.contains(':') || Path::new(rel).is_absolute() {
        return Err("只接受工作区内的相对路径".into());
    }
    let p = Path::new(rel);
    let mut out = root.to_path_buf();
    for c in p.components() {
        match c {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s == ".." || s.contains(':') {
                    return Err("路径不能包含 .. 或盘符".into());
                }
                out.push(seg);
            }
            Component::CurDir => {}
            _ => return Err("路径不合法".into()),
        }
    }
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    // 目标可能还不存在：对父目录做规范化后再拼
    let parent = out.parent().unwrap_or(root);
    let canon_parent = parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf());
    let final_path = canon_parent.join(out.file_name().unwrap_or_default());
    if !final_path.starts_with(&canon_root) {
        return Err("路径越出工作区".into());
    }
    Ok(final_path)
}

fn workspace_tools() -> Vec<Value> {
    vec![
        json!({"type": "function", "function": {"name": "workspace_list", "description": "列出工作区目录（相对路径；空为根目录）。返回文件名、大小、是否目录。", "parameters": {"type": "object", "properties": {"path": {"type": "string", "description": "相对路径，默认根目录"}}}}}),
        json!({"type": "function", "function": {"name": "workspace_read", "description": "读取工作区里的文本文件（最多 200 KB / 800 行）。", "parameters": {"type": "object", "properties": {"path": {"type": "string"}, "offset": {"type": "integer", "description": "起始行，从 1 开始"}, "limit": {"type": "integer", "description": "最多行数，默认 400"}}, "required": ["path"]}}}),
        json!({"type": "function", "function": {"name": "workspace_write", "description": "把文本写入工作区文件（覆盖）；用于保存草稿、乐谱 JSON、导出说明等。", "parameters": {"type": "object", "properties": {"path": {"type": "string"}, "content": {"type": "string"}}, "required": ["path", "content"]}}}),
    ]
}

fn run_workspace_tool(root: &Path, permission: Permission, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "workspace_list" => {
            let dir = safe_join(root, args.get("path").and_then(|v| v.as_str()).unwrap_or(""))?;
            let mut items = Vec::new();
            for entry in std::fs::read_dir(&dir).map_err(|e| format!("读目录失败：{e}"))?.flatten() {
                let meta = match entry.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                items.push(json!({
                    "name": entry.file_name().to_string_lossy(),
                    "dir": meta.is_dir(),
                    "bytes": if meta.is_dir() { 0 } else { meta.len() },
                }));
                if items.len() >= 500 {
                    break;
                }
            }
            items.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
            Ok(json!({"workspace": root.display().to_string(), "path": dir.strip_prefix(root).unwrap_or(Path::new("")).display().to_string(), "items": items}))
        }
        "workspace_read" => {
            let file = safe_join(root, args.get("path").and_then(|v| v.as_str()).unwrap_or(""))?;
            let meta = std::fs::metadata(&file).map_err(|e| format!("文件不存在：{e}"))?;
            if meta.len() > 200 * 1024 {
                return Err(format!("文件过大（{} 字节），请分块读取", meta.len()));
            }
            let text = std::fs::read_to_string(&file).map_err(|e| format!("不是文本文件：{e}"))?;
            let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(1).max(1) as usize;
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(400).clamp(1, 800) as usize;
            let lines: Vec<&str> = text.lines().collect();
            let slice: Vec<&str> = lines.iter().skip(offset - 1).take(limit).copied().collect();
            Ok(json!({"path": args.get("path"), "total_lines": lines.len(), "offset": offset, "lines": slice}))
        }
        "workspace_write" => {
            if !permission.can_write_fs() {
                return Err(format!("{} 模式下不允许写文件", permission.as_str()));
            }
            let file = safe_join(root, args.get("path").and_then(|v| v.as_str()).unwrap_or(""))?;
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
            }
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            std::fs::write(&file, content).map_err(|e| format!("写入失败：{e}"))?;
            Ok(json!({"ok": true, "path": file.strip_prefix(root).unwrap_or(&file).display().to_string(), "bytes": content.len()}))
        }
        other => Err(format!("未知工作区工具 {other}")),
    }
}

/// 最近一次工程快照（供流式展示）
fn snapshot(ctx: &ToolContext, project_id: &str, job: &Job, reason: &str) {
    if project_id.is_empty() {
        return;
    }
    if let Ok((version, project)) = ctx.store.current(project_id) {
        let tracks: Vec<Value> = project
            .tracks
            .iter()
            .map(|t| json!({"id": t.id, "name": t.name, "inst": t.inst, "notes": t.note_count()}))
            .collect();
        job.log_step(
            "info",
            format!("工程已更新（{reason}）"),
            Some(json!({"type": "edit", "project_id": project_id, "version_id": version.id, "tracks": tracks, "bar_count": project.song_end() / project.bar_ticks().max(1)})),
        );
    }
}

/// 跑一个会话（一个 turn）：直到模型给出最终文本或步数用尽
pub fn run(ctx: &Arc<ToolContext>, job: Arc<Job>, client: LlmClient, cfg: Config, instruction: &str) -> Result<Outcome, String> {
    let root = cfg.workspace.clone();
    std::fs::create_dir_all(&root).map_err(|e| format!("创建工作区失败：{e}"))?;
    let root = root.canonicalize().unwrap_or(root);

    let default_project = cfg.defaults.get("project_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let system = build_system_prompt(&root, cfg.permission, &cfg.system_extra);
    let mut messages: Vec<Value> = vec![json!({"role": "system", "content": system}), json!({"role": "user", "content": instruction})];

    let mut defs: Vec<Value> = tools::tool_specs()
        .iter()
        .filter(|t| {
            let allowed_music = cfg.allowed.as_ref().map(|a| a.contains(t.name)).unwrap_or(true);
            allowed_music && (cfg.permission.can_write_project() || !MUTATING_TOOLS.contains(&t.name))
        })
        .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.input_schema}}))
        .collect();
    defs.extend(workspace_tools());
    // 提醒轮只剩「会改工程」的工具：模型已经读过一遍了，再读也不会让工程发生变化
    let write_defs: Vec<Value> = tools::tool_specs()
        .iter()
        .filter(|t| MUTATING_TOOLS.contains(&t.name) || t.name == "music_edit_track")
        .filter(|t| cfg.allowed.as_ref().map(|a| a.contains(t.name)).unwrap_or(true))
        .filter(|t| cfg.permission.can_write_project())
        .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.input_schema}}))
        .collect();

    let mut steps: Vec<Value> = Vec::new();
    let mut blocked = 0usize;
    let mut committed = false;
    let mut nudges = 0u32;
    let mut truncated = 0usize;
    let mut last_error = String::new();
    let mut final_text = String::new();
    let mut model = client.cfg.model.clone();
    // 0 = 不限步数 / 不限时间（只有用户点「停止」才会中断）
    let max_steps = cfg.max_steps;

    for round in 0u32.. {
        if job.is_cancelled() {
            return Err("任务已取消".into());
        }
        if max_steps > 0 && round >= max_steps {
            return Err(format!("超过最大步数（{max_steps}），仍未得到最终答复"));
        }
        let limit = if max_steps == 0 { "不限".to_string() } else { max_steps.to_string() };
        job.log("info", format!("第 {} 步：请求模型（{}，步数上限 {}）{}", round + 1, cfg.permission.label(), limit, if client.cfg.reasoning_effort.trim().is_empty() { String::new() } else { format!("，思考强度 {}", crate::llm::wire::normalize_effort(&client.cfg.reasoning_effort)) }));
        // 请求在独立线程里跑，step_observed 每 150ms 检查一次「停止」与「无响应」：
        // 不靠 socket 超时（读超时太短会把正常的长思考 / 慢首包判成失败），又能随时打断。
        let step = {
            let mut attempt = 0u32;
            loop {
                let defs2: Vec<Value> = if nudges > 0 && !committed { write_defs.clone() } else { defs.clone() };
                let bufs = std::sync::Arc::new(std::sync::Mutex::new((String::new(), String::new())));
                let bufs2 = bufs.clone();
                let job2 = job.clone();
                let mut last_emit = std::time::Instant::now();
                let sink = move |d: crate::llm::wire::Delta| {
                    if job2.is_cancelled() {
                        return;
                    }
                    let mut b = bufs2.lock().unwrap_or_else(|e| e.into_inner());
                    match d {
                        crate::llm::wire::Delta::Thinking(t) => b.0.push_str(&t),
                        crate::llm::wire::Delta::Text(t) => b.1.push_str(&t),
                    }
                    if last_emit.elapsed().as_millis() >= 250 {
                        if !b.0.is_empty() {
                            job2.log_step("info", "思考…", Some(json!({"type": "thinking_delta", "text": std::mem::take(&mut b.0)})));
                        }
                        if !b.1.is_empty() {
                            job2.log_step("info", "…", Some(json!({"type": "text_delta", "text": std::mem::take(&mut b.1)})));
                        }
                        last_emit = std::time::Instant::now();
                    }
                };
                let observer = crate::llm::Observer::of(job.clone());
                let result = client.step_observed(&messages, &defs2, sink, &observer);
                if !job.is_cancelled() {
                    let mut b = bufs.lock().unwrap_or_else(|e| e.into_inner());
                    if !b.0.is_empty() {
                        job.log_step("info", "思考…", Some(json!({"type": "thinking_delta", "text": std::mem::take(&mut b.0)})));
                    }
                    if !b.1.is_empty() {
                        job.log_step("info", "…", Some(json!({"type": "text_delta", "text": std::mem::take(&mut b.1)})));
                    }
                }
                match result {
                    Ok(s) => break s,
                    Err(e) => {
                        if e.code == "CANCELLED" || job.is_cancelled() {
                            return Err("任务已取消".into());
                        }
                        // 无响应判定（模型长时间没有任何输出）：重试只会再等一轮，直接报给用户
                        if e.code == "LLM_STALLED" {
                            return Err(e.to_string());
                        }
                        attempt += 1;
                        if attempt >= 3 {
                            return Err(e.to_string());
                        }
                        job.log("warn", format!("模型请求失败：{e}；2 秒后重试（{attempt}/2）"));
                        // 等待期间也能被停止
                        for _ in 0..20 {
                            if job.is_cancelled() {
                                return Err("任务已取消".into());
                            }
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                    }
                }
            }
        };
        if !step.model.is_empty() {
            model = step.model.clone();
        }
        if !step.thinking.trim().is_empty() {
            // 思考过程：先于正文推给界面（面板里可点开）
            job.log_step("info", "思考…", Some(json!({"type": "thinking", "text": step.thinking})));
        }
        if !step.text.trim().is_empty() {
            final_text = step.text.clone();
            // 正文按 Markdown 渲染好一起推给界面（渲染在 Rust 侧完成，前端只负责插入安全的 HTML）
            let html = mc_core::markdown::render(&step.text);
            job.log_step("info", step.text.chars().take(200).collect::<String>(), Some(json!({"type": "assistant", "text": step.text, "html": html})));
        }
        if step.tool_calls.is_empty() {
            if !committed && nudges < 3 && cfg.permission.can_write_project() {
                nudges += 1;
                job.log("warn", format!("模型只回了文字，提醒它把修改写进工程（第 {nudges} 次）"));
                messages.push(json!({"role": "assistant", "content": step.text}));
                let prev = if last_error.is_empty() {
                    String::new()
                } else {
                    format!("上一次写操作失败：{last_error}。请先按提示修正。")
                };
                messages.push(json!({"role": "user", "content": format!("你还没有把修改写入工程。{prev}\n你不能要求用户提供乐谱 JSON 或任何数据——只能通过工具读取；工具结果被省略或只给了一段时，用 music_projects(project_id, track_id, bars=[起, 止]) 按小节段读取（每段 ≤ 32 小节）。\n现在只提供写操作工具，请立刻调用其中一个（save 由内核自动补 true）：\n- 简单编辑（移调 / 升降八度 / 换音色 / 力度 / 连奏断奏 / 量化 / 加混响）：music_edit_track(project_id=当前项目, track_id=目标轨, instruction=用户的编辑要求)\n- 整轨替换：music_put_track(project_id=当前项目, track={{id: 目标轨 id, events: [...]}})；长轨分段：music_put_track(project_id=当前项目, track={{id, events}}, bars=[起, 止])\n- 润色：music_polish(project_id=当前项目, preset=… 或 operations=…)\n- 新写一首：music_compose(project_id=当前项目, replace=true, spec=…)\n不要再只回复文字，也不要重复读取同样的内容。")}));
                continue;
            }
            return Ok(Outcome { final_text, steps, rounds: round + 1, model, blocked, committed, nudges, last_error });
        }

        let tool_calls: Vec<Value> = step
            .tool_calls
            .iter()
            .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.arguments.to_string()}}))
            .collect();
        messages.push(json!({"role": "assistant", "content": if step.text.is_empty() { Value::Null } else { json!(step.text) }, "tool_calls": tool_calls}));

        for (i, call) in step.tool_calls.iter().enumerate() {
            if job.is_cancelled() {
                return Err("任务已取消".into());
            }
            let name = call.name.clone();
            let call_id = if call.id.is_empty() { format!("call_{}_{i}", steps.len()) } else { call.id.clone() };
            // 流式工具参数被输出上限截断时，serde 会退化成 {"__raw": "..."}：不要再拿它去调工具
            let truncated_args = call.arguments.get("__raw").is_some();
            let args = prepare_args(&name, call.arguments.clone(), &cfg.defaults, cfg.permission);
            job.log_step("info", format!("调用 {name}"), Some(json!({"type": "tool_call", "tool": name, "args": args})));

            let outcome: Result<Value, String> = (|| {
                if truncated_args {
                    return Err("工具参数被截断（模型输出上限）。不要复述整条轨：换音色 / 移调 / 八度 / 力度 / 混响等简单编辑请调用 music_edit_track(project_id, track_id, instruction)；确实要重写音符时再提交精简的 music_put_track。".into());
                }
                if name.starts_with("workspace_") {
                    return run_workspace_tool(&root, cfg.permission, &name, &args);
                }
                if !cfg.permission.can_write_project() && MUTATING_TOOLS.contains(&name.as_str()) {
                    return Err(format!("{} 模式下不允许修改工程", cfg.permission.as_str()));
                }
                if let Some(a) = &cfg.allowed {
                    if !a.contains(name.as_str()) {
                        return Err(format!("当前模式不允许使用 {name}"));
                    }
                }
                if let Some(g) = &cfg.guard {
                    if let Err(e) = g(&name, &args) {
                        return Err(e);
                    }
                }
                // 让工具内部的嵌套任务（music_edit_track 的大模型编辑）能盯住本任务的取消标志
                crate::jobs::set_current_job(Some(job.clone()));
                let r = dispatch(ctx, &name, args.clone()).map_err(|e| e.to_string());
                crate::jobs::set_current_job(None);
                r
            })();

            let (content, step_json) = match outcome {
                Ok(result) => {
                    let changed = result_changed_project(&name, &result);
                    if changed {
                        committed = true;
                        let pid = result
                            .get("project_id")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .or_else(|| args.get("project_id").and_then(|v| v.as_str()).map(|s| s.to_string()))
                            .unwrap_or_else(|| default_project.clone());
                        snapshot(ctx, &pid, &job, &name);
                    }
                    (result.clone(), json!({"type": "tool_result", "tool": name, "ok": true, "changed": changed, "summary": summarize(&result)}))
                }
                Err(e) => {
                    // 越界调用：计入拦截次数并显式告警（与旧 Router 的日志一致，便于界面与测试识别）
                    if cfg.guard.is_some() && (e.contains("目标音轨") || e.contains("越界")) {
                        blocked += 1;
                        job.log("warn", format!("拦截越界调用 {name}：{e}"));
                        last_error = e.clone();
                    } else {
                        job.log("warn", format!("{name} 失败：{e}"));
                        last_error = e.clone();
                    }
                    (json!({"error": e.clone()}), json!({"type": "tool_result", "tool": name, "ok": false, "error": e}))
                }
            };
            job.log_step("tool", format!("{} {}", name, if step_json["ok"].as_bool().unwrap_or(false) { "✓".to_string() } else { format!("✗ {}", step_json["error"].as_str().unwrap_or("")) }), Some(step_json.clone()));
            steps.push(step_json);
            // 回填给模型的工具结果也做大小控制（整谱 / 整工程太长会把上下文撑爆：又慢又贵，还容易把细节省略掉）
            let content = crate::llm::compact_result(&content, 48_000);
            messages.push(json!({"role": "tool", "tool_call_id": call_id, "content": content.to_string()}));
            if truncated_args {
                truncated += 1;
                if truncated >= 2 {
                    job.log("warn", "写操作参数连续被截断，结束模型会话，改用本地引擎兜底");
                    return Ok(Outcome { final_text, steps, rounds: round + 1, model, blocked, committed, nudges, last_error });
                }
            }
        }
    }
    Err(format!("超过最大步数（{max_steps}），仍未得到最终答复"))
}

fn summarize(v: &Value) -> Value {
    match v.as_object() {
        Some(obj) => {
            let mut m = serde_json::Map::new();
            for (k, val) in obj {
                let s = val.to_string();
                m.insert(k.clone(), if s.len() > 200 { json!({"bytes": s.len()}) } else { val.clone() });
            }
            Value::Object(m)
        }
        None => v.clone(),
    }
}

fn build_system_prompt(root: &Path, permission: Permission, extra: &str) -> String {
    let base = crate::prompts::router_system_prompt("harness", false);
    format!(
        "{base}\n\n## 工作区\n当前工作区：{}（所有 workspace_* 工具只能在这里读写；相对路径）\n权限模式：{}（不询问 / 只允许工作区 / 只读）\n\n## 落盘规则\n- 你必须在本次会话里真正把修改写进工程：music_put_track 提交整轨，music_polish/music_compose 会自动以 save=true 落盘。\n- 只回复文字而不调用写操作工具会被判定为失败，并收到提醒。\n- 每次写操作完成后主机都会把最新工程推给界面，用户可以实时看到乐谱变化。\n{extra}",
        root.display(),
        permission.label(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_paths_stay_inside() {
        let dir = std::env::temp_dir().join(format!("mc3-ws-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        assert!(safe_join(&root, "a/b.txt").is_ok());
        assert!(safe_join(&root, "../escape.txt").is_err());
        assert!(safe_join(&root, "C:/Windows/system32").is_err());
        assert!(safe_join(&root, "/etc/passwd").is_err());
        // 校验 ../../ 逃逸
        assert!(safe_join(&root, "a/../../escape").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn auto_save_is_forced_for_write_tools() {
        let defaults = json!({"project_id": "p1"});
        let a = prepare_args("music_polish", json!({"preset": "warm", "save": false}), &defaults, Permission::Bypass);
        assert_eq!(a["save"], true, "save=false 会被内核改写为 true");
        assert_eq!(a["project_id"], "p1");
        let b = prepare_args("music_put_track", json!({}), &defaults, Permission::Bypass);
        assert_eq!(b["project_id"], "p1");
        // 只读模式不改写 save
        let c = prepare_args("music_polish", json!({"save": false}), &defaults, Permission::ReadOnly);
        assert_eq!(c["save"], false);
    }

    #[test]
    fn permission_parsing_and_capabilities() {
        assert_eq!(Permission::parse("bypass"), Permission::Bypass);
        assert_eq!(Permission::parse("workspace-write"), Permission::WorkspaceWrite);
        assert_eq!(Permission::parse("read-only"), Permission::ReadOnly);
        assert_eq!(Permission::parse("anything-else"), Permission::Bypass);
        assert!(!Permission::ReadOnly.can_write_project());
        assert!(Permission::WorkspaceWrite.can_write_project());
    }

    #[test]
    fn track_id_is_filled_and_stringified() {
        let defaults = json!({"project_id": "p1", "track_id": "t9"});
        // 漏写 track.id：用会话目标轨兜底（模型常整块复述事件却漏掉 id）
        let a = prepare_args("music_put_track", json!({"track": {"events": []}}), &defaults, Permission::Bypass);
        assert_eq!(a["track"]["id"], "t9");
        // 数字 id → 字符串（守卫按字符串比较）
        let b = prepare_args("music_put_track", json!({"track": {"id": 7, "events": []}}), &defaults, Permission::Bypass);
        assert_eq!(b["track"]["id"], "7");
    }

    #[test]
    fn changed_project_detection() {
        assert!(result_changed_project("music_put_track", &json!({"saved": true})));
        assert!(result_changed_project("music_polish", &json!({"changes": {"replace_tracks": [{"id": "t"}]}})));
        assert!(!result_changed_project("music_polish", &json!({"changes": {"replace_tracks": []}})));
        assert!(!result_changed_project("music_projects", &json!({"changes": {"replace_tracks": [{"id": "t"}]}})));
    }
}

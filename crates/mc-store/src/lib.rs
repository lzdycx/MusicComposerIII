//! # mc-store — 资料库
//!
//! 目录布局（默认 `%APPDATA%\music-composer-iii\library`）：
//!
//! ```text
//! library/
//!   host.lock                 主机占用锁（同目录同时只能有一个主机）
//!   settings.json             大模型接口、默认模式等设置
//!   projects/<project_id>/project.json     项目元信息与版本索引
//!   projects/<project_id>/versions/<version_id>.json   不可变版本（含完整工程）
//!   renders/<job_id>.wav      离线渲染结果
//!   exports/<name>.zip        导出包
//!   events.jsonl              审计日志（工具调用、版本写入、任务终态）
//! ```
//!
//! 版本模型：每次保存都产生新的不可变版本；`base_version_id` 不等于当前版本即冲突；
//! `command_id` 相同的重发返回已有版本（幂等）。

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Local, Utc};
use mc_core::Project;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("资料库目录不可用：{0}")]
    Io(#[from] std::io::Error),
    #[error("资料库已被另一个主机占用（{0}）")]
    Locked(String),
    #[error("项目不存在：{0}")]
    ProjectNotFound(String),
    #[error("版本不存在：{0}")]
    VersionNotFound(String),
    #[error("版本冲突：基线 {expected} 不是当前版本 {current}；请重新读取项目后再提交")]
    Conflict { expected: String, current: String },
    #[error("数据文件损坏：{0}")]
    Corrupt(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

fn now() -> DateTime<Utc> {
    Utc::now()
}

fn new_id(prefix: &str) -> String {
    let u = uuid::Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &u[..12])
}

/// 原子写文件：先写临时文件再重命名
fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).map_err(|e| StoreError::Io(e))?;
    serde_json::from_str(&text).map_err(|e| StoreError::Corrupt(format!("{}：{e}", path.display())))
}

// ---------------------------------------------------------------------------
// 记录类型
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionSummary {
    pub id: String,
    pub label: String,
    pub origin: String,
    pub created_at: String,
    pub parent_id: Option<String>,
    pub note_count: usize,
    pub duration_ticks: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub current_version: String,
    pub versions: Vec<VersionSummary>,
    /// 工程目录所在工作区（空 = 旧版：资料库 `projects/`）
    #[serde(default)]
    pub workspace: String,
}

/// 工程 → 工作区索引（只存路径，不存工程内容；放在资料库根目录）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct IndexEntry {
    pub id: String,
    pub workspace: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionRecord {
    pub id: String,
    pub project_id: String,
    pub label: String,
    pub origin: String,
    pub created_at: String,
    pub parent_id: Option<String>,
    pub command_id: Option<String>,
    pub project: Project,
    /// 产生该版本的变更摘要（Agent 结果）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<serde_json::Value>,
}

/// 设置（`settings.json`）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub llm: LlmSettings,
    /// Agent 默认模式：compose | polish | edit_track
    pub default_mode: String,
    /// 启动时是否自动打开浏览器
    pub open_browser: bool,
    /// 外部 Agent 访问令牌（空表示尚未生成）
    pub gateway_token: String,
    /// Agent 工作区（空 = 资料库下的 workspace/）
    pub workspace: String,
    /// Agent 权限模式：bypass（默认）/ workspace-write / read-only
    pub agent_permission: String,
}

/// 一条模型档案：Music Composer III 自己保存的「provider + 模型 + 可选 Key」配置，
/// 与 DSH 无关（DSH 只用来一键导入，导入后即独立）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct LlmProfile {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub api: String,
    pub endpoint: String,
    pub model: String,
    /// 只有想给这条档案单独用一把 Key 时才填；空表示走环境变量 / DSH 凭据
    pub api_key: String,
    /// 这条档案的思考强度（空 = 跟随全局设置；none / low / medium / high）
    pub reasoning_effort: String,
}

fn default_stall_secs() -> u64 {
    300
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LlmSettings {
    /// provider id（缺省时按 endpoint 推断）
    pub provider: String,
    /// 接口类型（openai-completions / openai-responses / anthropic-messages / google-generative-ai）
    pub api: String,
    pub endpoint: String,
    pub model: String,
    pub api_key: String,
    pub temperature: f64,
    pub max_steps: u32,
    /// 只用于设置里的连通性测试；模型请求本身没有响应超时
    pub timeout_secs: u64,
    /// 思考强度：空 = provider 默认；none / low / medium / high（按四种协议映射）
    pub reasoning_effort: String,
    /// 无响应判定：流式请求连续这么多秒没有任何输出就判定卡住（默认 300 秒；正常长思考会持续输出思考增量）。
    /// 旧版 settings.json 没有这个字段，反序列化时用 [`default_stall_secs`] 补上 300。
    #[serde(default = "default_stall_secs")]
    pub stall_secs: u64,
    /// 模型档案（本机独立保存，可随时切换）
    pub profiles: Vec<LlmProfile>,
    /// 当前选中的档案 id（空表示未使用档案）
    pub active: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            llm: LlmSettings { temperature: 0.7, max_steps: 12, timeout_secs: 120, stall_secs: 300, ..Default::default() },
            default_mode: "compose".into(),
            open_browser: true,
            gateway_token: String::new(),
            workspace: String::new(),
            agent_permission: String::from("bypass"),
        }
    }
}

impl LlmSettings {
    pub fn configured(&self) -> bool {
        // 选了目录里的 provider（有 baseUrl）或显式填了 endpoint，且指定了模型
        let has_route = !self.endpoint.trim().is_empty() || mc_core::models::Catalog::installed().provider(&self.provider).map(|p| !p.base_url.is_empty()).unwrap_or(false);
        has_route && !self.model.trim().is_empty()
    }

    pub fn active_profile(&self) -> Option<&LlmProfile> {
        if self.active.is_empty() {
            return None;
        }
        self.profiles.iter().find(|p| p.id == self.active)
    }

    /// 切换到某条档案：把档案字段复制成当前选择（档案带了思考强度就跟着换，否则沿用全局设置）
    pub fn apply_profile(&mut self, p: &LlmProfile) {
        self.provider = p.provider.clone();
        self.api = p.api.clone();
        self.endpoint = p.endpoint.clone();
        self.model = p.model.clone();
        if !p.api_key.is_empty() {
            self.api_key = p.api_key.clone();
        }
        if !p.reasoning_effort.trim().is_empty() {
            self.reasoning_effort = p.reasoning_effort.clone();
        }
        self.active = p.id.clone();
    }

    /// 把当前选择保存成一条档案（同 id 覆盖）
    pub fn snapshot_profile(&mut self, name: &str) -> LlmProfile {
        let id = profile_id(&self.provider, &self.model);
        let provider_name = mc_core::models::Catalog::installed().provider(&self.provider).map(|p| p.name.clone()).unwrap_or_else(|| self.provider.clone());
        let profile = LlmProfile {
            id: id.clone(),
            name: if name.trim().is_empty() { format!("{provider_name} · {}", self.model) } else { name.trim().to_string() },
            provider: self.provider.clone(),
            api: self.api.clone(),
            endpoint: self.endpoint.clone(),
            model: self.model.clone(),
            api_key: String::new(),
            reasoning_effort: self.reasoning_effort.clone(),
        };
        match self.profiles.iter_mut().find(|p| p.id == id) {
            Some(existing) => *existing = profile.clone(),
            None => self.profiles.push(profile.clone()),
        }
        self.active = id;
        profile
    }
}

/// 档案 id：`provider--model`，只保留字母数字与 `-_.`
pub fn profile_id(provider: &str, model: &str) -> String {
    let clean = |s: &str| -> String {
        let t: String = s
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c.to_ascii_lowercase() } else { '-' })
            .collect();
        let t = t.trim_matches('-').to_string();
        if t.is_empty() {
            "profile".to_string()
        } else {
            t.chars().take(60).collect()
        }
    };
    format!("{}--{}", clean(provider), clean(model))
}

// ---------------------------------------------------------------------------
// Store
// ---------------------------------------------------------------------------

pub struct Store {
    root: PathBuf,
    settings: Arc<Mutex<Settings>>,
    /// 工程 → 工作区索引（工程内容不进资料库时靠它定位）
    index: Arc<Mutex<Vec<IndexEntry>>>,
    /// 持有锁文件句柄直到 Store 释放
    _lock: fs::File,
}

impl Store {
    /// 打开（必要时创建）资料库并占用锁
    pub fn open(root: impl AsRef<Path>) -> Result<Store> {
        let root = root.as_ref().to_path_buf();
        for d in ["projects", "renders", "exports"] {
            fs::create_dir_all(root.join(d))?;
        }
        let lock_path = root.join("host.lock");
        let mut lock = fs::OpenOptions::new().create(true).write(true).open(&lock_path)?;
        if lock.try_lock().is_err() {
            let holder = fs::read_to_string(&lock_path).unwrap_or_default();
            return Err(StoreError::Locked(holder.trim().to_string()));
        }
        let _ = writeln!(lock, "{{\"pid\":{},\"started_at\":\"{}\"}}", std::process::id(), now().to_rfc3339());
        let _ = lock.flush();

        let settings_path = root.join("settings.json");
        let settings = if settings_path.exists() { read_json(&settings_path)? } else { Settings::default() };
        let index: Vec<IndexEntry> = read_json(&root.join("projects.index.json")).unwrap_or_default();
        let st = Store { root, settings: Arc::new(Mutex::new(settings)), index: Arc::new(Mutex::new(index)), _lock: lock };
        // 清理上次运行残留的一次性文件（渲染 / 导出 / 临时目录）；工程与版本不受影响
        st.cleanup_temp(3600);
        // 首次运行 / 升级：建立 MC3 自己的模型档案（只挑已具备 Key 的 provider）
        let need_profiles = st.settings.lock().unwrap().llm.profiles.is_empty();
        if need_profiles {
            let mut s = st.settings.lock().unwrap();
            if s.llm.configured() {
                // 已有手填配置：存成第一条档案，不覆盖
                s.llm.snapshot_profile("当前配置");
                drop(s);
                st.save_settings()?;
            } else {
                let seeds = mc_core::models::seed_profiles(12);
                for seed in &seeds {
                    let id = profile_id(&seed.provider, &seed.model);
                    if s.llm.profiles.iter().any(|p| p.id == id) {
                        continue;
                    }
                    s.llm.profiles.push(LlmProfile {
                        id,
                        name: seed.name.clone(),
                        provider: seed.provider.clone(),
                        api: seed.api.clone(),
                        endpoint: String::new(),
                        model: seed.model.clone(),
                        api_key: String::new(),
                        reasoning_effort: String::new(),
                    });
                }
                // 默认选 DSH 的默认模型，其次第一条
                let want = mc_core::models::dsh_overlay().default_model.map(|(p, m)| profile_id(&p, &m));
                let pick = want.and_then(|id| s.llm.profiles.iter().find(|p| p.id == id).cloned()).or_else(|| s.llm.profiles.first().cloned());
                if let Some(p) = pick {
                    s.llm.apply_profile(&p);
                }
                drop(s);
                st.save_settings()?;
            }
        }
        // 老版本 settings.json 没有权限字段：补成默认 bypass
        if st.settings.lock().unwrap().agent_permission.trim().is_empty() {
            st.settings.lock().unwrap().agent_permission = String::from("bypass");
            st.save_settings()?;
        }
        if st.settings.lock().unwrap().gateway_token.is_empty() {
            let tok = new_id("tok");
            st.settings.lock().unwrap().gateway_token = tok;
            st.save_settings()?;
        }
        // 旧版（或被旧版写回的）settings.json 里 stall_secs 可能是 0：按默认 300 秒补上并落盘
        if st.settings.lock().unwrap().llm.stall_secs == 0 {
            st.settings.lock().unwrap().llm.stall_secs = default_stall_secs();
            st.save_settings()?;
        }
        Ok(st)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn settings(&self) -> Settings {
        let mut s = self.settings.lock().unwrap().clone();
        if s.llm.stall_secs == 0 {
            s.llm.stall_secs = default_stall_secs();
        }
        s
    }

    pub fn update_settings<F: FnOnce(&mut Settings)>(&self, f: F) -> Result<Settings> {
        {
            let mut s = self.settings.lock().unwrap();
            f(&mut s);
        }
        self.save_settings()?;
        Ok(self.settings())
    }

    fn save_settings(&self) -> Result<()> {
        let s = self.settings.lock().unwrap().clone();
        write_atomic(&self.root.join("settings.json"), serde_json::to_string_pretty(&s).unwrap().as_bytes())?;
        Ok(())
    }

    fn save_index(&self) {
        let list = self.index.lock().unwrap().clone();
        if let Ok(buf) = serde_json::to_vec_pretty(&list) {
            let _ = write_atomic(&self.root.join("projects.index.json"), &buf);
        }
    }

    /// 工程所在工作区（空 = 旧版资料库 `projects/`）
    pub fn workspace_of(&self, id: &str) -> String {
        self.index.lock().unwrap().iter().find(|e| e.id == id).map(|e| e.workspace.clone()).unwrap_or_default()
    }

    fn project_dir(&self, id: &str) -> PathBuf {
        let ws = self.workspace_of(id);
        if ws.is_empty() {
            self.root.join("projects").join(id)
        } else {
            PathBuf::from(ws).join(".mc3").join("projects").join(id)
        }
    }

    /// 渲染 / 导出 / 临时文件目录：工程在工作区时放进 `<工作区>/.mc3/<kind>`，
    /// 旧版工程才退回资料库目录。
    pub fn artifact_dir(&self, project_id: &str, kind: &str) -> PathBuf {
        let ws = self.workspace_of(project_id);
        let dir = if ws.is_empty() { self.root.join(kind) } else { PathBuf::from(ws).join(".mc3").join(kind) };
        let _ = fs::create_dir_all(&dir);
        dir
    }

    /// 清理资料库根目录下的一次性文件（渲染 / 导出 / 临时目录），只删超过 `max_age_secs` 的。
    /// 工程内容不在这些目录里；工作区里的残留也一并清。
    pub fn cleanup_temp(&self, max_age_secs: u64) -> usize {
        let mut n = 0;
        let mut dirs = vec![self.root.join("renders"), self.root.join("exports"), self.root.join("tmp")];
        for e in self.index.lock().unwrap().iter() {
            if !e.workspace.is_empty() {
                let base = PathBuf::from(&e.workspace).join(".mc3");
                dirs.push(base.join("renders"));
                dirs.push(base.join("exports"));
                dirs.push(base.join("tmp"));
            }
        }
        let now = std::time::SystemTime::now();
        for dir in dirs {
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for entry in rd.flatten() {
                let p = entry.path();
                let Ok(meta) = entry.metadata() else { continue };
                let stale = meta.modified().ok().and_then(|m| now.duration_since(m).ok()).map(|d| d.as_secs() >= max_age_secs).unwrap_or(false);
                if !stale {
                    continue;
                }
                if meta.is_dir() {
                    if fs::remove_dir_all(&p).is_ok() {
                        n += 1;
                    }
                } else if fs::remove_file(&p).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    fn record_path(&self, id: &str) -> PathBuf {
        self.project_dir(id).join("project.json")
    }

    fn version_path(&self, project_id: &str, version_id: &str) -> PathBuf {
        self.project_dir(project_id).join("versions").join(format!("{version_id}.json"))
    }

    fn load_record(&self, id: &str) -> Result<ProjectRecord> {
        let p = self.record_path(id);
        if !p.exists() {
            return Err(StoreError::ProjectNotFound(id.into()));
        }
        read_json(&p)
    }

    fn save_record(&self, r: &ProjectRecord) -> Result<()> {
        write_atomic(&self.record_path(&r.id), serde_json::to_string_pretty(r).unwrap().as_bytes())?;
        Ok(())
    }

    /// 追加审计事件
    pub fn log_event(&self, kind: &str, data: &serde_json::Value) {
        let line = serde_json::json!({"time": now().to_rfc3339(), "kind": kind, "data": data});
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(self.root.join("events.jsonl")) {
            let _ = writeln!(f, "{line}");
        }
    }

    // ---------------- 项目 ----------------

    pub fn list_projects(&self) -> Result<Vec<ProjectRecord>> {
        let mut ids: Vec<String> = Vec::new();
        if let Ok(rd) = fs::read_dir(self.root.join("projects")) {
            for entry in rd.flatten() {
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    ids.push(entry.file_name().to_string_lossy().to_string());
                }
            }
        }
        let idx = self.index.lock().unwrap().clone();
        for e in &idx {
            if !ids.contains(&e.id) {
                ids.push(e.id.clone());
            }
        }
        let mut out = Vec::new();
        for id in ids {
            if let Ok(r) = self.load_record(&id) {
                out.push(r);
            }
        }
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(out)
    }

    /// 创建项目与初始版本
    pub fn create_project(&self, name: &str, project: Option<Project>, origin: &str) -> Result<(ProjectRecord, VersionRecord)> {
        self.create_project_in(name, project, origin, "")
    }

    /// 创建项目并指定工作区：工程文件（project.json / versions）写进 `<workspace>/.mc3/projects/<id>`，
    /// 资料库只保留索引。
    pub fn create_project_in(&self, name: &str, project: Option<Project>, origin: &str, workspace: &str) -> Result<(ProjectRecord, VersionRecord)> {
        let id = new_id("p");
        let ws = workspace.trim();
        let dir = if ws.is_empty() { self.root.join("projects").join(&id) } else { PathBuf::from(ws).join(".mc3").join("projects").join(&id) };
        fs::create_dir_all(dir.join("versions"))?;
        if !ws.is_empty() {
            self.index.lock().unwrap().retain(|e| e.id != id);
            self.index.lock().unwrap().push(IndexEntry { id: id.clone(), workspace: ws.to_string() });
            self.save_index();
        }
        let mut p = project.unwrap_or_else(|| Project::new(name));
        if !name.is_empty() {
            p.name = name.to_string();
        }
        let ts = now().to_rfc3339();
        let summary = VersionSummary {
            id: String::new(),
            label: "初始版本".into(),
            origin: origin.into(),
            created_at: ts.clone(),
            parent_id: None,
            note_count: p.note_count(),
            duration_ticks: p.song_end(),
        };
        let mut record = ProjectRecord {
            id: id.clone(),
            name: p.name.clone(),
            created_at: ts.clone(),
            updated_at: ts,
            current_version: String::new(),
            versions: vec![summary],
            workspace: ws.to_string(),
        };
        let v = self.write_version(&id, record.versions[0].clone(), None, p, None, None)?;
        record.current_version = v.id.clone();
        record.versions[0].id = v.id.clone();
        self.save_record(&record)?;
        Ok((self.load_record(&id)?, v))
    }

    fn write_version(
        &self,
        project_id: &str,
        summary: VersionSummary,
        parent_id: Option<String>,
        project: Project,
        command_id: Option<String>,
        changes: Option<serde_json::Value>,
    ) -> Result<VersionRecord> {
        let vid = new_id("v");
        let v = VersionRecord {
            id: vid.clone(),
            project_id: project_id.into(),
            label: summary.label,
            origin: summary.origin,
            created_at: summary.created_at,
            parent_id,
            command_id,
            project,
            changes,
        };
        write_atomic(&self.version_path(project_id, &vid), &serde_json::to_vec(&v).unwrap())?;
        Ok(v)
    }

    pub fn get_project(&self, id: &str) -> Result<ProjectRecord> {
        self.load_record(id)
    }

    pub fn get_version(&self, project_id: &str, version_id: &str) -> Result<VersionRecord> {
        let p = self.version_path(project_id, version_id);
        if !p.exists() {
            return Err(StoreError::VersionNotFound(version_id.into()));
        }
        read_json(&p)
    }

    /// 当前版本及其工程
    pub fn current(&self, project_id: &str) -> Result<(VersionRecord, Project)> {
        let r = self.load_record(project_id)?;
        let v = self.get_version(project_id, &r.current_version)?;
        let p = v.project.clone();
        Ok((v, p))
    }

    /// 保存新版本。
    ///
    /// * `base_version_id`：Some 时必须等于当前版本，否则 `Conflict`
    /// * `command_id`：相同编号的重发直接返回已写入的版本（幂等）
    pub fn save_version(
        &self,
        project_id: &str,
        base_version_id: Option<&str>,
        project: Project,
        label: &str,
        origin: &str,
        command_id: Option<&str>,
        changes: Option<serde_json::Value>,
    ) -> Result<VersionRecord> {
        let mut r = self.load_record(project_id)?;
        if let Some(cmd) = command_id {
            if let Some(existing) = self.find_by_command(project_id, cmd)? {
                return Ok(existing);
            }
        }
        let parent = r.current_version.clone();
        if let Some(base) = base_version_id {
            if base != parent {
                return Err(StoreError::Conflict { expected: base.into(), current: parent });
            }
        }
        let ts = Local::now().to_rfc3339();
        let summary = VersionSummary {
            id: String::new(),
            label: label.into(),
            origin: origin.into(),
            created_at: ts.clone(),
            parent_id: Some(parent.clone()),
            note_count: project.note_count(),
            duration_ticks: project.song_end(),
        };
        let parent_for_record = r.versions.last().map(|x| x.id.clone());
        let v = self.write_version(project_id, summary, parent_for_record, project, command_id.map(|s| s.to_string()), changes)?;
        r.current_version = v.id.clone();
        r.updated_at = ts;
        r.name = v.project.name.clone();
        r.versions.push(VersionSummary {
            id: v.id.clone(),
            label: v.label.clone(),
            origin: v.origin.clone(),
            created_at: v.created_at.clone(),
            parent_id: v.parent_id.clone(),
            note_count: v.project.note_count(),
            duration_ticks: v.project.song_end(),
        });
        self.save_record(&r)?;
        Ok(v)
    }

    fn find_by_command(&self, project_id: &str, command_id: &str) -> Result<Option<VersionRecord>> {
        let r = self.load_record(project_id)?;
        for s in r.versions.iter().rev() {
            if let Ok(v) = self.get_version(project_id, &s.id) {
                if v.command_id.as_deref() == Some(command_id) {
                    return Ok(Some(v));
                }
            }
        }
        Ok(None)
    }

    /// 把某个已存在版本设为当前版本（接受 / 回退）
    pub fn set_current(&self, project_id: &str, version_id: &str) -> Result<()> {
        let mut r = self.load_record(project_id)?;
        if !r.versions.iter().any(|v| v.id == version_id) {
            return Err(StoreError::VersionNotFound(version_id.into()));
        }
        r.current_version = version_id.into();
        r.updated_at = Local::now().to_rfc3339();
        self.save_record(&r)
    }

    /// 把旧版资料库里的工程迁移到工作区（工程文件搬走，资料库只留索引）
    pub fn relocate_project(&self, id: &str, workspace: &str) -> Result<()> {
        let ws = workspace.trim();
        if ws.is_empty() || !self.workspace_of(id).is_empty() {
            return Ok(());
        }
        let from = self.root.join("projects").join(id);
        let to = PathBuf::from(ws).join(".mc3").join("projects").join(id);
        if from.exists() {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            if to.exists() {
                fs::remove_dir_all(&to)?;
            }
            if fs::rename(&from, &to).is_err() {
                copy_dir_all(&from, &to)?;
                let _ = fs::remove_dir_all(&from);
            }
        }
        self.index.lock().unwrap().retain(|e| e.id != id);
        self.index.lock().unwrap().push(IndexEntry { id: id.to_string(), workspace: ws.to_string() });
        self.save_index();
        let mut rec = self.load_record(id)?;
        rec.workspace = ws.to_string();
        self.save_record(&rec)?;
        Ok(())
    }

    pub fn delete_project(&self, project_id: &str) -> Result<()> {
        let dir = self.project_dir(project_id);
        fs::remove_dir_all(&dir)?;
        self.index.lock().unwrap().retain(|e| e.id != project_id);
        self.save_index();
        Ok(())
    }

    pub fn renders_dir(&self) -> PathBuf {
        self.root.join("renders")
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.root.join("exports")
    }

    /// 最近事件（审计）
    pub fn recent_events(&self, limit: usize) -> Vec<serde_json::Value> {
        let mut out = Vec::new();
        if let Ok(text) = fs::read_to_string(self.root.join("events.jsonl")) {
            for line in text.lines().rev() {
                if out.len() >= limit {
                    break;
                }
                if let Ok(v) = serde_json::from_str(line) {
                    out.push(v);
                }
            }
        }
        out.reverse();
        out
    }

    /// 兼容：以 HashMap 形式返回版本索引（供工具输出）
    pub fn versions_map(&self, project_id: &str) -> Result<HashMap<String, VersionSummary>> {
        let r = self.load_record(project_id)?;
        Ok(r.versions.into_iter().map(|v| (v.id.clone(), v)).collect())
    }
}

/// 递归复制目录（跨盘迁移工程时 `fs::rename` 会失败）
fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// 默认资料库位置：`%APPDATA%\music-composer-iii\library`
pub fn default_library_dir() -> PathBuf {    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("music-composer-iii").join("library")
}

/// 不占锁地读取设置（命令行只读查询用；密钥只返回是否已设置）
pub fn read_settings(root: impl AsRef<Path>) -> serde_json::Value {
    let path = root.as_ref().join("settings.json");
    let s: Settings = read_json(&path).unwrap_or_default();
    let key_set = !s.llm.api_key.is_empty();
    serde_json::json!({
        "llm": {"endpoint": s.llm.endpoint, "model": s.llm.model, "api_key_set": key_set, "configured": s.llm.configured(), "temperature": s.llm.temperature, "max_steps": s.llm.max_steps, "timeout_secs": s.llm.timeout_secs, "reasoning_effort": s.llm.reasoning_effort, "stall_secs": s.llm.stall_secs},
        "default_mode": s.default_mode,
        "open_browser": s.open_browser,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_core::model::{Clip, Note, Track};

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc3-store-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample(name: &str) -> Project {
        let mut p = Project::new(name);
        let mut t = Track::new("piano", "钢琴", "#ff6b6b");
        let mut c = Clip::new(0, 1920);
        c.notes.push(Note::new(60, 0, 480, 100));
        t.clips.push(c);
        p.tracks.push(t);
        p
    }

    #[test]
    fn lifecycle_and_lock() {
        let dir = tmp();
        {
            let st = Store::open(&dir).unwrap();
            assert!(!st.settings().gateway_token.is_empty());
            let (rec, v1) = st.create_project("第一首", Some(sample("第一首")), "manual").unwrap();
            assert_eq!(rec.versions.len(), 1);
            assert_eq!(rec.current_version, v1.id);
            let (cur, p) = st.current(&rec.id).unwrap();
            assert_eq!(cur.id, v1.id);
            assert_eq!(p.name, "第一首");

            let mut p2 = p.clone();
            p2.bpm = 128.0;
            let v2 = st.save_version(&rec.id, Some(&v1.id), p2, "改速度", "agent", Some("cmd-1"), None).unwrap();
            assert_eq!(v2.parent_id.as_deref(), Some(v1.id.as_str()));
            // 幂等
            let again = st.save_version(&rec.id, Some(&v1.id), sample("x"), "重发", "agent", Some("cmd-1"), None).unwrap();
            assert_eq!(again.id, v2.id);
            // 冲突
            let err = st.save_version(&rec.id, Some(&v1.id), sample("x"), "冲突", "agent", Some("cmd-2"), None).unwrap_err();
            assert!(matches!(err, StoreError::Conflict { .. }));
            // 回退到 v1 再设回 v2
            st.set_current(&rec.id, &v1.id).unwrap();
            assert_eq!(st.current(&rec.id).unwrap().0.id, v1.id);
            st.set_current(&rec.id, &v2.id).unwrap();
            let list = st.list_projects().unwrap();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].versions.len(), 2);
            assert_eq!(st.versions_map(&rec.id).unwrap().len(), 2);
            assert!(st.recent_events(10).is_empty());
            // 第二个主机被锁
            assert!(matches!(Store::open(&dir), Err(StoreError::Locked(_))));
        }
        // 释放后可重新打开
        let st = Store::open(&dir).unwrap();
        assert_eq!(st.list_projects().unwrap().len(), 1);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn settings_roundtrip() {
        let dir = tmp();
        let st = Store::open(&dir).unwrap();
        st.update_settings(|s| {
            s.llm.endpoint = "https://example.invalid/v1".into();
            s.llm.model = "test-model".into();
            s.llm.api_key = "sk-test".into();
        })
        .unwrap();
        drop(st);
        let st2 = Store::open(&dir).unwrap();
        let s = st2.settings();
        assert!(s.llm.configured());
        assert_eq!(s.llm.api_key, "sk-test");
        assert_eq!(s.llm.max_steps, 12);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn projects_can_live_in_workspace() {
        let base = std::env::temp_dir().join(format!("mc3-store-ws-{}", mc_core::model::new_id()));
        let lib = base.join("lib");
        let ws = base.join("ws");
        let ws2 = base.join("ws2");
        let store = Store::open(&lib).unwrap();
        let (rec, _v) = store.create_project_in("工作区工程", None, "test", ws.to_str().unwrap()).unwrap();
        assert_eq!(rec.workspace, ws.to_string_lossy());
        let proj_file = ws.join(".mc3").join("projects").join(&rec.id).join("project.json");
        assert!(proj_file.exists(), "工程文件应写进工作区");
        assert!(!lib.join("projects").join(&rec.id).exists(), "资料库不应再存工程内容");

        // 索引持久化：重开资料库仍能列出 / 读取 / 保存版本
        drop(store);
        let store2 = Store::open(&lib).unwrap();
        let list = store2.list_projects().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, rec.id);
        store2.save_version(&rec.id, None, Project::new("新版本"), "测试", "test", None, None).unwrap();
        let versions = ws.join(".mc3").join("projects").join(&rec.id).join("versions");
        assert!(versions.read_dir().unwrap().count() >= 2);

        // 旧工程迁移（资料库 → 工作区）
        let (old, _) = store2.create_project("旧工程", None, "test").unwrap();
        assert!(lib.join("projects").join(&old.id).exists());
        store2.relocate_project(&old.id, ws2.to_str().unwrap()).unwrap();
        assert!(ws2.join(".mc3").join("projects").join(&old.id).join("project.json").exists());
        assert!(!lib.join("projects").join(&old.id).exists());
        assert_eq!(store2.workspace_of(&old.id), ws2.to_string_lossy());

        store2.delete_project(&old.id).unwrap();
        assert!(!ws2.join(".mc3").join("projects").join(&old.id).exists());
        drop(store2);
        fs::remove_dir_all(&base).ok();
    }
}

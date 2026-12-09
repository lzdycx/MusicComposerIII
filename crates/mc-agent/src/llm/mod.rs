//! 大模型路由：按 provider 选接口（OpenAI / Anthropic / Google / Responses）+ 工具循环。
//!
//! * 模型与接口类型来自 `mc_core::models`（与 DSH 同一份清单，见 `resources/models/catalog.json`）；
//! * 请求 / 响应的协议差异在 [`wire`] 里翻译，循环内部始终是 OpenAI 风格的 messages；
//! * 与 Ⅱ 的 `router.mjs` 相同的契约：`tool_choice: auto`、非流式、工具结果以 JSON 回填，
//!   最终无 tool_calls 时返回文本；超过最大轮数报 `MAX_STEPS`。

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::jobs::Job;
use crate::prompts;
use crate::registry::{dispatch, ToolContext};
use crate::tools;

pub mod wire;

/// [`LlmClient::step_observed`] 的观察方：哪些任务的取消标志要盯着、多久没有输出算卡住
#[derive(Clone, Default)]
pub struct Observer {
    pub jobs: Vec<Arc<Job>>,
    pub stall: Duration,
    /// 走流式（有增量可以观察，无响应判定按 `stall` 算）；false = 非流式一轮补全（只能靠取消打断，无响应判定放宽到 3 倍且不少于 15 分钟）
    pub streaming: bool,
}

impl Observer {
    /// 盯一个任务，流式请求；`stall` 为 0 时用设置里的 `stall_secs`
    pub fn of(job: Arc<Job>) -> Observer {
        Observer { jobs: vec![job], stall: Duration::ZERO, streaming: true }
    }
    /// 非流式（Router 工具循环：网关不一定支持 SSE，沿用一轮补全）
    pub fn non_streaming(mut self) -> Observer {
        self.streaming = false;
        self
    }
    /// 同时盯父任务：父任务被取消时嵌套任务也立刻停下
    pub fn with_parent(mut self, parent: Option<Arc<Job>>) -> Observer {
        if let Some(p) = parent {
            self.jobs.push(p);
        }
        self
    }
    pub fn stall_secs(mut self, secs: u64) -> Observer {
        self.stall = Duration::from_secs(secs);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct LlmConfig {
    /// provider id（如 `deepseek` / `ustc` / `opencode-go`），空表示自定义
    pub provider: String,
    /// 接口类型覆盖（空则按目录推断）
    pub api: String,
    /// 接口地址（空则用 provider 的 baseUrl；也可直接写完整端点）
    pub endpoint: String,
    pub model: String,
    pub api_key: String,
    pub temperature: f64,
    pub max_steps: u32,
    /// 只用于设置里的连通性测试；模型请求本身没有响应超时
    pub timeout_secs: u64,
    /// 思考强度：空 = provider 默认；none / low / medium / high（按四种协议映射，网关不认时自动去掉重试）
    pub reasoning_effort: String,
    /// 无响应判定：流式请求连续这么多秒没有任何输出（思考 / 正文 / 工具参数增量）就判定卡住；0 = 用默认 300 秒
    pub stall_secs: u64,
}

/// 解析后的实际调用参数
#[derive(Debug, Clone, Default)]
pub struct Resolved {
    pub provider: String,
    pub api: String,
    pub base: String,
    pub model: String,
    pub key: String,
    pub max_tokens: u64,
    pub reasoning_effort: String,
}

impl LlmConfig {
    pub fn resolve(&self) -> Resolved {
        let cat = mc_core::models::Catalog::installed();
        let provider = cat.provider(&self.provider);
        let model_info = provider.and_then(|p| p.model(&self.model));
        let api = if !self.api.trim().is_empty() {
            self.api.trim().to_string()
        } else if let (Some(p), Some(m)) = (provider, model_info) {
            p.api_of(m)
        } else {
            "openai-completions".to_string()
        };
        let base = if !self.endpoint.trim().is_empty() {
            self.endpoint.trim().to_string()
        } else {
            provider.map(|p| p.base_url.clone()).unwrap_or_default()
        };
        let key = match provider {
            Some(p) => mc_core::models::key_for(p, &self.api_key, &mc_core::models::known_keys()),
            None => self.api_key.trim().to_string(),
        };
        Resolved {
            provider: provider.map(|p| p.id.clone()).unwrap_or_else(|| self.provider.clone()),
            api,
            base,
            model: self.model.trim().to_string(),
            key,
            max_tokens: model_info.map(|m| m.max_tokens).unwrap_or(0),
            reasoning_effort: wire::normalize_effort(&self.reasoning_effort),
        }
    }

    pub fn configured(&self) -> bool {
        let r = self.resolve();
        !r.base.is_empty() && !r.model.is_empty()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LlmError {
    pub code: &'static str,
    pub message: String,
}

impl LlmError {
    pub fn new(code: &'static str, message: impl Into<String>) -> LlmError {
        LlmError { code, message: message.into() }
    }
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}：{}", self.code, self.message)
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RouterResult {
    pub final_text: String,
    pub model: String,
    pub provider: String,
    pub api: String,
    pub steps: Vec<Value>,
    pub rounds: u32,
    /// 被守卫拦截的越界调用次数（指定音轨编辑：试图改别的轨道）
    pub blocked: usize,
}

/// 工具调用守卫：返回 Err 时以错误回填给模型
pub type Guard = Box<dyn Fn(&str, &Value) -> Result<(), String> + Send + Sync>;

#[derive(Clone)]
pub struct LlmClient {
    pub cfg: LlmConfig,
    /// 每会话标识：OpenCode 等网关要求带上（x-opencode-session）
    session: String,
}

impl LlmClient {
    pub fn new(cfg: LlmConfig) -> LlmClient {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let session = format!("mc3-{}-{nanos:x}", std::process::id());
        LlmClient { cfg, session }
    }

    fn redact(&self, s: String, key: &str) -> String {
        if key.is_empty() {
            s
        } else {
            s.replace(key, "[已隐藏]")
        }
    }

    /// 构造请求（含身份头与思考强度字段）；地址只允许 http / https
    fn build(&self, resolved: &Resolved, messages: &[Value], tools: &[Value]) -> Result<wire::Request, LlmError> {
        if !self.cfg.configured() {
            return Err(LlmError::new("LLM_NOT_CONFIGURED", "尚未选择大模型（provider / model）或缺少接口地址"));
        }
        let mut req = wire::build_for(&resolved.provider, &self.session, &resolved.api, &resolved.base, &resolved.model, &resolved.key, messages, tools, self.cfg.temperature, resolved.max_tokens).map_err(|e| LlmError::new("LLM_CONFIG", e))?;
        if !(req.url.starts_with("http://") || req.url.starts_with("https://")) {
            return Err(LlmError::new("LLM_CONFIG", "大模型接口只支持 http 或 https"));
        }
        wire::apply_reasoning(&mut req, &resolved.api, &resolved.reasoning_effort);
        Ok(req)
    }

    /// 这个网关是否已经表明不认思考强度字段（进程内记住，之后不再发）
    fn reasoning_rejected(&self, resolved: &Resolved) -> bool {
        static REJECTED: Mutex<Option<HashMap<String, ()>>> = Mutex::new(None);
        let key = format!("{}|{}", resolved.api, resolved.base);
        let mut map = REJECTED.lock().unwrap_or_else(|e| e.into_inner());
        map.get_or_insert_with(HashMap::new).contains_key(&key)
    }

    /// 记下「这个网关不认思考强度字段」
    fn mark_reasoning_rejected(&self, resolved: &Resolved) {
        static REJECTED: Mutex<Option<HashMap<String, ()>>> = Mutex::new(None);
        let key = format!("{}|{}", resolved.api, resolved.base);
        let mut map = REJECTED.lock().unwrap_or_else(|e| e.into_inner());
        map.get_or_insert_with(HashMap::new).insert(key, ());
    }

    /// 非流式请求。`overall` 为总超时（只有连通性测试用）；Agent 任务传 `None`——
    /// 长上下文下模型可能先思考几分钟，任何响应超时都会把正常等待判成失败。
    fn post(&self, resolved: &Resolved, messages: &[Value], tools: &[Value], overall: Option<Duration>) -> Result<wire::Step, LlmError> {
        let mut req = self.build(resolved, messages, tools)?;
        if resolved.reasoning_effort.is_empty() || self.reasoning_rejected(resolved) {
            wire::strip_reasoning(&mut req, &resolved.api);
        }
        match self.send_json(&req, overall) {
            Ok(data) => self.parse(resolved, data),
            Err(LlmError { code: "LLM_ERROR", message }) if message.contains("HTTP 400") && !resolved.reasoning_effort.is_empty() && !self.reasoning_rejected(resolved) => {
                // 多数兼容网关会忽略未知字段，但有些会 400：去掉思考强度字段再来一次
                eprintln!("大模型网关不接受思考强度字段（{}），已改为不发送", resolved.api);
                self.mark_reasoning_rejected(resolved);
                wire::strip_reasoning(&mut req, &resolved.api);
                let data = self.send_json(&req, overall)?;
                self.parse(resolved, data)
            }
            Err(e) => Err(e),
        }
    }

    fn send_json(&self, req: &wire::Request, overall: Option<Duration>) -> Result<Value, LlmError> {
        let resolved = self.cfg.resolve();
        let mut call = ureq::post(&req.url);
        if let Some(t) = overall {
            call = call.timeout(t);
        }
        for (k, v) in &req.headers {
            call = call.set(k, v);
        }
        let resp = call.send_json(&req.body).map_err(|e| match e {
            ureq::Error::Status(code, r) => {
                let detail = r.into_string().unwrap_or_default();
                LlmError::new("LLM_ERROR", self.redact(format!("{} 接口返回 HTTP {code}：{}", resolved.api, detail.chars().take(400).collect::<String>()), &resolved.key))
            }
            other => LlmError::new("LLM_ERROR", self.redact(format!("大模型请求失败：{other}"), &resolved.key)),
        })?;
        let data: Value = resp.into_json().map_err(|e| LlmError::new("LLM_ERROR", format!("大模型接口返回的不是 JSON：{e}")))?;
        if !data.is_object() {
            return Err(LlmError::new("LLM_ERROR", "大模型接口返回格式不正确"));
        }
        Ok(data)
    }

    fn parse(&self, resolved: &Resolved, data: Value) -> Result<wire::Step, LlmError> {
        wire::parse(&resolved.api, &data).map_err(|e| LlmError::new("LLM_ERROR", format!("{} 响应解析失败：{e}", resolved.api)))
    }

    /// 一轮补全（非流式）
    pub fn step(&self, messages: &[Value], tools: &[Value]) -> Result<wire::Step, LlmError> {
        let resolved = self.cfg.resolve();
        self.post(&resolved, messages, tools, None)
    }

    /// 一轮补全（流式）：openai-completions 走 SSE，其它接口回落到非流式。
    /// 请求本身不设响应超时；`cancel` 在每收到一行数据时检查，主线程另有 150ms 的独立轮询。
    /// `streaming` 让观察方知道当前是否还有增量可等（回落到非流式后无响应判定要放宽）。
    pub fn step_stream(&self, messages: &[Value], tools: &[Value], on_delta: &mut dyn FnMut(wire::Delta), cancel: &dyn Fn() -> bool) -> Result<wire::Step, LlmError> {
        let flag = std::sync::atomic::AtomicBool::new(true);
        self.step_stream_flagged(messages, tools, on_delta, cancel, &flag)
    }

    /// 一轮补全（流式）：四种协议都走 SSE（openai-completions / anthropic-messages / google-generative-ai / openai-responses），
    /// 网关不支持流式时回落到非流式。
    pub fn step_stream_flagged(&self, messages: &[Value], tools: &[Value], on_delta: &mut dyn FnMut(wire::Delta), cancel: &dyn Fn() -> bool, streaming: &std::sync::atomic::AtomicBool) -> Result<wire::Step, LlmError> {
        use std::sync::atomic::Ordering;
        let resolved = self.cfg.resolve();
        {
            let stream_fn = |req: wire::Request, on_delta: &mut dyn FnMut(wire::Delta), cancel: &dyn Fn() -> bool| -> Result<wire::Step, String> {
                match resolved.api.as_str() {
                    "anthropic-messages" => wire::stream_anthropic(req, on_delta, cancel),
                    "google-generative-ai" => wire::stream_google(req, on_delta, cancel),
                    "openai-responses" => wire::stream_responses(req, on_delta, cancel),
                    _ => wire::stream_openai(req, on_delta, cancel),
                }
            };
            let mut req = self.build(&resolved, messages, tools)?;
            if resolved.reasoning_effort.is_empty() || self.reasoning_rejected(&resolved) {
                wire::strip_reasoning(&mut req, &resolved.api);
            }
            match stream_fn(req.clone(), on_delta, cancel) {
                Ok(step) => return Ok(step),
                Err(e) => {
                    if e.contains("任务已取消") {
                        return Err(LlmError::new("CANCELLED", "任务已取消"));
                    }
                    // 网关不认思考强度字段：去掉再流式一次
                    if e.contains("HTTP 400") && !resolved.reasoning_effort.is_empty() && !self.reasoning_rejected(&resolved) {
                        eprintln!("大模型网关不接受思考强度字段（{}），已改为不发送", resolved.api);
                        self.mark_reasoning_rejected(&resolved);
                        wire::strip_reasoning(&mut req, &resolved.api);
                        match stream_fn(req, on_delta, cancel) {
                            Ok(step) => return Ok(step),
                            Err(e2) => {
                                if e2.contains("任务已取消") {
                                    return Err(LlmError::new("CANCELLED", "任务已取消"));
                                }
                                let soft = e2.contains("stream") || e2.contains("400") || e2.contains("404");
                                if !soft {
                                    return Err(LlmError::new("LLM_ERROR", format!("流式请求失败：{e2}")));
                                }
                            }
                        }
                    } else {
                        // 有些网关不支持 stream，直接回落一次非流式
                        let soft = e.contains("stream") || e.contains("400") || e.contains("404") || e.contains("generateContent") || e.contains("Not Found");
                        if !soft {
                            return Err(LlmError::new("LLM_ERROR", format!("流式请求失败：{e}")));
                        }
                    }
                }
            }
        }
        streaming.store(false, Ordering::Relaxed);
        self.post(&resolved, messages, tools, None)
    }

    /// 一轮补全，由观察方盯着：请求在独立线程里跑，这里每 150ms 检查一次
    /// * 取消：`obs.jobs` 里任何一个任务被标记取消 → 立刻返回（并把取消传播给其余任务）；
    /// * 无响应：流式请求连续 `stall` 秒没有任何增量（思考 / 正文 / 工具参数）→ 判定卡住；
    ///   回落到非流式后没有增量可看，放宽到 3 倍且不少于 15 分钟。
    /// 线程本身不设 socket 超时，所以正常的「先思考几分钟」不会被误判。
    pub fn step_observed<F>(&self, messages: &[Value], tools: &[Value], on_delta: F, obs: &Observer) -> Result<wire::Step, LlmError>
    where
        F: FnMut(wire::Delta) + Send + 'static,
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc;
        // 旧版 settings.json 没有 stall_secs（反序列化成 0）：按默认 300 秒算，再夹到 30 秒 – 1 小时
        let stall = if obs.stall.is_zero() { Duration::from_secs(if self.cfg.stall_secs == 0 { 300 } else { self.cfg.stall_secs.clamp(30, 3600) }) } else { obs.stall };
        let non_stream_limit = Duration::from_secs((stall.as_secs() * 3).max(900));
        let (tx, rx) = mpsc::channel::<Result<wire::Step, LlmError>>();
        let client = self.clone();
        let messages2 = messages.to_vec();
        let tools2 = tools.to_vec();
        let activity = std::sync::Arc::new(Mutex::new(std::time::Instant::now()));
        let streaming = std::sync::Arc::new(AtomicBool::new(true));
        let saw_output = std::sync::Arc::new(AtomicBool::new(false));
        let jobs = obs.jobs.clone();
        let act2 = activity.clone();
        let cancel_flag = jobs.clone();
        let stream_flag = streaming.clone();
        let seen2 = saw_output.clone();
        let use_stream = obs.streaming;
        std::thread::Builder::new()
            .name("mc3-llm-step".into())
            .spawn(move || {
                if !use_stream {
                    stream_flag.store(false, Ordering::Relaxed);
                }
                let r = if use_stream {
                    let mut on_delta = on_delta;
                    let mut sink = move |d: wire::Delta| {
                        *act2.lock().unwrap_or_else(|e| e.into_inner()) = std::time::Instant::now();
                        seen2.store(true, Ordering::Relaxed);
                        on_delta(d);
                    };
                    let cancel = move || cancel_flag.iter().any(|j| j.is_cancelled());
                    client.step_stream_flagged(&messages2, &tools2, &mut sink, &cancel, &stream_flag)
                } else {
                    client.step(&messages2, &tools2)
                };
                let _ = tx.send(r);
            })
            .map_err(|e| LlmError::new("LLM_ERROR", format!("无法启动模型线程：{e}")))?;
        let mut last_heartbeat = std::time::Instant::now();
        loop {
            if let Some(j) = jobs.iter().find(|j| j.is_cancelled()) {
                let _ = j;
                for job in &jobs {
                    job.cancel();
                }
                return Err(LlmError::new("CANCELLED", "任务已取消"));
            }
            match rx.recv_timeout(Duration::from_millis(150)) {
                Ok(r) => return r,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(LlmError::new("LLM_ERROR", "模型线程异常退出")),
            }
            let idle = activity.lock().unwrap_or_else(|e| e.into_inner()).elapsed();
            // 流式：已经有输出过就按 stall 算；还没等到第一个字节（模型在思考 / 网关在排队）放宽到 2 倍。
            // 非流式回落：没有增量可看，放宽到 3 倍且不少于 15 分钟。
            let limit = if streaming.load(Ordering::Relaxed) {
                if saw_output.load(Ordering::Relaxed) { stall } else { stall * 2 }
            } else {
                non_stream_limit
            };
            if idle > limit {
                return Err(LlmError::new("LLM_STALLED", format!("模型连续 {} 秒没有任何输出，判定为无响应（正常的长思考会持续输出思考增量；可在设置里调整「无响应判定」秒数）", limit.as_secs())));
            }
            // 等待期间每 30 秒记一条心跳：面板上看得出任务还活着、已经等了多久，而不是「卡在某一步」
            if idle >= Duration::from_secs(30) && last_heartbeat.elapsed() >= Duration::from_secs(30) {
                last_heartbeat = std::time::Instant::now();
                if let Some(job) = jobs.first() {
                    job.log("info", format!("等待模型响应中…（已 {} 秒没有新输出，{} 秒后判定无响应）", idle.as_secs(), limit.as_secs().saturating_sub(idle.as_secs())));
                }
            }
        }
    }
    /// 连通性测试：发送一条极短消息（唯一保留总超时的调用：用户在设置里等着结果）
    pub fn test(&self) -> Result<Value, LlmError> {
        let resolved = self.cfg.resolve();
        let step = self.post(&resolved, &[json!({"role": "user", "content": "回复“OK”两个字母即可。"})], &[], Some(Duration::from_secs(self.cfg.timeout_secs.clamp(5, 600))))?;
        Ok(json!({
            "ok": true,
            "provider": resolved.provider,
            "api": resolved.api,
            "model": if step.model.is_empty() { resolved.model } else { step.model },
            "reply": step.text.chars().take(80).collect::<String>(),
            "usage": step.usage,
        }))
    }

    /// 当前会请求的地址（诊断用）
    pub fn url(&self) -> String {
        let r = self.cfg.resolve();
        wire::build(&r.api, &r.base, &r.model, "", &[], &[], 0.0, 0).map(|q| q.url).unwrap_or_default()
    }
}

fn assistant_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().map(|p| p.as_str().map(|s| s.to_string()).unwrap_or_else(|| p["text"].as_str().unwrap_or("").to_string())).collect(),
        _ => String::new(),
    }
}

fn parse_args(raw: &Value) -> Result<Value, String> {
    match raw {
        Value::Null => Ok(json!({})),
        Value::String(s) => serde_json::from_str::<Value>(s).map_err(|_| "工具参数不是合法 JSON".to_string()).and_then(|v| if v.is_object() { Ok(v) } else { Err("工具参数必须是 JSON 对象".into()) }),
        Value::Object(_) => Ok(raw.clone()),
        _ => Err("工具参数必须是 JSON 对象".into()),
    }
}

/// 工具结果里单个大字段（乐谱 / 工程）允许的上限：单轨按小节段读取的结果必须能完整到达模型，
/// 否则模型「看不到音符明细」就只能放弃（曾经的失败：134 小节的和弦轨被整个省略）。
const COMPACT_FIELD_LIMIT: usize = 60_000;
/// 工具结果里数组允许的上限（音符列表动辄几百条，不能按 12 条截断）
const COMPACT_ARRAY_ITEMS: usize = 600;
const COMPACT_ARRAY_LIMIT: usize = 60_000;

/// 压缩过大的工具结果：先去掉整谱 / 整工程，再截断长数组。
/// 阈值放得比较宽：工具自身（`music_projects` 的 track_id + bars）已经控制了输出大小，这里只是兜底。
pub fn compact_result(v: &Value, limit: usize) -> Value {
    let text = v.to_string();
    if text.len() <= limit {
        return v.clone();
    }
    let mut c = v.clone();
    if let Some(obj) = c.as_object_mut() {
        for key in ["project_json", "project", "score", "analysis", "changes"] {
            if let Some(big) = obj.get(key) {
                if big.to_string().len() > COMPACT_FIELD_LIMIT {
                    let summary = json!({"omitted": true, "bytes": big.to_string().len(), "hint": "内容过长已省略；请按轨、按小节段读取：music_projects(project_id, track_id, bars=[起, 止])，每次不超过 32 小节；变更摘要可用 music_agent_jobs 查看"});
                    obj.insert(key.to_string(), summary);
                }
            }
        }
        for val in obj.values_mut() {
            if let Some(arr) = val.as_array_mut() {
                if arr.len() > COMPACT_ARRAY_ITEMS && serde_json::to_string(&*arr).map(|s| s.len()).unwrap_or(0) > COMPACT_ARRAY_LIMIT {
                    let n = arr.len();
                    arr.truncate(COMPACT_ARRAY_ITEMS);
                    *val = json!({"items": arr, "truncated": true, "total": n});
                }
            }
        }
    }
    let mut text = c.to_string();
    if text.len() > limit * 2 {
        text.truncate(limit * 2);
        text.push_str("…（已截断）");
        return json!({"truncated_text": text});
    }
    c
}

/// 把 defaults 中缺失（或为 null）的键补进工具参数
fn fill_defaults(args: &mut Value, defaults: &Value) {
    let (Value::Object(map), Value::Object(def)) = (&mut *args, defaults) else { return };
    for (k, v) in def {
        if v.is_null() {
            continue;
        }
        match map.get(k) {
            Some(Value::Null) | None => {
                map.insert(k.clone(), v.clone());
            }
            _ => {}
        }
    }
}
pub struct Router<'a> {
    pub ctx: &'a Arc<ToolContext>,
    pub llm: LlmClient,
    /// 本循环自己的任务（取消标志 / 进度）；父任务（调用它的内核任务）也会被一起盯着
    pub job: Arc<Job>,
    pub parent: Option<Arc<Job>>,
    pub mode: &'a str,
    /// 允许的工具；None = 全部
    pub allowed: Option<HashSet<&'static str>>,
    pub guard: Option<Guard>,
    pub subagent: bool,
    /// 模型漏填时补上的默认参数（如当前 project_id）；只补缺失的键
    pub defaults: Value,
}

impl<'a> Router<'a> {
    fn allowed(&self, name: &str) -> bool {
        self.allowed.as_ref().map(|a| a.contains(name)).unwrap_or(true)
    }

    /// 运行工具循环直到模型给出最终文本。
    /// 每一轮请求都走 [`LlmClient::step_observed`]：嵌套在工具里同步运行时，用户点「停止」也能在 150ms 内打断。
    pub fn run(&self, instruction: &str) -> Result<RouterResult, LlmError> {
        let system = prompts::router_system_prompt(self.mode, self.subagent);
        let mut messages: Vec<Value> = vec![json!({"role": "system", "content": system}), json!({"role": "user", "content": instruction})];
        let catalog = tools::tool_specs();
        let tool_defs: Vec<Value> = catalog.iter().filter(|t| self.allowed(t.name)).map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.input_schema}})).collect();
        let resolved = self.llm.cfg.resolve();
        let mut steps: Vec<Value> = Vec::new();
        let mut blocked = 0usize;
        let mut model = resolved.model.clone();
        let mut saved = false;
        let mut nudges = 0u32;
        let max_steps = self.llm.cfg.max_steps.clamp(1, 40);
        let observer = Observer::of(self.job.clone()).with_parent(self.parent.clone());
        for round in 0..max_steps {
            if self.job.is_cancelled() {
                return Err(LlmError::new("CANCELLED", "任务已取消"));
            }
            self.job.log("info", format!("第 {}/{} 轮：请求 {} · {}（{}）{}", round + 1, max_steps, resolved.provider, resolved.model, resolved.api, if resolved.reasoning_effort.is_empty() { String::new() } else { format!(" · 思考强度 {}", resolved.reasoning_effort) }));
            let step = self.llm.step_observed(&messages, &tool_defs, |_d| {}, &observer)?;
            if !step.model.is_empty() {
                model = step.model.clone();
            }
            if step.tool_calls.is_empty() {
                let text = if !step.text.is_empty() { step.text } else { assistant_text(&Value::Null) };
                // 模型只回了文字、一个字都没写进工程（常见：工具结果被省略后就「请用户提供 JSON」）：
                // 提醒一次——它只能靠工具拿数据，读不到就按小节段读，然后再写。只在指定音轨编辑里提醒
                //（compose / polish 的嵌套循环里只回文字可能是正常收尾）。
                if !saved && nudges == 0 && blocked == 0 && self.mode == "edit_track" {
                    nudges += 1;
                    self.job.log("warn", "模型没有保存任何修改，提醒它：不能向用户索要数据，按小节段读取后分段改写");
                    messages.push(json!({"role": "assistant", "content": text}));
                    messages.push(json!({"role": "user", "content": "你还没有保存任何修改。你不能要求用户提供乐谱 JSON 或任何数据——只能通过工具读取；工具结果被省略或只给了一段，就用 music_projects(project_id, track_id, bars=[起, 止]) 按小节段读取（每段 ≤ 32 小节，按返回的 next_bars 继续），再用 music_put_track(project_id, track={id, events}, bars=[起, 止]) 分段改写；换音色 / 移调 / 力度这类可解析的编辑直接用 music_edit_track(project_id, track_id, instruction)。现在就调用写操作工具，不要再只回复文字。"}));
                    continue;
                }
                return Ok(RouterResult { final_text: text, model, provider: resolved.provider.clone(), api: resolved.api.clone(), steps, rounds: round as u32 + 1, blocked });
            }
            let tool_calls: Vec<Value> = step
                .tool_calls
                .iter()
                .map(|c| {
                    json!({
                        "id": c.id,
                        "type": "function",
                        "function": {"name": c.name, "arguments": c.arguments.to_string()},
                    })
                })
                .collect();
            let mut assistant = json!({"role": "assistant", "content": if step.text.is_empty() { Value::Null } else { json!(step.text) }});
            assistant["tool_calls"] = json!(tool_calls);
            messages.push(assistant);
            for (ci, call) in step.tool_calls.iter().enumerate() {
                if self.job.is_cancelled() {
                    return Err(LlmError::new("CANCELLED", "任务已取消"));
                }
                let tool_name = call.name.clone();
                let call_id = if call.id.is_empty() { format!("call_{}_{ci}", steps.len()) } else { call.id.clone() };
                let outcome: Result<Value, String> = (|| {
                    if tool_name.is_empty() {
                        return Err("工具调用缺少名称".into());
                    }
                    if !self.allowed(&tool_name) {
                        return Err(format!("当前模式不允许使用 {tool_name}"));
                    }
                    let mut args = parse_args(&json!(call.arguments))?;
                    // 模型漏填的默认参数（例如当前 project_id）在此补齐，避免误建新项目
                    fill_defaults(&mut args, &self.defaults);
                    if let Some(g) = &self.guard {
                        if let Err(e) = g(&tool_name, &args) {
                            // 越界调用：计入拦截次数并显式告警（错误仍回填给模型，不写盘）
                            blocked += 1;
                            self.job.log("warn", format!("拦截越界调用 {tool_name}：{e}"));
                            return Err(e);
                        }
                    }
                    self.job.log_step("tool", format!("调用 {} {}", tool_name, brief_args(&args)), Some(json!({"tool": tool_name, "args": args})));
                    let result = dispatch(self.ctx, &tool_name, args.clone()).map_err(|e| e.to_string())?;
                    if crate::harness::result_changed_project(&tool_name, &result) {
                        saved = true;
                    }
                    let compact = compact_result(&result, 48_000);
                    self.job.log_step("tool", format!("{} 完成", tool_name), Some(json!({"tool": tool_name, "ok": true})));
                    Ok(compact)
                })();
                let (content, step) = match outcome {
                    Ok(result) => (result.clone(), json!({"tool": tool_name, "ok": true, "result_summary": summarize(&result)})),
                    Err(e) => (json!({"error": e}), json!({"tool": tool_name, "ok": false, "error": e})),
                };
                self.job.log_step("tool", format!("{} {}", tool_name, if step["ok"].as_bool().unwrap_or(false) { "✓".into() } else { format!("✗ {}", step["error"].as_str().unwrap_or("")) }), Some(step.clone()));
                steps.push(step);
                messages.push(json!({"role": "tool", "tool_call_id": call_id, "content": content.to_string()}));
            }
        }
        Err(LlmError::new("MAX_STEPS", format!("路由超过最大工具轮数（{max_steps}）")))
    }
}

fn brief_args(args: &Value) -> String {
    let s = args.to_string();
    if s.len() > 160 {
        format!("{}…", s.chars().take(160).collect::<String>())
    } else {
        s
    }
}

fn summarize(v: &Value) -> Value {
    if let Some(obj) = v.as_object() {
        let mut out = serde_json::Map::new();
        for (k, val) in obj {
            let vs = val.to_string();
            out.insert(k.clone(), if vs.len() > 200 { json!({"bytes": vs.len()}) } else { val.clone() });
        }
        return Value::Object(out);
    }
    v.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_compact() {
        assert_eq!(parse_args(&Value::Null).unwrap(), json!({}));
        assert_eq!(parse_args(&json!("{}")).unwrap(), json!({}));
        assert!(parse_args(&json!("not json")).is_err());
        assert!(parse_args(&json!("[1]")).is_err());
        assert!(parse_args(&json!(5)).is_err());
        assert_eq!(assistant_text(&json!([{"type": "text", "text": "a"}, "b"])), "ab");
        let big = json!({"score": {"x": "y".repeat(5000)}, "tracks": (0..40).map(|i| json!({"i": i, "pad": "p".repeat(100)})).collect::<Vec<_>>(), "version_id": "v1"});
        // 单轨按小节段读取的结果（几千字符的乐谱、几十条音符）必须完整保留：不能因为总长超过 limit 就把乐谱省略掉
        let c = compact_result(&big, 8000);
        assert_eq!(c["score"]["x"].as_str().unwrap().len(), 5000, "几千字符的乐谱要原样保留");
        assert_eq!(c["tracks"].as_array().unwrap().len(), 40, "几十条音符 / 摘要不截断");
        assert_eq!(c["version_id"], "v1");
        // 真的过大（整谱 > 60 KB、数组 > 600 条）才省略 / 截断，并提示按小节段读取
        let huge = json!({"score": {"x": "y".repeat(70_000)}, "events": (0..700).map(|i| json!({"i": i, "pad": "p".repeat(100)})).collect::<Vec<_>>(), "version_id": "v1"});
        let c = compact_result(&huge, 100_000);
        assert_eq!(c["score"]["omitted"], true);
        assert!(c["score"]["hint"].as_str().unwrap().contains("bars=[起, 止]"));
        assert_eq!(c["events"]["truncated"], true);
        assert_eq!(c["events"]["total"], 700);
        assert_eq!(c["version_id"], "v1");
        let small = json!({"a": 1});
        assert_eq!(compact_result(&small, 100), small);
    }

    #[test]
    fn resolve_uses_catalog() {
        // 内置 provider：接口与 baseUrl 都来自目录
        let cfg = LlmConfig { provider: "deepseek".into(), model: "deepseek-flash".into(), ..Default::default() };
        let r = cfg.resolve();
        assert_eq!(r.api, "openai-completions");
        assert!(r.base.contains("deepseek.com"));
        assert!(cfg.configured());
        // 显式 endpoint / api 覆盖目录
        let cfg = LlmConfig { provider: "deepseek".into(), model: "m".into(), endpoint: "https://example.invalid/v1".into(), api: "anthropic-messages".into(), ..Default::default() };
        let r = cfg.resolve();
        assert_eq!(r.api, "anthropic-messages");
        assert_eq!(r.base, "https://example.invalid/v1");
        // 未知 provider：只能用显式 endpoint
        let cfg = LlmConfig { provider: "nope".into(), model: "m".into(), ..Default::default() };
        assert!(!cfg.configured());
        let cfg = LlmConfig { provider: "nope".into(), model: "m".into(), endpoint: "http://127.0.0.1:9".into(), ..Default::default() };
        assert!(cfg.configured());
        assert_eq!(cfg.resolve().api, "openai-completions");
        // 空配置直接报错
        let err = LlmClient::new(LlmConfig::default()).step(&[], &[]).unwrap_err();
        assert_eq!(err.code, "LLM_NOT_CONFIGURED");
    }

    #[test]
    fn router_runs_against_mock_server() {
        use std::io::{BufRead, BufReader, Write};
        // 极简 mock：第一次返回 music_status 工具调用，第二次返回最终文本
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            for i in 0..2 {
                let (stream, _) = listener.accept().unwrap();
                let mut w = stream.try_clone().unwrap();
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                let mut len = 0usize;
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap() == 0 {
                        break;
                    }
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(l) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = l.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                std::io::Read::read_exact(&mut reader, &mut body).unwrap();
                let text = String::from_utf8_lossy(&body).to_string();
                let resp = if i == 0 {
                    assert!(text.contains("music_status"), "tools advertised: {text}");
                    json!({"model": "mock", "choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "music_status", "arguments": "{}"}}]}}]})
                } else {
                    assert!(text.contains("\"role\":\"tool\""), "tool result fed back: {text}");
                    assert!(text.contains("Music Composer III"));
                    json!({"model": "mock", "choices": [{"message": {"role": "assistant", "content": "已完成：主机正常。"}}]})
                };
                let out = resp.to_string();
                write!(w, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", out.len(), out).unwrap();
            }
        });
        let dir = std::env::temp_dir().join(format!("mc3-router-{}", std::process::id()));
        let store = Arc::new(mc_store::Store::open(&dir).unwrap());
        let jobs = Arc::new(crate::jobs::JobRegistry::new());
        let ctx = ToolContext::new(store, jobs, Arc::new(crate::registry::NoRenderer), Box::new(|| (false, String::new(), String::new())));
        let job = crate::jobs::Job::new("test", Value::Null);
        let router = Router { ctx: &ctx, llm: LlmClient::new(LlmConfig { endpoint: format!("http://{addr}"), model: "mock".into(), max_steps: 3, ..Default::default() }), job: job.clone(), parent: None, mode: "compose", allowed: None, guard: None, subagent: false, defaults: json!({}) };
        let r = router.run("测试").unwrap();
        handle.join().unwrap();
        assert_eq!(r.final_text, "已完成：主机正常。");
        assert_eq!(r.steps.len(), 1);
        assert_eq!(r.steps[0]["tool"], "music_status");
        assert_eq!(r.model, "mock");
        assert_eq!(r.rounds, 2);
        // 守卫拒绝
        let job2 = crate::jobs::Job::new("test", Value::Null);
        let router = Router { ctx: &ctx, llm: LlmClient::new(LlmConfig { endpoint: "http://127.0.0.1:1".into(), model: "x".into(), max_steps: 1, timeout_secs: 2, ..Default::default() }), job: job2.clone(), parent: None, mode: "edit_track", allowed: None, guard: None, subagent: false, defaults: json!({}) };
        let e = router.run("x").unwrap_err();
        assert_eq!(e.code, "LLM_ERROR");
        assert!(e.message.contains("请求失败"), "连不上的网关应报请求失败：{}", e.message);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 指定音轨编辑里模型只回文字「请用户提供 JSON」：提醒一次后改用 bars 分段改写，而不是直接失败
    #[test]
    fn router_nudges_edit_that_asks_user_for_data() {
        use std::io::{BufRead, BufReader, Read, Write};
        let dir = std::env::temp_dir().join(format!("mc3-router-nudge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Arc::new(mc_store::Store::open(&dir).unwrap());
        let mut project = mc_core::model::Project::new("分段测试");
        let mut tr = mc_core::model::Track::new("piano", "和弦", "#6e8bff");
        tr.id = "t1".into();
        let mut clip = mc_core::model::Clip::new(0, 16 * 480);
        for i in 0..8 {
            clip.notes.push(mc_core::model::Note { id: format!("n{i}"), p: 60 + i, s: i * 480, l: 480, v: 100, m: false });
        }
        tr.clips.push(clip);
        project.tracks.push(tr);
        let (rec, _) = store.create_project("分段测试", Some(project), "test").unwrap();
        let pid = rec.id.clone();
        let jobs = Arc::new(crate::jobs::JobRegistry::new());
        let ctx = ToolContext::new(store, jobs, Arc::new(crate::registry::NoRenderer), Box::new(|| (false, String::new(), String::new())));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let pid_mock = pid.clone();
        let handle = std::thread::spawn(move || {
            for i in 0..4 {
                let (stream, _) = listener.accept().unwrap();
                let mut w = stream.try_clone().unwrap();
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                let mut len = 0usize;
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap() == 0 {
                        break;
                    }
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(l) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = l.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                reader.read_exact(&mut body).unwrap();
                let text = String::from_utf8_lossy(&body).to_string();
                let call = |name: &str, args: Value| {
                    json!({"model": "mock", "choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [{"id": format!("c{i}"), "type": "function", "function": {"name": name, "arguments": args.to_string()}}]}}]})
                };
                let resp = match i {
                    0 => call("music_projects", json!({"project_id": pid_mock, "track_id": "t1"})),
                    1 => {
                        assert!(text.contains("bars_returned") || text.contains("hint"), "单轨读取结果带分段提示：{}", &text[text.len().saturating_sub(600)..]);
                        json!({"model": "mock", "choices": [{"message": {"role": "assistant", "content": "请提供 t1 的单轨乐谱 JSON，包含完整的 events。"}}]})
                    }
                    2 => {
                        assert!(text.contains("你不能要求用户提供乐谱 JSON"), "第二次要收到提醒：{}", &text[text.len().saturating_sub(800)..]);
                        call("music_put_track", json!({"project_id": pid_mock, "track": {"id": "t1", "events": [{"id": "a", "start": 0.0, "duration": 1.0, "pitch": 72, "velocity": 0.8}]}, "bars": [1, 1]}))
                    }
                    _ => {
                        assert!(text.contains("replaced_events"), "分段改写的结果要回填给模型");
                        json!({"model": "mock", "choices": [{"message": {"role": "assistant", "content": "已分段改写第 1 小节。"}}]})
                    }
                };
                let out = resp.to_string();
                write!(w, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", out.len(), out).unwrap();
            }
        });
        let job = crate::jobs::Job::new("test", Value::Null);
        let router = Router { ctx: &ctx, llm: LlmClient::new(LlmConfig { endpoint: format!("http://{addr}"), model: "mock".into(), max_steps: 6, ..Default::default() }), job: job.clone(), parent: None, mode: "edit_track", allowed: None, guard: None, subagent: false, defaults: json!({"project_id": pid}) };
        let r = router.run("把第一小节改一下").unwrap();
        handle.join().unwrap();
        assert_eq!(r.final_text, "已分段改写第 1 小节。");
        assert_eq!(r.steps.len(), 2, "读一次 + 分段写一次");
        assert_eq!(r.steps[1]["tool"], "music_put_track");
        let (_, p) = ctx.store.current(&pid).unwrap();
        assert_eq!(p.track("t1").unwrap().note_count(), 5, "第 1 小节换成 1 个新音符，第 2 小节的 4 个保留");
        assert!(job.to_json(false)["progress"].as_array().unwrap().iter().any(|e| e["message"].as_str().unwrap_or("").contains("提醒它")), "日志里有提醒记录");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 一个「收下请求但永远不回」的网关：验证取消能立刻打断、无响应判定会生效
    fn silent_server() -> (String, std::thread::JoinHandle<()>) {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    // 读掉请求头与请求体，然后什么都不回，直到客户端断开
                    while let Ok(n) = s.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                    }
                });
            }
        });
        (addr, handle)
    }

    #[test]
    fn observed_step_cancels_and_detects_stall() {
        let (addr, _handle) = silent_server();
        let client = LlmClient::new(LlmConfig { endpoint: format!("http://{addr}/v1"), model: "mock".into(), ..Default::default() });
        let msgs = vec![json!({"role": "user", "content": "hi"})];
        // 1) 取消：300ms 后标记取消，step_observed 应在 150ms 内返回
        let job = crate::jobs::Job::new("test", Value::Null);
        let j2 = job.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            j2.cancel();
        });
        let t0 = std::time::Instant::now();
        let e = client.step_observed(&msgs, &[], |_d| {}, &Observer::of(job.clone()).stall_secs(30)).unwrap_err();
        assert_eq!(e.code, "CANCELLED");
        assert!(t0.elapsed() < Duration::from_secs(2), "取消应立刻返回，实际 {:?}", t0.elapsed());
        // 2) 父任务取消会传播给嵌套任务
        let parent = crate::jobs::Job::new("parent", Value::Null);
        let child = crate::jobs::Job::new("child", Value::Null);
        let p2 = parent.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            p2.cancel();
        });
        let e = client.step_observed(&msgs, &[], |_d| {}, &Observer::of(child.clone()).with_parent(Some(parent.clone())).stall_secs(30)).unwrap_err();
        assert_eq!(e.code, "CANCELLED");
        assert!(child.is_cancelled(), "父任务取消后嵌套任务也被标记取消");
        // 3) 无响应：1 秒没有任何输出就判定卡住（正常的长思考会持续输出增量，不会触发）
        let job = crate::jobs::Job::new("test", Value::Null);
        let t0 = std::time::Instant::now();
        let e = client.step_observed(&msgs, &[], |_d| {}, &Observer::of(job).stall_secs(1)).unwrap_err();
        assert_eq!(e.code, "LLM_STALLED", "{}", e.message);
        assert!(e.message.contains("无响应"));
        assert!(t0.elapsed() < Duration::from_secs(5), "无响应判定应及时，实际 {:?}", t0.elapsed());
    }
}

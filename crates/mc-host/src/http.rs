//! HTTP 层：静态界面、工程同步、Agent 任务、设置、渲染、MIDI、导出，以及带令牌的工具网关。
//!
//! 安全：`/api/*` 与 `/v1/*` 只接受回环 Host（防 DNS 重绑定）；`/v1/*` 还需 `Authorization: Bearer <token>`。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, Request, State};
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use mc_agent::registry::{HOST_VERSION, ENGINE_NAME};
use mc_agent::runtime;
use mc_agent::{ToolContext, ToolError};
use mc_store::Settings;
use serde_json::{json, Value};

pub struct AppState {
    pub ctx: Arc<ToolContext>,
    pub web_root: PathBuf,
    /// 安装的音色库根目录（timbres/，含 catalog.json 与采样）；未安装为 None
    pub timbres: Option<PathBuf>,
}

type Shared = Arc<AppState>;

pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/status", get(status))
        .route("/api/settings", get(get_settings).put(put_settings).post(put_settings))
        .route("/api/settings/test-llm", post(test_llm))
        .route("/api/models", get(models_catalog))
        .route("/api/llm", get(llm_view))
        .route("/api/llm/active", post(llm_activate))
        .route("/api/llm/profiles", post(llm_profile_save))
        .route("/api/llm/profiles/{id}", axum::routing::delete(llm_profile_delete))
        .route("/api/llm/profiles/from-current", post(llm_profile_snapshot))
        .route("/api/llm/import-dsh", post(llm_import_dsh))
        .route("/api/project", get(get_project).put(put_project).post(put_project))
        .route("/api/projects", get(list_projects))
        .route("/api/projects/{id}/versions", get(list_versions))
        .route("/api/projects/{id}/checkout/{version}", post(checkout))
        .route("/api/agent/run", post(agent_run))
        .route("/api/agent/reset", post(agent_reset))
        .route("/api/dialog/folder", post(dialog_folder))
        .route("/api/workspace/prepare", post(workspace_prepare))
        .route("/api/agent/jobs", get(agent_jobs))
        .route("/api/agent/jobs/{id}", get(agent_job))
        .route("/api/agent/jobs/{id}/accept", post(agent_accept))
        .route("/api/agent/jobs/{id}/reject", post(agent_reject))
        .route("/api/agent/jobs/{id}/cancel", post(agent_cancel))
        .route("/api/agent/jobs/{id}/stream", get(agent_stream))
        .route("/api/timbres", get(timbres_catalog))
        .route("/api/timbres/import", post(timbre_import))
        .route("/api/timbres/{id}", get(timbre_detail).delete(timbre_delete))
        .route("/timbres/{*path}", get(timbre_file))
        .route("/api/about", get(about))
        .route("/api/tools", get(tools_catalog))
        .route("/api/tools/{name}", post(call_tool_api))
        .route("/api/render", post(render_start))
        .route("/api/render/{id}", get(render_job))
        .route("/api/render/{id}/wav", get(render_wav))
        .route("/api/midi/import", post(midi_import))
        .route("/api/midi/export", get(midi_export_query).post(midi_export_body))
        .route("/api/export/{project}/{version}", get(export_zip))
        .route("/api/import/score", post(import_score))
        .route("/api/export/audio", post(export_audio))
        .route("/api/export/midi", post(export_midi))
        .route("/api/files/save", post(save_files))
        .route("/v1/tools", get(v1_tools))
        .route("/v1/tools/{name}", post(v1_call))
        .fallback(static_handler)
        .layer(axum::extract::DefaultBodyLimit::max(512 * 1024 * 1024))
        .layer(axum::middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// 中间件：回环 Host 与令牌
// ---------------------------------------------------------------------------

async fn guard(State(state): State<Shared>, req: Request, next: axum::middleware::Next) -> Response {
    let path = req.uri().path().to_string();
    let is_api = path.starts_with("/api/") || path.starts_with("/v1/") || path == "/health";
    if is_api {
        let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("").to_string();
        let ok = host.starts_with("127.0.0.1") || host.starts_with("localhost") || host.starts_with("[::1]");
        if !ok {
            return err_json(StatusCode::FORBIDDEN, "FORBIDDEN", "只接受本机回环访问");
        }
        // 简单的跨站请求防护：浏览器带 Origin 时必须是本机或 file://（null）
        if let Some(origin) = req.headers().get(header::ORIGIN).and_then(|o| o.to_str().ok()) {
            let origin = origin.to_string();
            let allowed = origin == "null" || origin.starts_with("http://127.0.0.1") || origin.starts_with("http://localhost") || origin.starts_with("https://127.0.0.1");
            if !allowed {
                return err_json(StatusCode::FORBIDDEN, "FORBIDDEN", "跨站请求被拒绝");
            }
        }
    }
    if path.starts_with("/v1/") {
        let token = state.ctx.store.settings().gateway_token;
        let auth = req.headers().get(header::AUTHORIZATION).and_then(|a| a.to_str().ok()).unwrap_or("").to_string();
        let presented = auth.strip_prefix("Bearer ").map(str::trim).unwrap_or("");
        if token.is_empty() || presented != token {
            return err_json(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", "需要 Authorization: Bearer <token>");
        }
    }
    if req.method() == Method::OPTIONS {
        return Response::builder().status(StatusCode::NO_CONTENT).header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*").header(header::ACCESS_CONTROL_ALLOW_HEADERS, "content-type, authorization").header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, PUT, OPTIONS").body(Body::empty()).unwrap();
    }
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, header::HeaderValue::from_static("*"));
    resp.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    resp
}

fn err_json(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"error": {"code": code, "message": message}}))).into_response()
}

fn tool_err(e: ToolError) -> Response {
    let status = match e.code {
        "NOT_FOUND" => StatusCode::NOT_FOUND,
        "VERSION_CONFLICT" => StatusCode::CONFLICT,
        "INVALID_ARGUMENT" | "SCHEMA_INVALID" | "VALIDATION_FAILED" => StatusCode::UNPROCESSABLE_ENTITY,
        "UNAUTHORIZED" => StatusCode::UNAUTHORIZED,
        _ => StatusCode::BAD_REQUEST,
    };
    (status, Json(json!({"error": e}))).into_response()
}

fn header_json(v: Value) -> Response {
    (StatusCode::OK, Json(v)).into_response()
}

// ---------------------------------------------------------------------------
// 基础
// ---------------------------------------------------------------------------

async fn health(State(state): State<Shared>) -> Response {
    let s = state.ctx.store.settings();
    header_json(json!({"ok": true, "name": "Music Composer III", "version": HOST_VERSION, "engine": ENGINE_NAME, "pid": std::process::id(), "library": state.ctx.store.root().to_string_lossy(), "llm_configured": s.llm.configured(), "model": s.llm.model}))
}

async fn status(State(state): State<Shared>) -> Response {
    let s = state.ctx.store.settings();
    let projects = state.ctx.store.list_projects().map(|p| p.len()).unwrap_or(0);
    let jobs = state.ctx.jobs.list(50);
    header_json(json!({
        "name": "Music Composer III", "version": HOST_VERSION, "engine": ENGINE_NAME, "pid": std::process::id(),
        "library": state.ctx.store.root().to_string_lossy(),
        "uptime_seconds": (chrono_now() - state.ctx.started_at).num_seconds(),
        "llm": {"configured": s.llm.configured(), "provider": s.llm.provider, "api": s.llm.api, "model": s.llm.model, "endpoint": s.llm.endpoint, "api_key_set": !s.llm.api_key.is_empty()},
        "default_mode": s.default_mode,
        "workspace": s.workspace,
        "agent_permission": s.agent_permission,
        "gateway_token": s.gateway_token,
        "tools": mc_agent::tools::tool_names(),
        "projects": projects,
        "jobs": jobs.iter().map(|j| j.to_json(false)).collect::<Vec<_>>(),
        "compose_styles": mc_compose::palette::STYLES.iter().map(|s| json!({"id": s.id, "title": s.title, "bpm": [s.bpm.0, s.bpm.1], "default_bpm": s.default_bpm})).collect::<Vec<_>>(),
        "polish_presets": mc_compose::polish::PRESETS.iter().map(|p| json!({"id": p.0, "name": p.1})).collect::<Vec<_>>(),
        "polish_ops": mc_compose::polish::POLISH_OPS.iter().map(|p| json!({"id": p.0, "name": p.1})).collect::<Vec<_>>(),
        "instruments": mc_core::theory::INSTRUMENTS.iter().map(|i| json!({"id": i.id, "name": i.name, "category": i.category, "drums": i.drums, "range": i.range})).collect::<Vec<_>>(),
    }))
}

fn chrono_now() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

async fn get_settings(State(state): State<Shared>) -> Response {
    header_json(settings_view(&state.ctx.store.settings()))
}

fn settings_view(s: &Settings) -> Value {
    let key = if s.llm.api_key.is_empty() { String::new() } else { format!("…{}", &s.llm.api_key[s.llm.api_key.len().saturating_sub(4)..]) };
    let resolved = mc_agent::llm::LlmConfig { provider: s.llm.provider.clone(), api: s.llm.api.clone(), endpoint: s.llm.endpoint.clone(), model: s.llm.model.clone(), api_key: s.llm.api_key.clone(), reasoning_effort: s.llm.reasoning_effort.clone(), temperature: 0.0, max_steps: 1, timeout_secs: 60, ..Default::default() }.resolve();
    let key_from = if !s.llm.api_key.trim().is_empty() {
        "settings"
    } else if !resolved.key.is_empty() {
        "env"
    } else {
        ""
    };
    json!({
        "llm": {
            "provider": s.llm.provider,
            "api": s.llm.api,
            "endpoint": s.llm.endpoint,
            "model": s.llm.model,
            "resolved": {"provider": resolved.provider, "api": resolved.api, "base": resolved.base, "model": resolved.model, "key_set": !resolved.key.is_empty()},
            "key_from": key_from,
            "api_key_hint": key,
            "api_key_set": !s.llm.api_key.is_empty(),
            "temperature": s.llm.temperature,
            "max_steps": s.llm.max_steps,
            "timeout_secs": s.llm.timeout_secs,
            "reasoning_effort": s.llm.reasoning_effort,
            "stall_secs": s.llm.stall_secs,
            "configured": s.llm.configured(),
        },
        "default_mode": s.default_mode,
        "open_browser": s.open_browser,
        "workspace": s.workspace,
        "agent_permission": s.agent_permission,
        "gateway_token": s.gateway_token,
    })
}

/// 模型目录：与 DSH 同一份清单（内置 + 本机 DSH 配置叠加），并标注哪些已有 Key
async fn models_catalog(State(state): State<Shared>) -> Response {
    let s = state.ctx.store.settings();
    let keys = mc_core::models::known_keys();
    let dsh = mc_core::models::dsh_overlay();
    let default = if !s.llm.provider.trim().is_empty() && !s.llm.model.trim().is_empty() {
        Some((s.llm.provider.clone(), s.llm.model.clone()))
    } else {
        dsh.default_model.clone()
    };
    let mut view = mc_core::models::Catalog::public_json(&keys, default.as_ref().map(|(p, m)| (p.as_str(), m.as_str())));
    view["dsh"] = json!({
        "home": mc_core::models::dsh_home().map(|p| p.display().to_string()),
        "profiles": dsh.profiles,
        "defaultModel": dsh.default_model,
        "providers": dsh.providers.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
    });
    view["current"] = json!({"provider": s.llm.provider, "api": s.llm.api, "model": s.llm.model, "endpoint": s.llm.endpoint});
    header_json(view)
}

fn llm_state_json(s: &mc_store::Settings) -> Value {
    let resolved = mc_agent::llm::LlmConfig {
        provider: s.llm.provider.clone(),
        api: s.llm.api.clone(),
        endpoint: s.llm.endpoint.clone(),
        model: s.llm.model.clone(),
        api_key: s.llm.api_key.clone(),
        temperature: 0.0,
        max_steps: 1,
        timeout_secs: 60,
        reasoning_effort: s.llm.reasoning_effort.clone(),
        stall_secs: s.llm.stall_secs,
        ..Default::default()
    }
    .resolve();
    json!({
        "active": s.llm.active,
        "configured": s.llm.configured(),
        "profiles": s.llm.profiles.iter().map(|p| {
            let key_set = !p.api_key.is_empty()
                || mc_core::models::Catalog::installed().provider(&p.provider)
                    .map(|prov| prov.env.iter().any(|e| !mc_core::models::key_for(prov, "", &mc_core::models::known_keys()).is_empty()))
                    .unwrap_or(false);
            json!({"id": p.id, "name": p.name, "provider": p.provider, "api": p.api, "endpoint": p.endpoint, "model": p.model, "key_set": key_set, "active": p.id == s.llm.active, "reasoning_effort": p.reasoning_effort})
        }).collect::<Vec<_>>(),
        "current": {
            "provider": resolved.provider, "api": resolved.api, "base": resolved.base,
            "model": resolved.model, "key_set": !resolved.key.is_empty(),
            "reasoning_effort": resolved.reasoning_effort,
        },
        "temperature": s.llm.temperature,
        "max_steps": s.llm.max_steps,
        "stall_secs": s.llm.stall_secs,
        "reasoning_effort": s.llm.reasoning_effort,
        "reasoning_efforts": mc_agent::llm::wire::REASONING_EFFORTS,
    })
}

async fn llm_view(State(state): State<Shared>) -> Response {
    header_json(llm_state_json(&state.ctx.store.settings()))
}

/// 切换档案：`{profile_id}`；也可以直接给 `{provider, model}` 临时切换
async fn llm_activate(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    let id = body.get("profile_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let provider = body.get("provider").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let model = body.get("model").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut missing: Option<String> = None;
    let result = state.ctx.store.update_settings(|s| {
        if !id.is_empty() {
            match s.llm.profiles.iter().find(|p| p.id == id).cloned() {
                Some(p) => s.llm.apply_profile(&p),
                None => missing = Some(id.clone()),
            }
        } else if !provider.is_empty() && !model.is_empty() {
            s.llm.provider = provider.clone();
            s.llm.model = model.clone();
            let pid = mc_store::profile_id(&provider, &model);
            s.llm.active = if s.llm.profiles.iter().any(|p| p.id == pid) { pid } else { String::new() };
        }
    });
    if let Some(miss) = missing {
        return tool_err(ToolError::new("NOT_FOUND", format!("没有这个模型档案：{miss}")));
    }
    match result {
        Ok(s) => header_json(llm_state_json(&s)),
        Err(e) => tool_err(ToolError::new("STORE_ERROR", e.to_string())),
    }
}

/// 新增 / 修改档案：`{id?, name?, provider, model, api?, endpoint?, api_key?}`
async fn llm_profile_save(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    let provider = body.get("provider").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let model = body.get("model").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if provider.is_empty() || model.is_empty() {
        return tool_err(ToolError::new("INVALID_ARGUMENT", "provider 与 model 都不能为空"));
    }
    let id = body.get("id").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()).map(|s| s.trim().to_string()).unwrap_or_else(|| mc_store::profile_id(&provider, &model));
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let api = body.get("api").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let endpoint = body.get("endpoint").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let api_key = body.get("api_key").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let reasoning_effort = body.get("reasoning_effort").or_else(|| body.get("reasoningEffort")).and_then(|v| v.as_str()).map(mc_agent::llm::wire::normalize_effort).unwrap_or_default();
    let result = state.ctx.store.update_settings(|s| {
        let display = if name.is_empty() {
            let pname = mc_core::models::Catalog::installed().provider(&provider).map(|p| p.name.clone()).unwrap_or_else(|| provider.clone());
            format!("{pname} · {model}")
        } else {
            name.clone()
        };
        let profile = mc_store::LlmProfile { id: id.clone(), name: display, provider: provider.clone(), api: api.clone(), endpoint: endpoint.clone(), model: model.clone(), api_key: api_key.clone(), reasoning_effort };
        match s.llm.profiles.iter_mut().find(|p| p.id == id) {
            Some(existing) => *existing = profile,
            None => s.llm.profiles.push(profile),
        }
        // 保存即切换（符合「加一条就切过去」的直觉）
        if let Some(p) = s.llm.profiles.iter().find(|p| p.id == id).cloned() {
            s.llm.apply_profile(&p);
        }
    });
    match result {
        Ok(s) => header_json(llm_state_json(&s)),
        Err(e) => tool_err(ToolError::new("STORE_ERROR", e.to_string())),
    }
}

async fn llm_profile_delete(State(state): State<Shared>, axum::extract::Path(id): axum::extract::Path<String>) -> Response {
    let result = state.ctx.store.update_settings(|s| {
        s.llm.profiles.retain(|p| p.id != id);
        if s.llm.active == id {
            s.llm.active.clear();
        }
    });
    match result {
        Ok(s) => header_json(llm_state_json(&s)),
        Err(e) => tool_err(ToolError::new("STORE_ERROR", e.to_string())),
    }
}

/// 把当前 provider / 模型存成一条档案
async fn llm_profile_snapshot(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let result = state.ctx.store.update_settings(|s| {
        s.llm.snapshot_profile(&name);
    });
    match result {
        Ok(s) => header_json(llm_state_json(&s)),
        Err(e) => tool_err(ToolError::new("STORE_ERROR", e.to_string())),
    }
}

/// 从本机 DSH 配置导入推荐档案（只补缺失，不覆盖已有）
async fn llm_import_dsh(State(state): State<Shared>) -> Response {
    let seeds = mc_core::models::seed_profiles(16);
    let result = state.ctx.store.update_settings(|s| {
        for seed in &seeds {
            let id = mc_store::profile_id(&seed.provider, &seed.model);
            if s.llm.profiles.iter().any(|p| p.id == id) {
                continue;
            }
            s.llm.profiles.push(mc_store::LlmProfile {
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
        // 当前还没配置时，顺手选中 DSH 默认模型
        if !s.llm.configured() {
            if let Some((p, m)) = mc_core::models::dsh_overlay().default_model {
                let id = mc_store::profile_id(&p, &m);
                if let Some(profile) = s.llm.profiles.iter().find(|x| x.id == id).cloned() {
                    s.llm.apply_profile(&profile);
                }
            }
        }
    });
    match result {
        Ok(s) => header_json(llm_state_json(&s)),
        Err(e) => tool_err(ToolError::new("STORE_ERROR", e.to_string())),
    }
}
async fn put_settings(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    let result = state.ctx.store.update_settings(|s| {
        if let Some(llm) = body.get("llm") {
            if let Some(v) = llm.get("provider").and_then(|v| v.as_str()) {
                s.llm.provider = v.trim().to_string();
            }
            if let Some(v) = llm.get("api").and_then(|v| v.as_str()) {
                let v = v.trim();
                s.llm.api = if mc_core::models::api_supported(v) || v.is_empty() { v.to_string() } else { String::new() };
            }
            if let Some(v) = llm.get("endpoint").and_then(|v| v.as_str()) {
                s.llm.endpoint = v.trim().to_string();
            }
            if let Some(v) = llm.get("model").and_then(|v| v.as_str()) {
                s.llm.model = v.trim().to_string();
            }
            if let Some(v) = llm.get("api_key").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() || llm.get("clear_api_key").and_then(|v| v.as_bool()).unwrap_or(false) {
                    s.llm.api_key = v.trim().to_string();
                }
            }
            if let Some(v) = llm.get("temperature").and_then(|v| v.as_f64()) {
                s.llm.temperature = v.clamp(0.0, 2.0);
            }
            if let Some(v) = llm.get("max_steps").and_then(|v| v.as_u64()) {
                s.llm.max_steps = v.clamp(1, 40) as u32;
            }
            if let Some(v) = llm.get("timeout_secs").and_then(|v| v.as_u64()) {
                s.llm.timeout_secs = v.clamp(5, 600);
            }
            if let Some(v) = llm.get("reasoning_effort").or_else(|| llm.get("reasoningEffort")).and_then(|v| v.as_str()) {
                s.llm.reasoning_effort = mc_agent::llm::wire::normalize_effort(v);
            }
            if let Some(v) = llm.get("stall_secs").and_then(|v| v.as_u64()) {
                s.llm.stall_secs = v.clamp(30, 3600);
            }
        }
        if let Some(v) = body.get("default_mode").and_then(|v| v.as_str()) {
            s.default_mode = v.to_string();
        }
        if let Some(v) = body.get("open_browser").and_then(|v| v.as_bool()) {
            s.open_browser = v;
        if let Some(v) = body.get("workspace").and_then(|v| v.as_str()) {
            s.workspace = v.trim().to_string();
        }
        if let Some(v) = body.get("agent_permission").and_then(|v| v.as_str()) {
            s.agent_permission = mc_agent::harness::Permission::parse(v).as_str().to_string();
        }
        }
    });
    match result {
        Ok(s) => header_json(settings_view(&s)),
        Err(e) => tool_err(ToolError::new("STORE_ERROR", e.to_string())),
    }
}

async fn test_llm(State(state): State<Shared>) -> Response {
    let s = state.ctx.store.settings().llm;
    let client = mc_agent::llm::LlmClient::new(mc_agent::LlmConfig { provider: s.provider, api: s.api, endpoint: s.endpoint, model: s.model, api_key: s.api_key, reasoning_effort: s.reasoning_effort, temperature: 0.0, max_steps: 1, timeout_secs: s.timeout_secs.min(60), ..Default::default() });
    let started = std::time::Instant::now();
    match client.test() {
        Ok(v) => header_json(json!({"ok": true, "ms": started.elapsed().as_millis() as u64, "result": v})),
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({"ok": false, "error": e, "ms": started.elapsed().as_millis() as u64}))).into_response(),
    }
}

// ---------------------------------------------------------------------------
// 工程同步
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize, Default)]
struct ProjectQuery {
    project_id: Option<String>,
}

async fn get_project(State(state): State<Shared>, Query(q): Query<ProjectQuery>) -> Response {
    let store = &state.ctx.store;
    let id = match q.project_id {
        Some(id) if !id.is_empty() => id,
        _ => match store.list_projects() {
            Ok(list) if !list.is_empty() => list[0].id.clone(),
            _ => return header_json(json!({"empty": true, "project": null, "project_id": null, "version_id": null})),
        },
    };
    match store.current(&id) {
        Ok((v, p)) => header_json(json!({"empty": p.tracks.is_empty(), "project_id": id, "version_id": v.id, "label": v.label, "workspace": store.workspace_of(&id), "project": serde_json::to_value(&p).unwrap_or(Value::Null)})),
        Err(e) => tool_err(e.into()),
    }
}

async fn put_project(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    let store = &state.ctx.store;
    let Some(project_value) = body.get("project") else {
        return err_json(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_ARGUMENT", "需要 project");
    };
    let project = mc_core::validate::normalize_project(project_value);
    // 新建工程时把工程文件放进工作区（资料库只留索引）；旧工程保持原位
    let workspace = body.get("workspace").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if !workspace.is_empty() {
        if let Err(e) = std::fs::create_dir_all(&workspace) {
            return err_json(StatusCode::BAD_REQUEST, "WORKSPACE", &format!("工作区不可用：{e}"));
        }
    }
    let result = match body.get("project_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        Some(id) => {
            // 旧版工程还在资料库里：一旦带上工作区就迁移过去（之后版本都存在工作区）
            if !workspace.is_empty() && store.workspace_of(id).is_empty() {
                if let Err(e) = store.relocate_project(id, &workspace) {
                    return err_json(StatusCode::BAD_REQUEST, "WORKSPACE", &format!("无法把工程迁移到工作区：{e}"));
                }
            }
            let current = store.current(id).and_then(|(_, p)| Ok(serde_json::to_value(&p).unwrap_or(Value::Null)));
            match current {
                Ok(cur) if cur == serde_json::to_value(&project).unwrap_or(Value::Null) => store.current(id).map(|(v, p)| (id.to_string(), v.id, p)),
                _ => store.save_version(id, None, project, "编辑器快照", "editor", None, None).and_then(|v| store.current(id).map(|(_, p)| (id.to_string(), v.id.clone(), p))),
            }
        }
        None => store.create_project_in(&project.name.clone(), Some(project), "editor", &workspace).and_then(|(rec, v)| store.current(&rec.id).map(|(_, p)| (rec.id.clone(), v.id.clone(), p))),
    };
    match result {
        Ok((id, vid, p)) => header_json(json!({"project_id": id, "version_id": vid, "workspace": store.workspace_of(&id), "note_count": p.note_count()})),
        Err(e) => tool_err(e.into()),
    }
}

async fn list_projects(State(state): State<Shared>) -> Response {
    match state.ctx.store.list_projects() {
        Ok(list) => header_json(json!({"projects": list.iter().map(|r| json!({"id": r.id, "name": r.name, "updated_at": r.updated_at, "current_version": r.current_version, "workspace": r.workspace, "versions": r.versions.len(), "note_count": r.versions.last().map(|v| v.note_count).unwrap_or(0)})).collect::<Vec<_>>()})),
        Err(e) => tool_err(e.into()),
    }
}

async fn list_versions(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    match state.ctx.store.get_project(&id) {
        Ok(rec) => header_json(json!({"project_id": id, "current_version": rec.current_version, "versions": rec.versions.iter().rev().collect::<Vec<_>>()})),
        Err(e) => tool_err(e.into()),
    }
}

async fn checkout(State(state): State<Shared>, AxumPath((id, version)): AxumPath<(String, String)>) -> Response {
    match state.ctx.store.set_current(&id, &version).and_then(|_| state.ctx.store.current(&id)) {
        Ok((v, p)) => header_json(json!({"project_id": id, "version_id": v.id, "project": serde_json::to_value(&p).unwrap_or(Value::Null)})),
        Err(e) => tool_err(e.into()),
    }
}

// ---------------------------------------------------------------------------
// Agent
// ---------------------------------------------------------------------------

async fn agent_run(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    match runtime::call_tool(&state.ctx, "music_agent_run", body) {
        Ok(v) => header_json(v),
        Err(e) => tool_err(e),
    }
}

async fn agent_jobs(State(state): State<Shared>) -> Response {
    header_json(json!({"jobs": state.ctx.jobs.list(50).iter().map(|j| j.to_json(false)).collect::<Vec<_>>()}))
}

/// 重置上下文（Rust 侧）：取消未完成任务并清空任务登记表，对应面板右上角的「重置上下文」。
async fn agent_reset(State(state): State<Shared>) -> Response {
    let dropped = state.ctx.jobs.reset();
    header_json(json!({"ok": true, "dropped": dropped}))
}

/// 原生「选择文件夹」对话框：`{"title":"…"}` → `{"path":"D:\\…"}` / `{"cancelled":true}`
async fn dialog_folder(body: Option<Json<Value>>) -> Response {
    let title = body
        .as_ref()
        .and_then(|Json(v)| v.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("选择 Agent 工作区")
        .to_string();
    match tokio::task::spawn_blocking(move || crate::dialog::pick_folder(&title)).await {
        Ok(Some(path)) => header_json(json!({"path": path})),
        Ok(None) => header_json(json!({"cancelled": true})),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, "DIALOG_FAILED", &format!("无法打开文件夹选择框：{e}")),
    }
}

/// 校验 / 创建工作区目录：`{"path":"D:\\…"}` → 规范化后的绝对路径
async fn workspace_prepare(Json(body): Json<Value>) -> Response {
    let raw = body.get("path").and_then(|v| v.as_str()).unwrap_or("").trim();
    if raw.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "BAD_ARGUMENT", "需要 path");
    }
    let p = std::path::PathBuf::from(raw);
    match std::fs::create_dir_all(&p).and_then(|_| p.canonicalize()) {
        // canonicalize 在 Windows 上会带 \\?\ 前缀，界面上显示时去掉更自然
        Ok(c) => {
            let s = c.to_string_lossy().to_string();
            let shown = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
                format!(r"\\{rest}")
            } else if let Some(rest) = s.strip_prefix(r"\\?\") {
                rest.to_string()
            } else {
                s
            };
            header_json(json!({"path": shown, "exists": true}))
        }
        Err(e) => err_json(StatusCode::BAD_REQUEST, "WORKSPACE", &format!("无法使用该目录：{e}")),
    }
}

async fn agent_job(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    match state.ctx.jobs.get(&id) {
        Some(j) => header_json(j.to_json(true)),
        None => err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "任务不存在"),
    }
}

async fn agent_accept(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    match state.ctx.jobs.get(&id) {
        Some(j) => match runtime::accept(&state.ctx, &j) {
            Ok(v) => header_json(v),
            Err(e) => tool_err(e),
        },
        None => err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "任务不存在"),
    }
}

async fn agent_reject(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    match state.ctx.jobs.get(&id) {
        Some(j) => match runtime::reject(&state.ctx, &j) {
            Ok(v) => header_json(v),
            Err(e) => tool_err(e),
        },
        None => err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "任务不存在"),
    }
}

/// 任务事件流（SSE）：type 为 assistant / tool_call / tool_result / edit 时，界面据此实时显示模型对乐谱的编辑
async fn agent_stream(State(state): State<Shared>, axum::extract::Path(id): axum::extract::Path<String>) -> Response {
    use axum::response::sse::{Event, KeepAlive, Sse};
    let Some(job) = state.ctx.jobs.get(&id) else {
        return tool_err(ToolError::not_found(format!("任务不存在：{id}")));
    };
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Event, std::convert::Infallible>>(64);
    tokio::spawn(async move {
        let mut sent = 0usize;
        loop {
            for entry in job.progress_since(sent) {
                let mut payload = entry;
                if let Some(obj) = payload.as_object_mut() {
                    // 带上全局序号：客户端据此去重 / 断点续传，窗口滚动时不会把旧消息再显示一遍
                    obj.insert("index".into(), json!(sent));
                }
                sent += 1;
                if tx.send(Ok(Event::default().event("progress").data(payload.to_string()))).await.is_err() {
                    return;
                }
            }
            if job.is_finished() {
                let status = serde_json::to_string(&job.status()).unwrap_or_default();
                let _ = tx.send(Ok(Event::default().event("done").data(format!("{{\"status\":{status}}}")))).await;
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
    });
    Sse::new(tokio_stream::wrappers::ReceiverStream::new(rx)).keep_alive(KeepAlive::default()).into_response()
}
async fn agent_cancel(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    match state.ctx.jobs.cancel(&id) {
        Some(j) => header_json(json!({"job_id": id, "status": j.status()})),
        None => err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "任务不存在"),
    }
}

// ---------------------------------------------------------------------------
// 工具
// ---------------------------------------------------------------------------

async fn tools_catalog(State(_state): State<Shared>) -> Response {
    header_json(json!({"tools": mc_agent::tools::tool_specs().iter().map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.input_schema, "read_only": t.read_only})).collect::<Vec<_>>()}))
}

async fn call_tool_api(State(state): State<Shared>, AxumPath(name): AxumPath<String>, body: Option<Json<Value>>) -> Response {
    let params = body.map(|Json(v)| v).unwrap_or(json!({}));
    match runtime::call_tool(&state.ctx, &name, params) {
        Ok(v) => header_json(v),
        Err(e) => tool_err(e),
    }
}

async fn v1_tools(State(_state): State<Shared>) -> Response {
    header_json(json!({"tools": mc_agent::tools::tool_specs().iter().map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.input_schema, "readOnly": t.read_only})).collect::<Vec<_>>()}))
}

async fn v1_call(State(state): State<Shared>, AxumPath(name): AxumPath<String>, body: Option<Json<Value>>) -> Response {
    let params = body.map(|Json(v)| v).unwrap_or(json!({}));
    let started = std::time::Instant::now();
    let out = runtime::call_tool(&state.ctx, &name, params.clone());
    state.ctx.store.log_event("gateway", &json!({"tool": name, "ok": out.is_ok(), "ms": started.elapsed().as_millis() as u64}));
    match out {
        Ok(v) => header_json(json!({"ok": true, "result": v, "ms": started.elapsed().as_millis() as u64})),
        Err(e) => tool_err(e),
    }
}

// ---------------------------------------------------------------------------
// 渲染 / MIDI / 导出
// ---------------------------------------------------------------------------

async fn render_start(State(state): State<Shared>, body: Option<Json<Value>>) -> Response {
    let mut params = body.map(|Json(v)| v).unwrap_or(json!({}));
    if let Some(obj) = params.as_object_mut() {
        obj.insert("request_id".into(), json!(format!("req_{}", mc_core::model::new_id())));
        if !obj.contains_key("project_id") {
            match state.ctx.store.list_projects() {
                Ok(list) if !list.is_empty() => {
                    obj.insert("project_id".into(), json!(list[0].id));
                }
                _ => return err_json(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_ARGUMENT", "没有可渲染的项目"),
            }
        }
    }
    match runtime::call_tool(&state.ctx, "music_render", params) {
        Ok(v) => header_json(v),
        Err(e) => tool_err(e),
    }
}

async fn render_job(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    match state.ctx.jobs.get(&id) {
        Some(j) => header_json(j.to_json(true)),
        None => err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "任务不存在"),
    }
}

async fn render_wav(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    let Some(j) = state.ctx.jobs.get(&id) else {
        return err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "任务不存在");
    };
    let path = j.to_json(true)["result"]["wav_path"].as_str().unwrap_or("").to_string();
    match std::fs::read(&path) {
        Ok(bytes) => Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, "audio/wav").header(header::CONTENT_DISPOSITION, "attachment; filename=\"render.wav\"").body(Body::from(bytes)).unwrap(),
        Err(_) => err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "渲染文件不存在或任务未成功"),
    }
}

/// 导入 MIDI：请求体为 .mid 原始字节，或 JSON {"data_base64": "..."}
async fn midi_import(State(state): State<Shared>, body: axum::body::Bytes) -> Response {
    let bytes: Vec<u8> = if body.starts_with(b"{") {
        match serde_json::from_slice::<Value>(&body) {
            Ok(v) => match v.get("data_base64").and_then(|s| s.as_str()) {
                Some(b64) => match base64_decode(b64) {
                    Ok(b) => b,
                    Err(e) => return err_json(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_ARGUMENT", &e),
                },
                None => return err_json(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_ARGUMENT", "需要 data_base64 或原始 MIDI 字节"),
            },
            Err(e) => return err_json(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_ARGUMENT", &e.to_string()),
        }
    } else {
        body.to_vec()
    };
    match mc_midi::import_smf(&bytes) {
        Ok((project, report)) => {
            let _ = state;
            header_json(json!({"project": serde_json::to_value(&project).unwrap_or(Value::Null), "report": report}))
        }
        Err(e) => err_json(StatusCode::UNPROCESSABLE_ENTITY, "MIDI_INVALID", &e),
    }
}

fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for ch in s.bytes().filter(|b| !b" \n\r\t".contains(b)) {
        if ch == b'=' {
            break;
        }
        let v = TABLE.iter().position(|&t| t == ch).ok_or_else(|| format!("非法 base64 字符 {}", ch as char))? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Ok(out)
}
async fn midi_export_query(State(state): State<Shared>, Query(q): Query<ProjectQuery>) -> Response {
    let id = match q.project_id {
        Some(id) if !id.is_empty() => id,
        _ => return err_json(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_ARGUMENT", "需要 project_id"),
    };
    let project = match state.ctx.store.current(&id) {
        Ok((_, p)) => p,
        Err(e) => return tool_err(e.into()),
    };
    midi_response(&project)
}

async fn midi_export_body(Json(body): Json<Value>) -> Response {
    let Some(pv) = body.get("project").or_else(|| body.get("tracks").map(|_| &body)) else {
        return err_json(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_ARGUMENT", "需要 project");
    };
    let project = mc_core::validate::normalize_project(pv);
    midi_response(&project)
}

fn midi_response(project: &mc_core::Project) -> Response {
    let bytes = mc_midi::export_smf(project);
    let name: String = project.name.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_').take(40).collect();
    Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, "audio/midi").header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}.mid\"", if name.is_empty() { "untitled".to_string() } else { name })).body(Body::from(bytes)).unwrap()
}

async fn export_zip(State(state): State<Shared>, AxumPath((project, version)): AxumPath<(String, String)>) -> Response {
    let params = if version.is_empty() || version == "current" { json!({"project_id": project}) } else { json!({"project_id": project, "version_id": version}) };
    match runtime::call_tool(&state.ctx, "music_export", params) {
        Ok(v) => {
            let path = v["zip_path"].as_str().unwrap_or("").to_string();
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let file = Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "export.zip".into());
                    Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, "application/zip").header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{file}\"")).body(Body::from(bytes)).unwrap()
                }
                Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, "IO_ERROR", &e.to_string()),
            }
        }
        Err(e) => tool_err(e),
    }
}

// ---------------------------------------------------------------------------
// 打开文件 / 导出到文件夹
// ---------------------------------------------------------------------------

/// 只留文件名，去掉路径分隔符与 ..，避免写到目标目录之外
fn safe_file_name(raw: &str, fallback: &str) -> String {
    let s: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')'))
        .take(90)
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}

/// 打开 JSON：工程 JSON 直接规范化；乐谱 v3 JSON 转成工程
async fn import_score(Json(body): Json<Value>) -> Response {
    let v = body.get("score").cloned().unwrap_or(body);
    let is_project = v
        .get("tracks")
        .and_then(|t| t.as_array())
        .map(|a| a.iter().any(|t| t.get("clips").is_some()))
        .unwrap_or(false);
    if is_project {
        let p = mc_core::validate::normalize_project(&v);
        return header_json(json!({"format": "project", "project": serde_json::to_value(&p).unwrap_or(Value::Null)}));
    }
    match serde_json::from_value::<mc_core::Score>(v) {
        Ok(score) => {
            let p = mc_core::convert::score_to_project(&score, None);
            header_json(json!({"format": "score", "project": serde_json::to_value(&p).unwrap_or(Value::Null)}))
        }
        Err(e) => err_json(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_FILE", &format!("不是有效的工程或乐谱 JSON：{e}")),
    }
}

/// 渲染 WAV 并写进指定文件夹（`{project_id, dir, name}`）
async fn export_audio(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    let project_id = body.get("project_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let dir = body.get("dir").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let base = safe_file_name(body.get("name").and_then(|v| v.as_str()).unwrap_or(""), "export");
    if project_id.is_empty() || dir.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "BAD_ARGUMENT", "需要 project_id 与 dir");
    }
    let (_, project) = match state.ctx.store.current(&project_id) {
        Ok(x) => x,
        Err(e) => return tool_err(e.into()),
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return err_json(StatusCode::BAD_REQUEST, "WORKSPACE", &format!("无法创建目录：{e}"));
    }
    let path = Path::new(&dir).join(format!("{base}.wav"));
    let renderer = state.ctx.renderer.clone();
    let out = path.clone();
    match tokio::task::spawn_blocking(move || renderer.render(&project, &out)).await {
        Ok(Ok(rep)) => header_json(json!({"path": path.to_string_lossy(), "bytes": rep.bytes, "seconds": rep.seconds, "format": "wav"})),
        Ok(Err(e)) => err_json(StatusCode::INTERNAL_SERVER_ERROR, "RENDER_FAILED", &format!("渲染失败：{e}")),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, "RENDER_FAILED", &format!("渲染线程失败：{e}")),
    }
}

/// 导出 MIDI 并写进指定文件夹（`{project_id, dir, name}`）
async fn export_midi(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    let project_id = body.get("project_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let dir = body.get("dir").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let base = safe_file_name(body.get("name").and_then(|v| v.as_str()).unwrap_or(""), "export");
    if project_id.is_empty() || dir.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "BAD_ARGUMENT", "需要 project_id 与 dir");
    }
    let (_, project) = match state.ctx.store.current(&project_id) {
        Ok(x) => x,
        Err(e) => return tool_err(e.into()),
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return err_json(StatusCode::BAD_REQUEST, "WORKSPACE", &format!("无法创建目录：{e}"));
    }
    let bytes = mc_midi::export_smf(&project);
    let path = Path::new(&dir).join(format!("{base}.mid"));
    match std::fs::write(&path, &bytes) {
        Ok(_) => header_json(json!({"path": path.to_string_lossy(), "bytes": bytes.len(), "format": "mid"})),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, "IO_ERROR", &format!("写入 MIDI 失败：{e}")),
    }
}

/// 保存客户端生成的文件（MP3 等）：`{dir, files:[{name, data_base64}]}`
async fn save_files(Json(body): Json<Value>) -> Response {
    let dir = body.get("dir").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let files = body.get("files").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if dir.is_empty() || files.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "BAD_ARGUMENT", "需要 dir 与 files");
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return err_json(StatusCode::BAD_REQUEST, "WORKSPACE", &format!("无法创建目录：{e}"));
    }
    let mut saved = Vec::new();
    for f in files {
        let raw = f.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let name = safe_file_name(raw, "file");
        let Some(b64) = f.get("data_base64").and_then(|v| v.as_str()) else {
            return err_json(StatusCode::BAD_REQUEST, "BAD_ARGUMENT", "文件缺少 data_base64");
        };
        let data = match base64_decode(b64) {
            Ok(d) => d,
            Err(e) => return err_json(StatusCode::BAD_REQUEST, "BAD_ARGUMENT", &e),
        };
        let path = Path::new(&dir).join(&name);
        if let Err(e) = std::fs::write(&path, &data) {
            return err_json(StatusCode::INTERNAL_SERVER_ERROR, "IO_ERROR", &format!("写入 {name} 失败：{e}"));
        }
        saved.push(json!({"name": name, "path": path.to_string_lossy(), "bytes": data.len()}));
    }
    header_json(json!({"dir": dir, "saved": saved}))
}

// ---------------------------------------------------------------------------
// 音色库
// ---------------------------------------------------------------------------

/// 音色目录清单：`?q=&bank=&is_drum=&offset=&limit=`；也可以 `?full=1` 一次取全部（界面启动用）
async fn timbres_catalog(State(state): State<Shared>, Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let Some(bank) = &state.ctx.timbres else {
        return Json(json!({"installed": false, "instruments": [], "note": "音色库未安装；安装包会把 timbres/ 放在程序旁边"})) .into_response();
    };
    let full = q.get("full").map(|v| v == "1" || v == "true").unwrap_or(false);
    let query = q.get("q").cloned().unwrap_or_default();
    let bank_filter = q.get("bank").cloned().unwrap_or_default();
    let is_drum = q.get("is_drum").and_then(|v| match v.as_str() { "1" | "true" => Some(true), "0" | "false" => Some(false), _ => None });
    let offset: usize = q.get("offset").and_then(|v| v.parse().ok()).unwrap_or(0);
    let limit: usize = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(60).clamp(1, 1000);

    let cat = bank.catalog();
    let mut hits: Vec<&mc_core::timbres::Timbre> = cat.search(&query);
    if let Some(d) = is_drum {
        hits.retain(|t| t.is_drum == d);
    }
    if !bank_filter.is_empty() {
        hits.retain(|t| t.bank() == bank_filter);
    }
    let total = hits.len();
    let mut items: Vec<Value> = hits.iter().map(|t| {
        let (lo, hi) = t.range();
        json!({
            "id": t.id, "name": t.name, "category": t.category, "bank": t.bank(),
            "user": cat.is_user(&t.id),
            "is_drum": t.is_drum, "drum": t.drum, "envelope": t.envelope,
            "range": [lo, hi], "genres": t.genres, "tags": t.tags, "role": t.role,
            "zones": t.samples.len(), "description": t.description, "caution": t.caution,
            "pitch_map": mc_core::timbres::pitch_json(&t.pitch_map()),
        })
    }).collect();
    if !full {
        items = items.into_iter().skip(offset).take(limit).collect();
    }
    Json(json!({
        "installed": true,
        "version": cat.version,
        "sample_format": cat.sample_format,
        "banks": cat.bank_counts().iter().map(|(id, title, n)| json!({"id": id, "title": title, "count": n})).collect::<Vec<_>>(),
        "user_root": bank.user_root().map(|p| p.to_string_lossy().to_string()),
        "user_count": cat.user_count(),
        "total": total, "offset": offset, "limit": if full { total } else { limit },
        "instruments": items,
    })).into_response()
}

/// 单个音色的完整信息（含采样与可播放 URL）
async fn timbre_detail(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    let Some(bank) = &state.ctx.timbres else {
        return err_json(StatusCode::NOT_FOUND, "TIMBRES_MISSING", "音色库未安装");
    };
    match bank.detail(&id) {
        Some(v) => Json(v).into_response(),
        None => err_json(StatusCode::NOT_FOUND, "TIMBRE_NOT_FOUND", &format!("音色不存在：{id}")),
    }
}

/// 采样文件：`/timbres/<相对路径>`，路径限制在音色库目录内；`user/…` 落在用户音色目录
async fn timbre_file(State(state): State<Shared>, AxumPath(path): AxumPath<String>) -> Response {
    let clean = path.replace('\\', "/");
    let file = match &state.ctx.timbres {
        Some(bank) => match bank.absolute(&clean) {
            Ok(f) => f,
            Err(_) => return err_json(StatusCode::BAD_REQUEST, "BAD_PATH", "路径无效"),
        },
        None => {
            let Some(root) = &state.timbres else {
                return err_json(StatusCode::NOT_FOUND, "TIMBRES_MISSING", "音色库未安装");
            };
            if clean.split('/').any(|seg| seg == ".." || seg.is_empty() || seg.contains(':')) {
                return err_json(StatusCode::BAD_REQUEST, "BAD_PATH", "路径无效");
            }
            root.join(&clean)
        }
    };
    match tokio::fs::read(&file).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, content_type(&clean))
            .header(header::CACHE_CONTROL, "public, max-age=86400")
            .body(Body::from(bytes))
            .unwrap(),
        Err(_) => err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "采样文件缺失"),
    }
}

/// 「关于」：内容由 Rust 侧维护并渲染成 Markdown HTML
async fn about() -> Response {
    header_json(crate::about::json_value())
}

/// 导入音色：`{"path": "文件夹或文件", "is_drum": bool?, "root": MIDI?, "name": "音色名?"}`。
/// 文件夹里的 MP3 / WAV 会被复制到资料库 `timbres/user/`，写进 `catalog-user.json` 并立即热加载。
async fn timbre_import(State(state): State<Shared>, Json(body): Json<Value>) -> Response {
    let Some(bank) = &state.ctx.timbres else {
        return err_json(StatusCode::NOT_FOUND, "TIMBRES_MISSING", "音色库未安装");
    };
    if bank.user_root().is_none() {
        return err_json(StatusCode::CONFLICT, "TIMBRES_NO_USER_DIR", "用户音色目录不可用（资料库不可写）");
    }
    let raw = body.get("path").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if raw.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "BAD_ARGUMENT", "需要 path（装有 MP3 / WAV 的文件夹）");
    }
    let root = PathBuf::from(&raw);
    let force_drum = body.get("is_drum").and_then(|v| v.as_bool());
    let force_root = body.get("root").and_then(|v| v.as_i64());
    let given_name = body.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    match crate::timbres::import_timbres(bank, &root, force_drum, force_root, given_name.as_deref()) {
        Ok(v) => header_json(v),
        Err(e) => err_json(StatusCode::BAD_REQUEST, "IMPORT_FAILED", &e),
    }
}

/// 删除用户导入的音色（基础音色库里的音色不能删）
async fn timbre_delete(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    let Some(bank) = &state.ctx.timbres else {
        return err_json(StatusCode::NOT_FOUND, "TIMBRES_MISSING", "音色库未安装");
    };
    match bank.remove_user_timbre(&id) {
        Ok(removed) => header_json(json!({"deleted": true, "id": id, "files": removed.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>()})),
        Err(e) => err_json(StatusCode::NOT_FOUND, "TIMBRE_NOT_USER", &e),
    }
}

// ---------------------------------------------------------------------------
// 静态文件
// ---------------------------------------------------------------------------

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "md" => "text/markdown; charset=utf-8",
        _ => "application/octet-stream",
    }
}

async fn static_handler(State(state): State<Shared>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    let rel = if path == "/" { "index.html".to_string() } else { path.trim_start_matches('/').replace("..", "").to_string() };
    let allowed = rel == "index.html" || rel.starts_with("css/") || rel.starts_with("js/") || rel.starts_with("assets/") || rel == "favicon.ico" || rel == "agent.md";
    if !allowed {
        return err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "not found");
    }
    let file = state.web_root.join(&rel);
    match tokio::fs::read(&file).await {
        Ok(bytes) => {
            let ct = content_type(&rel);
            let mut b = Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, ct);
            if rel.ends_with(".html") || rel.ends_with(".js") || rel.ends_with(".css") {
                b = b.header(header::CACHE_CONTROL, "no-cache");
            }
            b.body(Body::from(bytes)).unwrap()
        }
        Err(_) => {
            if rel == "index.html" {
                err_json(StatusCode::NOT_FOUND, "WEB_ROOT_MISSING", &format!("未找到界面文件：{}（用 --web-root 指定 index.html 所在目录）", file.display()))
            } else {
                err_json(StatusCode::NOT_FOUND, "NOT_FOUND", "not found")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::safe_file_name;

    #[test]
    fn file_names_cannot_escape_target_dir() {
        assert_eq!(safe_file_name("a/b\\c", "x"), "abc");
        assert_eq!(safe_file_name("../..", "x"), "x");
        assert_eq!(safe_file_name("我的歌 1", "x"), "我的歌 1");
        assert_eq!(safe_file_name("", "fallback"), "fallback");
    }
}
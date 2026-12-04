//! 四种线上协议的请求 / 响应适配。
//!
//! 路由循环内部统一使用 OpenAI Chat Completions 的消息形状
//! （`{role, content, tool_calls}` / `{role:"tool", tool_call_id, content}`），
//! 这里负责按 provider 的接口类型翻译成实际请求，并把响应解析成统一的 [`Step`]。
//!
//! 支持：`openai-completions`、`openai-responses`、`anthropic-messages`、`google-generative-ai`。

use serde_json::{json, Value};

#[derive(Debug, Clone, Default)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Default)]
pub struct Step {
    pub text: String,
    /// 模型的思考过程（DeepSeek 的 reasoning_content / Anthropic 的 thinking 块 / Gemini 的 thought）
    pub thinking: String,
    pub tool_calls: Vec<ToolCall>,
    pub model: String,
    pub usage: Value,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

/// 按 provider 追加身份 / 路由头（OpenCode 需要每会话的 x-opencode-session）
fn identity_headers(provider: &str, base: &str, session: &str) -> Vec<(String, String)> {
    let mut out = vec![("user-agent".to_string(), format!("MusicComposerIII/{}", env!("CARGO_PKG_VERSION")))];
    let lower = base.to_lowercase();
    let is_opencode = provider == "opencode" || provider == "opencode-go" || lower.contains("opencode.ai");
    if is_opencode && !session.is_empty() {
        out.push(("x-opencode-session".into(), session.to_string()));
        out.push(("x-opencode-client".into(), "music-composer-iii".into()));
    }
    if provider == "nvidia" || lower.contains("integrate.api.nvidia.com") {
        out.push(("X-BILLING-INVOKE-ORIGIN".into(), "MusicComposer".into()));
    }
    out
}

fn trim_base(base: &str) -> &str {
    base.trim().trim_end_matches('/')
}

fn join(base: &str, path: &str) -> String {
    format!("{}{}", trim_base(base), path)
}

/// Anthropic 的 `max_tokens` 是必填项：模型目录没给出上限时才退回 8192，其余一律用模型自己的上限。
/// 其它协议不再做 8192 截断——长的工具调用（整轨 JSON）会被截断成非法 JSON，反而让写入失败。
fn required_max_tokens(max_tokens: u64) -> u64 {
    if max_tokens == 0 {
        8192
    } else {
        max_tokens
    }
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|p| {
                if let Some(s) = p.as_str() {
                    s.to_string()
                } else {
                    p.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string()
                }
            })
            .collect(),
        _ => String::new(),
    }
}

fn is_system(msg: &Value) -> bool {
    matches!(msg.get("role").and_then(|r| r.as_str()), Some("system") | Some("developer"))
}

/// 多段 system 合成一段
fn system_text(messages: &[Value]) -> String {
    messages.iter().filter(|m| is_system(m)).map(|m| text_of(&m["content"])).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// 取出会话消息（去掉 system）
fn conversation(messages: &[Value]) -> Vec<&Value> {
    messages.iter().filter(|m| !is_system(m)).collect()
}

// ---------------------------------------------------------------------------
// OpenAI Chat Completions
// ---------------------------------------------------------------------------

fn openai_completions(base: &str, model: &str, key: &str, messages: &[Value], tools: &[Value], temperature: f64, max_tokens: u64) -> Request {
    let url = if trim_base(base).ends_with("/chat/completions") {
        trim_base(base).to_string()
    } else {
        join(base, "/chat/completions")
    };
    let mut body = json!({"model": model, "messages": messages, "stream": false});
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["tool_choice"] = json!("auto");
    }
    if temperature > 0.0 {
        body["temperature"] = json!(temperature);
    }
    if max_tokens > 0 {
        body["max_tokens"] = json!(max_tokens);
    }
    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    if !key.is_empty() {
        headers.push(("authorization".into(), format!("Bearer {key}")));
    }
    Request { url, headers, body }
}

fn parse_openai_completions(data: &Value) -> Result<Step, String> {
    let message = data.get("choices").and_then(|c| c.get(0)).and_then(|c| c.get("message")).ok_or_else(|| "响应缺少 choices[0].message".to_string())?;
    let mut calls = Vec::new();
    if let Some(list) = message.get("tool_calls").and_then(|v| v.as_array()) {
        for (i, call) in list.iter().enumerate() {
            let name = call.get("function").and_then(|f| f.get("name")).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let raw = call.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or_else(|| json!({}));
            let arguments = match raw {
                Value::String(s) if s.trim().is_empty() => json!({}),
                Value::String(s) => serde_json::from_str(&s).unwrap_or_else(|_| json!({"__raw": s})),
                other => other,
            };
            calls.push(ToolCall {
                id: call.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| format!("call_{i}")),
                name,
                arguments,
            });
        }
    }
    let thinking = message
        .get("reasoning_content")
        .or_else(|| message.get("reasoning"))
        .or_else(|| message.get("thinking"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(Step {
        text: text_of(message.get("content").unwrap_or(&Value::Null)),
        thinking,
        tool_calls: calls,
        model: data.get("model").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        usage: data.get("usage").cloned().unwrap_or(Value::Null),
    })
}

// ---------------------------------------------------------------------------
// Anthropic Messages
// ---------------------------------------------------------------------------

fn anthropic_messages(base: &str, model: &str, key: &str, messages: &[Value], tools: &[Value], temperature: f64, max_tokens: u64) -> Request {
    let url = if trim_base(base).ends_with("/messages") {
        trim_base(base).to_string()
    } else if trim_base(base).ends_with("/v1") {
        join(base, "/messages")
    } else {
        join(base, "/v1/messages")
    };
    let mut out: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();
    let flush = |out: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if !pending.is_empty() {
            out.push(json!({"role": "user", "content": Value::Array(std::mem::take(pending))}));
        }
    };
    for msg in conversation(messages) {
        match msg.get("role").and_then(|r| r.as_str()).unwrap_or("") {
            "user" => {
                flush(&mut out, &mut pending_tool_results);
                let text = text_of(&msg["content"]);
                if !text.is_empty() {
                    out.push(json!({"role": "user", "content": [{"type": "text", "text": text}]}));
                }
            }
            "assistant" => {
                flush(&mut out, &mut pending_tool_results);
                let mut blocks: Vec<Value> = Vec::new();
                let text = text_of(&msg["content"]);
                if !text.is_empty() {
                    blocks.push(json!({"type": "text", "text": text}));
                }
                if let Some(calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let name = call.get("function").and_then(|f| f.get("name")).and_then(|v| v.as_str()).unwrap_or("");
                        let raw = call.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or_else(|| json!({}));
                        let input = match raw {
                            Value::String(s) => serde_json::from_str::<Value>(&s).unwrap_or_else(|_| json!({})),
                            other => other,
                        };
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": call.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                            "name": name,
                            "input": input,
                        }));
                    }
                }
                if !blocks.is_empty() {
                    out.push(json!({"role": "assistant", "content": blocks}));
                }
            }
            "tool" => {
                let id = msg.get("tool_call_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let content = text_of(&msg["content"]);
                pending_tool_results.push(json!({"type": "tool_result", "tool_use_id": id, "content": content}));
            }
            _ => {}
        }
    }
    flush(&mut out, &mut pending_tool_results);

    let mut body = json!({
        "model": model,
        "max_tokens": required_max_tokens(max_tokens),
        "messages": out,
    });
    let system = system_text(messages);
    if !system.is_empty() {
        body["system"] = json!(system);
    }
    if !tools.is_empty() {
        let anthropic_tools: Vec<Value> = tools
            .iter()
            .map(|t| {
                let f = t.get("function").unwrap_or(t);
                let mut tool = json!({
                    "name": f.get("name").cloned().unwrap_or(Value::Null),
                    "description": f.get("description").cloned().unwrap_or(Value::Null),
                    "input_schema": f.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                });
                if tool["description"].is_null() {
                    tool["description"] = json!("");
                }
                tool
            })
            .collect();
        body["tools"] = json!(anthropic_tools);
        body["tool_choice"] = json!({"type": "auto"});
    }
    if temperature > 0.0 {
        body["temperature"] = json!(temperature.min(1.0));
    }
    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    if !key.is_empty() {
        headers.push(("x-api-key".into(), key.to_string()));
    }
    headers.push(("anthropic-version".into(), "2023-06-01".into()));
    Request { url, headers, body }
}

fn parse_anthropic_messages(data: &Value) -> Result<Step, String> {
    let content = data.get("content").and_then(|v| v.as_array()).ok_or_else(|| "响应缺少 content 数组".to_string())?;
    let mut text = String::new();
    let mut thinking = String::new();
    let mut calls = Vec::new();
    for block in content {
        match block.get("type").and_then(|v| v.as_str()).unwrap_or("") {
            "text" => text.push_str(block.get("text").and_then(|v| v.as_str()).unwrap_or("")),
            "thinking" => thinking.push_str(block.get("thinking").and_then(|v| v.as_str()).unwrap_or("")),
            "reasoning" => thinking.push_str(block.get("text").and_then(|v| v.as_str()).unwrap_or("")),
            "tool_use" => calls.push(ToolCall {
                id: block.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                name: block.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                arguments: block.get("input").cloned().unwrap_or_else(|| json!({})),
            }),
            _ => {}
        }
    }
    Ok(Step {
        text,
        thinking,
        tool_calls: calls,
        model: data.get("model").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        usage: data.get("usage").cloned().unwrap_or(Value::Null),
    })
}

// ---------------------------------------------------------------------------
// Google Generative AI
// ---------------------------------------------------------------------------

fn google_generative(base: &str, model: &str, key: &str, messages: &[Value], tools: &[Value], temperature: f64, max_tokens: u64) -> Request {
    let base = trim_base(base);
    let url = if base.ends_with(":generateContent") {
        format!("{}?key={}", base, urlencoding(key))
    } else if base.contains("/models/") {
        format!("{}{}:generateContent?key={}", if base.ends_with('/') { "" } else { "" }, if base.ends_with(model) { "" } else { "" }, urlencoding(key))
    } else {
        format!("{}/models/{}:generateContent?key={}", base, model, urlencoding(key))
    };
    // 工具调用的 id → 名称映射（functionResponse 需要名称）
    let mut id_to_name = std::collections::HashMap::new();
    for msg in conversation(messages) {
        if let Some(calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
            for call in calls {
                let id = call.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let name = call.get("function").and_then(|f| f.get("name")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                if !id.is_empty() {
                    id_to_name.insert(id, name);
                }
            }
        }
    }
    let mut contents: Vec<Value> = Vec::new();
    for msg in conversation(messages) {
        match msg.get("role").and_then(|r| r.as_str()).unwrap_or("") {
            "user" => {
                let text = text_of(&msg["content"]);
                if !text.is_empty() {
                    contents.push(json!({"role": "user", "parts": [{"text": text}]}));
                }
            }
            "assistant" => {
                let mut parts: Vec<Value> = Vec::new();
                let text = text_of(&msg["content"]);
                if !text.is_empty() {
                    parts.push(json!({"text": text}));
                }
                if let Some(calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let name = call.get("function").and_then(|f| f.get("name")).and_then(|v| v.as_str()).unwrap_or("");
                        let raw = call.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or_else(|| json!({}));
                        let args = match raw {
                            Value::String(s) => serde_json::from_str::<Value>(&s).unwrap_or_else(|_| json!({})),
                            other => other,
                        };
                        parts.push(json!({"functionCall": {"name": name, "args": args}}));
                    }
                }
                if !parts.is_empty() {
                    contents.push(json!({"role": "model", "parts": parts}));
                }
            }
            "tool" => {
                let id = msg.get("tool_call_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let name = id_to_name.get(&id).cloned().unwrap_or_else(|| "tool".to_string());
                let raw = text_of(&msg["content"]);
                let response = serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| json!({"text": raw}));
                let part = json!({"functionResponse": {"name": name, "response": {"result": response}}});
                match contents.last_mut() {
                    Some(last) if last["role"] == "user" && last.get("parts").and_then(|p| p.as_array()).map(|a| a.iter().any(|x| x.get("functionResponse").is_some())).unwrap_or(false) => {
                        last["parts"].as_array_mut().unwrap().push(part);
                    }
                    _ => contents.push(json!({"role": "user", "parts": [part]})),
                }
            }
            _ => {}
        }
    }
    let mut body = json!({"contents": contents});
    let system = system_text(messages);
    if !system.is_empty() {
        body["system_instruction"] = json!({"parts": [{"text": system}]});
    }
    if !tools.is_empty() {
        let decls: Vec<Value> = tools
            .iter()
            .map(|t| {
                let f = t.get("function").unwrap_or(t);
                json!({
                    "name": f.get("name").cloned().unwrap_or(Value::Null),
                    "description": f.get("description").cloned().unwrap_or_else(|| json!("")),
                    "parameters": f.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                })
            })
            .collect();
        body["tools"] = json!([{"functionDeclarations": decls}]);
    }
    let mut gen = json!({});
    if temperature > 0.0 {
        gen["temperature"] = json!(temperature);
    }
    if max_tokens > 0 {
        gen["maxOutputTokens"] = json!(max_tokens);
    }
    if !gen.as_object().map(|m| m.is_empty()).unwrap_or(true) {
        body["generationConfig"] = gen;
    }
    Request { url, headers: vec![("content-type".into(), "application/json".into())], body }
}

fn parse_google_generative(data: &Value) -> Result<Step, String> {
    let candidate = data.get("candidates").and_then(|c| c.get(0)).ok_or_else(|| "响应缺少 candidates[0]".to_string())?;
    let parts = candidate.get("content").and_then(|c| c.get("parts")).and_then(|p| p.as_array()).cloned().unwrap_or_default();
    let mut text = String::new();
    let mut thinking = String::new();
    let mut calls = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
            if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                thinking.push_str(t);
            } else {
                text.push_str(t);
            }
        }
        if let Some(fc) = part.get("functionCall") {
            calls.push(ToolCall {
                id: format!("call_{i}"),
                name: fc.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                arguments: fc.get("args").cloned().unwrap_or_else(|| json!({})),
            });
        }
    }
    Ok(Step {
        text,
        thinking,
        tool_calls: calls,
        model: data.get("modelVersion").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        usage: data.get("usageMetadata").cloned().unwrap_or(Value::Null),
    })
}

// ---------------------------------------------------------------------------
// OpenAI Responses
// ---------------------------------------------------------------------------

fn openai_responses(base: &str, model: &str, key: &str, messages: &[Value], tools: &[Value], temperature: f64, max_tokens: u64) -> Request {
    let url = if trim_base(base).ends_with("/responses") { trim_base(base).to_string() } else { join(base, "/responses") };
    let mut input: Vec<Value> = Vec::new();
    for msg in messages {
        match msg.get("role").and_then(|r| r.as_str()).unwrap_or("") {
            "system" | "developer" => {
                input.push(json!({"role": "system", "content": [{"type": "input_text", "text": text_of(&msg["content"])}]}));
            }
            "user" => {
                input.push(json!({"role": "user", "content": [{"type": "input_text", "text": text_of(&msg["content"])}]}));
            }
            "assistant" => {
                let text = text_of(&msg["content"]);
                if !text.is_empty() {
                    input.push(json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}));
                }
                if let Some(calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let args = match call.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or_else(|| json!({})) {
                            Value::String(s) => s,
                            other => other.to_string(),
                        };
                        input.push(json!({
                            "type": "function_call",
                            "call_id": call.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                            "name": call.get("function").and_then(|f| f.get("name")).and_then(|v| v.as_str()).unwrap_or(""),
                            "arguments": args,
                        }));
                    }
                }
            }
            "tool" => {
                input.push(json!({
                    "type": "function_call_output",
                    "call_id": msg.get("tool_call_id").and_then(|v| v.as_str()).unwrap_or(""),
                    "output": text_of(&msg["content"]),
                }));
            }
            _ => {}
        }
    }
    let mut body = json!({"model": model, "input": input});
    if !tools.is_empty() {
        let defs: Vec<Value> = tools
            .iter()
            .map(|t| {
                let f = t.get("function").unwrap_or(t);
                json!({
                    "type": "function",
                    "name": f.get("name").cloned().unwrap_or(Value::Null),
                    "description": f.get("description").cloned().unwrap_or_else(|| json!("")),
                    "parameters": f.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                })
            })
            .collect();
        body["tools"] = json!(defs);
    }
    if temperature > 0.0 {
        body["temperature"] = json!(temperature);
    }
    if max_tokens > 0 {
        body["max_output_tokens"] = json!(max_tokens);
    }
    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    if !key.is_empty() {
        headers.push(("authorization".into(), format!("Bearer {key}")));
    }
    Request { url, headers, body }
}

fn parse_openai_responses(data: &Value) -> Result<Step, String> {
    let output = data.get("output").and_then(|v| v.as_array()).ok_or_else(|| "响应缺少 output 数组".to_string())?;
    let mut text = String::new();
    let mut thinking = String::new();
    let mut calls = Vec::new();
    for item in output {
        match item.get("type").and_then(|v| v.as_str()).unwrap_or("") {
            "message" => {
                if let Some(parts) = item.get("content").and_then(|v| v.as_array()) {
                    for p in parts {
                        text.push_str(p.get("text").and_then(|v| v.as_str()).unwrap_or(""));
                    }
                }
            }
            "reasoning" => {
                if let Some(parts) = item.get("summary").and_then(|v| v.as_array()) {
                    for p in parts {
                        thinking.push_str(p.get("text").and_then(|v| v.as_str()).unwrap_or(""));
                    }
                }
            }
            "function_call" => {
                let raw = item.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let arguments = match raw {
                    Value::String(s) => serde_json::from_str(&s).unwrap_or_else(|_| json!({})),
                    other => other,
                };
                calls.push(ToolCall {
                    id: item.get("call_id").or_else(|| item.get("id")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    name: item.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    arguments,
                });
            }
            _ => {}
        }
    }
    Ok(Step {
        text,
        thinking,
        tool_calls: calls,
        model: data.get("model").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        usage: data.get("usage").cloned().unwrap_or(Value::Null),
    })
}

fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------

/// 构造请求；`api` 必须是 [`mc_core::models::SUPPORTED_APIS`] 之一
#[allow(clippy::too_many_arguments)]
pub fn build(api: &str, base: &str, model: &str, key: &str, messages: &[Value], tools: &[Value], temperature: f64, max_tokens: u64) -> Result<Request, String> {
    if base.trim().is_empty() {
        return Err("缺少接口地址（base URL）".into());
    }
    match api {
        "openai-completions" => Ok(openai_completions(base, model, key, messages, tools, temperature, max_tokens)),
        "openai-responses" => Ok(openai_responses(base, model, key, messages, tools, temperature, max_tokens)),
        "anthropic-messages" => Ok(anthropic_messages(base, model, key, messages, tools, temperature, max_tokens)),
        "google-generative-ai" => Ok(google_generative(base, model, key, messages, tools, temperature, max_tokens)),
        other => Err(format!("暂不支持 {other} 接口（可用：{}）", mc_core::models::SUPPORTED_APIS.join(" / "))),
    }
}

/// 在 [`build`] 的基础上按 provider 追加身份头（OpenCode 的 `x-opencode-session` 等）
#[allow(clippy::too_many_arguments)]
pub fn build_for(provider: &str, session: &str, api: &str, base: &str, model: &str, key: &str, messages: &[Value], tools: &[Value], temperature: f64, max_tokens: u64) -> Result<Request, String> {
    let mut req = build(api, base, model, key, messages, tools, temperature, max_tokens)?;
    req.headers.extend(identity_headers(provider, base, session));
    Ok(req)
}

/// 思考强度档位（空 = 不发任何字段，交给 provider 默认）
pub const REASONING_EFFORTS: &[&str] = &["", "none", "low", "medium", "high"];

/// 规范化用户填的档位：none / minimal / off / 关 → none；其余只认 low / medium / high
pub fn normalize_effort(v: &str) -> String {
    let v = v.trim().to_ascii_lowercase();
    match v.as_str() {
        "" => String::new(),
        "none" | "minimal" | "off" | "false" | "关" | "无" => "none".into(),
        "low" | "medium" | "high" => v,
        _ => String::new(),
    }
}

/// 按接口协议把思考强度写进请求体。
///
/// * openai-completions：`reasoning_effort`（OpenAI / OpenRouter / 多数兼容网关；`none` 原样下发）
/// * openai-responses：`reasoning.effort`
/// * anthropic-messages：`thinking.budget_tokens`（low 2048 / medium 8192 / high 32768）；开启思考时 Anthropic 不接受 `temperature`，一并去掉
/// * google-generative-ai：`generationConfig.thinkingConfig.thinkingBudget`（low 1024 / medium 8192 / high 24576；`none` = 0）
///
/// 网关不认这些字段时由调用方 [`strip_reasoning`] 后重试。
pub fn apply_reasoning(req: &mut Request, api: &str, effort: &str) {
    let effort = normalize_effort(effort);
    match api {
        "openai-completions" => {
            if !effort.is_empty() {
                req.body["reasoning_effort"] = json!(effort);
            }
        }
        "openai-responses" => {
            if !effort.is_empty() {
                req.body["reasoning"] = json!({"effort": effort});
            }
        }
        "anthropic-messages" => {
            let budget = match effort.as_str() {
                "low" => 2048,
                "medium" => 8192,
                "high" => 32768,
                _ => 0,
            };
            if budget > 0 {
                let max_tokens = req.body.get("max_tokens").and_then(|v| v.as_u64()).unwrap_or(8192);
                if max_tokens <= budget {
                    req.body["max_tokens"] = json!(budget + 4096);
                }
                req.body["thinking"] = json!({"type": "enabled", "budget_tokens": budget});
                // Anthropic：开启 extended thinking 时只能用默认温度，带 temperature 会 400
                if let Some(obj) = req.body.as_object_mut() {
                    obj.remove("temperature");
                }
            } else if let Some(obj) = req.body.as_object_mut() {
                // none = 明确不开思考
                obj.remove("thinking");
            }
        }
        "google-generative-ai" => {
            if !effort.is_empty() {
                let budget = match effort.as_str() {
                    "low" => 1024,
                    "medium" => 8192,
                    "high" => 24576,
                    _ => 0,
                };
                let gc = req.body.as_object_mut().map(|o| o.entry("generationConfig").or_insert_with(|| json!({})));
                if let Some(gc) = gc {
                    gc["thinkingConfig"] = json!({"thinkingBudget": budget});
                }
            }
        }
        _ => {}
    }
}

/// 去掉 [`apply_reasoning`] 写进请求体的字段（网关返回 400 时重试用）
pub fn strip_reasoning(req: &mut Request, api: &str) {
    let Some(obj) = req.body.as_object_mut() else { return };
    match api {
        "openai-completions" => {
            obj.remove("reasoning_effort");
        }
        "openai-responses" => {
            obj.remove("reasoning");
        }
        "anthropic-messages" => {
            obj.remove("thinking");
        }
        "google-generative-ai" => {
            if let Some(gc) = obj.get_mut("generationConfig").and_then(|v| v.as_object_mut()) {
                gc.remove("thinkingConfig");
            }
        }
        _ => {}
    }
}

/// 流式增量
pub enum Delta {
    Text(String),
    Thinking(String),
}

/// SSE 事件回调的流向：继续读 / 正常结束 / 出错
enum Flow {
    Continue,
    Stop,
    Error(String),
}
use Flow::{Continue, Stop};

/// 工具调用参数聚合：(id, name, 累计的参数 JSON 字符串)
type CallMap = std::collections::BTreeMap<i64, (String, String, String)>;

/// 流式请求（openai-completions）：逐块解析 SSE，回调文本 / 思考增量，返回聚合后的 Step。
/// `req` 由调用方用 [`build_for`] 构造（思考强度等字段已按协议写好），这里只改成流式并发出去。
pub fn stream_openai(
    mut req: Request,
    on_delta: &mut dyn FnMut(Delta),
    cancel: &dyn Fn() -> bool,
) -> Result<Step, String> {
    req.body["stream"] = json!(true);
    req.body["stream_options"] = json!({"include_usage": true});
    let mut body = post_stream(&req)?;
    if let StreamBody::Json(data) = body {
        return parse("openai-completions", &data).map_err(|e| format!("响应解析失败：{e}"));
    }
    let StreamBody::Sse(reader) = &mut body else { unreachable!("Json 分支已在上面返回") };
    let mut text = String::new();
    let mut thinking = String::new();
    let mut model_out = String::new();
    let mut usage = Value::Null;
    let mut calls = CallMap::new();
    read_sse(reader, cancel, &mut |payload| {
        if payload == "[DONE]" {
            return Stop;
        }
        let v: Value = match serde_json::from_str(payload) {
            Ok(v) => v,
            Err(_) => return Continue,
        };
        if let Some(m) = v.get("model").and_then(|m| m.as_str()) {
            if !m.is_empty() {
                model_out = m.to_string();
            }
        }
        if let Some(u) = v.get("usage") {
            if !u.is_null() {
                usage = u.clone();
            }
        }
        let Some(delta) = v.get("choices").and_then(|c| c.get(0)).and_then(|c| c.get("delta")) else { return Continue };
        if let Some(t) = delta.get("content").and_then(|c| c.as_str()) {
            if !t.is_empty() {
                text.push_str(t);
                on_delta(Delta::Text(t.to_string()));
            }
        }
        let reason = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .or_else(|| delta.get("thinking"))
            .and_then(|c| c.as_str());
        if let Some(r) = reason {
            if !r.is_empty() {
                thinking.push_str(r);
                on_delta(Delta::Thinking(r.to_string()));
            }
        }
        if let Some(tc) = delta.get("tool_calls").and_then(|v| v.as_array()) {
            for (pos, call_delta) in tc.iter().enumerate() {
                let idx = call_delta.get("index").and_then(|v| v.as_i64()).unwrap_or(pos as i64);
                let entry = calls.entry(idx).or_default();
                if let Some(id) = call_delta.get("id").and_then(|v| v.as_str()) {
                    entry.0 = id.to_string();
                }
                if let Some(name) = call_delta.get("function").and_then(|f| f.get("name")).and_then(|v| v.as_str()) {
                    entry.1.push_str(name);
                }
                if let Some(args) = call_delta.get("function").and_then(|f| f.get("arguments")).and_then(|v| v.as_str()) {
                    entry.2.push_str(args);
                }
            }
        }
        Continue
    })?;
    Ok(finish_step(text, thinking, model_out, usage, calls))
}

/// 流式请求（anthropic-messages）：`stream: true` 后是 SSE 事件流：
/// message_start / content_block_start(tool_use) / content_block_delta(text_delta | thinking_delta | input_json_delta) /
/// message_delta(usage) / message_stop / error
pub fn stream_anthropic(mut req: Request, on_delta: &mut dyn FnMut(Delta), cancel: &dyn Fn() -> bool) -> Result<Step, String> {
    req.body["stream"] = json!(true);
    let mut body = post_stream(&req)?;
    if let StreamBody::Json(data) = body {
        return parse("anthropic-messages", &data).map_err(|e| format!("响应解析失败：{e}"));
    }
    let StreamBody::Sse(reader) = &mut body else { unreachable!("Json 分支已在上面返回") };
    let mut text = String::new();
    let mut thinking = String::new();
    let mut model_out = String::new();
    let mut usage = Value::Null;
    let mut calls = CallMap::new();
    read_sse(reader, cancel, &mut |payload| {
        let v: Value = match serde_json::from_str(payload) {
            Ok(v) => v,
            Err(_) => return Continue,
        };
        match v.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "message_start" => {
                if let Some(m) = v.pointer("/message/model").and_then(|m| m.as_str()) {
                    model_out = m.to_string();
                }
                if let Some(u) = v.pointer("/message/usage") {
                    usage = u.clone();
                }
            }
            "content_block_start" => {
                let index = v.get("index").and_then(|i| i.as_i64()).unwrap_or(0);
                if v.pointer("/content_block/type").and_then(|t| t.as_str()) == Some("tool_use") {
                    let id = v.pointer("/content_block/id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let name = v.pointer("/content_block/name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    calls.insert(index, (id, name, String::new()));
                }
            }
            "content_block_delta" => {
                let index = v.get("index").and_then(|i| i.as_i64()).unwrap_or(0);
                let Some(d) = v.get("delta") else { return Continue };
                match d.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                    "text_delta" => {
                        if let Some(t) = d.get("text").and_then(|t| t.as_str()) {
                            if !t.is_empty() {
                                text.push_str(t);
                                on_delta(Delta::Text(t.to_string()));
                            }
                        }
                    }
                    "thinking_delta" => {
                        if let Some(t) = d.get("thinking").and_then(|t| t.as_str()) {
                            if !t.is_empty() {
                                thinking.push_str(t);
                                on_delta(Delta::Thinking(t.to_string()));
                            }
                        }
                    }
                    "input_json_delta" => {
                        if let Some(p) = d.get("partial_json").and_then(|t| t.as_str()) {
                            if let Some(entry) = calls.get_mut(&index) {
                                entry.2.push_str(p);
                            }
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(u) = v.get("usage") {
                    // 累计用量：后来的字段覆盖前面的
                    if let (Some(obj), Some(new)) = (usage.as_object_mut(), u.as_object()) {
                        for (k, val) in new {
                            obj.insert(k.clone(), val.clone());
                        }
                    } else {
                        usage = u.clone();
                    }
                }
            }
            "message_stop" => return Stop,
            "error" => {
                let msg = v.get("error").map(|e| e.to_string()).unwrap_or_else(|| payload.to_string());
                return Flow::Error(format!("模型返回错误：{}", msg.chars().take(400).collect::<String>()));
            }
            _ => {}
        }
        Continue
    })?;
    Ok(finish_step(text, thinking, model_out, usage, calls))
}

/// 流式请求（google-generative-ai）：`:streamGenerateContent?alt=sse`，每个 data 是一个完整的 GenerateContentResponse 分块
/// （函数调用整块到达，没有参数增量）
pub fn stream_google(mut req: Request, on_delta: &mut dyn FnMut(Delta), cancel: &dyn Fn() -> bool) -> Result<Step, String> {
    req.url = req.url.replace(":generateContent?", ":streamGenerateContent?alt=sse&");
    let mut body = post_stream(&req)?;
    if let StreamBody::Json(data) = body {
        return parse("google-generative-ai", &data).map_err(|e| format!("响应解析失败：{e}"));
    }
    let StreamBody::Sse(reader) = &mut body else { unreachable!("Json 分支已在上面返回") };
    let mut text = String::new();
    let mut thinking = String::new();
    let mut model_out = String::new();
    let mut usage = Value::Null;
    let mut calls = CallMap::new();
    let mut seq = 0i64;
    read_sse(reader, cancel, &mut |payload| {
        let v: Value = match serde_json::from_str(payload) {
            Ok(v) => v,
            Err(_) => return Continue,
        };
        if let Some(m) = v.get("modelVersion").and_then(|m| m.as_str()) {
            if !m.is_empty() {
                model_out = m.to_string();
            }
        }
        if let Some(u) = v.get("usageMetadata") {
            if !u.is_null() {
                usage = u.clone();
            }
        }
        if let Some(err) = v.get("error") {
            return Flow::Error(format!("模型返回错误：{}", err.to_string().chars().take(400).collect::<String>()));
        }
        let Some(parts) = v.pointer("/candidates/0/content/parts").and_then(|p| p.as_array()) else { return Continue };
        for part in parts {
            if let Some(t) = part.get("text").and_then(|t| t.as_str()) {
                if part.get("thought").and_then(|x| x.as_bool()).unwrap_or(false) {
                    thinking.push_str(t);
                    on_delta(Delta::Thinking(t.to_string()));
                } else {
                    text.push_str(t);
                    on_delta(Delta::Text(t.to_string()));
                }
            }
            if let Some(fc) = part.get("functionCall") {
                let args = fc.get("args").cloned().unwrap_or_else(|| json!({})).to_string();
                calls.insert(seq, (format!("call_{seq}"), fc.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(), args));
                seq += 1;
            }
        }
        Continue
    })?;
    Ok(finish_step(text, thinking, model_out, usage, calls))
}

/// 流式请求（openai-responses）：`stream: true` 后是带 type 的事件流：
/// response.output_text.delta / response.reasoning_text.delta / response.output_item.added(function_call) /
/// response.function_call_arguments.delta|done / response.completed / response.failed
pub fn stream_responses(mut req: Request, on_delta: &mut dyn FnMut(Delta), cancel: &dyn Fn() -> bool) -> Result<Step, String> {
    req.body["stream"] = json!(true);
    let mut body = post_stream(&req)?;
    if let StreamBody::Json(data) = body {
        return parse("openai-responses", &data).map_err(|e| format!("响应解析失败：{e}"));
    }
    let StreamBody::Sse(reader) = &mut body else { unreachable!("Json 分支已在上面返回") };
    let mut text = String::new();
    let mut thinking = String::new();
    let mut model_out = String::new();
    let mut usage = Value::Null;
    let mut calls = CallMap::new();
    read_sse(reader, cancel, &mut |payload| {
        let v: Value = match serde_json::from_str(payload) {
            Ok(v) => v,
            Err(_) => return Continue,
        };
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let piece = || v.get("delta").and_then(|d| d.as_str()).unwrap_or("");
        match ty {
            "response.output_text.delta" => {
                let t = piece();
                if !t.is_empty() {
                    text.push_str(t);
                    on_delta(Delta::Text(t.to_string()));
                }
            }
            "response.reasoning_text.delta" | "response.reasoning_summary_text.delta" => {
                let t = piece();
                if !t.is_empty() {
                    thinking.push_str(t);
                    on_delta(Delta::Thinking(t.to_string()));
                }
            }
            "response.output_item.added" => {
                if v.pointer("/item/type").and_then(|t| t.as_str()) == Some("function_call") {
                    let idx = v.get("output_index").and_then(|i| i.as_i64()).unwrap_or(calls.len() as i64);
                    let id = v.pointer("/item/call_id").or_else(|| v.pointer("/item/id")).and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let name = v.pointer("/item/name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let args = v.pointer("/item/arguments").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    calls.insert(idx, (id, name, args));
                }
            }
            "response.function_call_arguments.delta" => {
                let idx = v.get("output_index").and_then(|i| i.as_i64()).unwrap_or(0);
                if let Some(entry) = calls.get_mut(&idx) {
                    entry.2.push_str(piece());
                }
            }
            "response.function_call_arguments.done" => {
                let idx = v.get("output_index").and_then(|i| i.as_i64()).unwrap_or(0);
                if let Some(entry) = calls.get_mut(&idx) {
                    if let Some(a) = v.get("arguments").and_then(|a| a.as_str()) {
                        entry.2 = a.to_string();
                    }
                }
            }
            "response.completed" | "response.incomplete" => {
                if let Some(m) = v.pointer("/response/model").and_then(|m| m.as_str()) {
                    model_out = m.to_string();
                }
                if let Some(u) = v.get("response").and_then(|r| r.get("usage")) {
                    usage = u.clone();
                }
                return Stop;
            }
            "response.failed" | "error" => {
                let msg = v.get("error").or_else(|| v.pointer("/response/error")).map(|e| e.to_string()).unwrap_or_else(|| payload.to_string());
                return Flow::Error(format!("模型返回错误：{}", msg.chars().take(400).collect::<String>()));
            }
            _ => {}
        }
        Continue
    })?;
    Ok(finish_step(text, thinking, model_out, usage, calls))
}

/// 聚合后的工具调用参数：空 → `{}`；解析不了 → `{"__raw": …}`（内核据此判断是否被输出上限截断）
fn finish_step(text: String, thinking: String, model: String, usage: Value, calls: CallMap) -> Step {
    let tool_calls = calls
        .into_values()
        .map(|(id, name, args)| ToolCall {
            id,
            name,
            arguments: if args.trim().is_empty() { json!({}) } else { serde_json::from_str(&args).unwrap_or_else(|_| json!({"__raw": args})) },
        })
        .collect();
    Step { text, thinking, tool_calls, model, usage }
}

/// 流式响应的两种形态：网关忽略 stream 直接回整段 JSON，或者真的 SSE
enum StreamBody {
    Json(Value),
    Sse(std::io::BufReader<Box<dyn std::io::Read + Send>>),
}

/// 发出流式请求。不设任何响应超时：上下文长时模型可能先思考几分钟才吐第一个字节，读超时会把这种正常等待判成失败。
/// 只保留连接超时（连不上网关时快速失败）；「停止」与「无响应判定」由调用方每 150ms 检查，不依赖 socket 超时。
fn post_stream(req: &Request) -> Result<StreamBody, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(20))
        .build();
    let mut call = agent.post(&req.url);
    for (k, v) in &req.headers {
        if k != "content-type" {
            call = call.set(k, v);
        }
    }
    let resp = call.send_json(&req.body).map_err(|e| match e {
        ureq::Error::Status(code, r) => {
            let detail = r.into_string().unwrap_or_default();
            format!("HTTP {code}：{}", detail.chars().take(300).collect::<String>())
        }
        other => format!("请求失败：{other}"),
    })?;
    // 有的网关忽略 stream 直接回整段 JSON：按非流式解析，而不是把 JSON 当 SSE 读到 EOF 得到空结果
    let ct = resp.content_type().to_ascii_lowercase();
    if ct.contains("application/json") && !ct.contains("event-stream") {
        let data: Value = resp.into_json().map_err(|e| format!("大模型接口返回的不是 JSON：{e}"))?;
        return Ok(StreamBody::Json(data));
    }
    Ok(StreamBody::Sse(std::io::BufReader::new(Box::new(resp.into_reader()))))
}

/// 逐行读取 SSE：只看 `data:` 行（去掉前缀并 trim），`[DONE]` 与空行交给回调判断。
/// 回调返回 Stop 时正常结束，返回 Error 时带着错误结束；每行之前检查取消。
fn read_sse(reader: &mut dyn std::io::BufRead, cancel: &dyn Fn() -> bool, on_data: &mut dyn FnMut(&str) -> Flow) -> Result<(), String> {
    let mut line = String::new();
    loop {
        if cancel() {
            return Err("任务已取消".into());
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            // 没有读超时后这里只会遇到真正的网络错误；连接被网关断开时按失败处理（上层会重试）
            Err(e) => return Err(format!("读取流失败：{e}")),
        }
        let Some(payload) = line.trim_end().strip_prefix("data:") else { continue };
        let payload = payload.trim();
        if payload.is_empty() {
            continue;
        }
        match on_data(payload) {
            Continue => {}
            Stop => break,
            Flow::Error(e) => return Err(e),
        }
    }
    Ok(())
}

pub fn parse(api: &str, data: &Value) -> Result<Step, String> {
    match api {
        "openai-completions" => parse_openai_completions(data),
        "openai-responses" => parse_openai_responses(data),
        "anthropic-messages" => parse_anthropic_messages(data),
        "google-generative-ai" => parse_google_generative(data),
        other => Err(format!("暂不支持 {other} 接口")),
    }
}

#[test]
fn stream_openai_assembles_deltas_and_tool_calls() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        // 读到完整请求（含 Content-Length 指定的 body）再回复：只 read 一次会在关闭时留下未读数据，
        // Windows 上会发 RST，客户端偶发「远程主机强迫关闭了一个现有的连接」。
        let mut buf: Vec<u8> = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            let n = match sock.read(&mut tmp) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            buf.extend_from_slice(&tmp[..n]);
            let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
            let head = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
            let len = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                .unwrap_or(0);
            if buf.len() >= pos + 4 + len {
                break;
            }
        }
        let body = [
            "data: {\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning_content\":\"想\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"好\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"music_status\",\"arguments\":\"{\\\"a\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"1}\"}}]}}]}\n\n",
            "data: [DONE]\n\n",
        ]
        .concat();
        let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body);
        let _ = sock.write_all(resp.as_bytes());
    });
    let mut deltas = Vec::new();
    let mut on = |d: Delta| match d {
        Delta::Text(t) => deltas.push(format!("text:{t}")),
        Delta::Thinking(t) => deltas.push(format!("think:{t}")),
    };
    let mut req = build_for("mock", "s", "openai-completions", &format!("http://{addr}/v1"), "m", "k", &[], &[], 0.0, 64).unwrap();
    let step = stream_openai(req, &mut on, &|| false).unwrap();
    server.join().unwrap();
    assert_eq!(step.text, "你好");
    assert_eq!(step.thinking, "想");
    assert_eq!(step.tool_calls.len(), 1);
    assert_eq!(step.tool_calls[0].name, "music_status");
    assert_eq!(step.tool_calls[0].arguments["a"], 1);
    assert_eq!(deltas, vec!["think:想", "text:你", "text:好"]);
}

/// 起一个只回一次 SSE 的 mock 网关（读完整个请求再回，避免 Windows 上的 RST）
fn serve_sse(content_type: String, body: String) -> (std::net::SocketAddr, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf: Vec<u8> = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            let n = match sock.read(&mut tmp) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            buf.extend_from_slice(&tmp[..n]);
            let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
            let head = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
            let len = head.lines().find_map(|l| l.strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
            if buf.len() >= pos + 4 + len {
                break;
            }
        }
        let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body);
        let _ = sock.write_all(resp.as_bytes());
    });
    (addr, handle)
}

#[test]
fn stream_anthropic_assembles_blocks_and_tool_use() {
    let body = [
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"MiniMax-M4\",\"usage\":{\"input_tokens\":12,\"output_tokens\":1}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"先看\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"乐谱\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"好的\"}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"music_compose\",\"input\":{}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"project_id\\\":\\\"p1\\\",\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"save\\\":true}\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":99}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    ]
    .concat();
    let (addr, server) = serve_sse("text/event-stream".to_string(), body);
    let mut deltas = Vec::new();
    let mut on = |d: Delta| match d {
        Delta::Text(t) => deltas.push(format!("text:{t}")),
        Delta::Thinking(t) => deltas.push(format!("think:{t}")),
    };
    let mut req = build_for("mock", "s", "anthropic-messages", &format!("http://{addr}"), "m", "k", &[], &[], 0.0, 64).unwrap();
    let step = stream_anthropic(req, &mut on, &|| false).unwrap();
    server.join().unwrap();
    assert_eq!(step.text, "好的");
    assert_eq!(step.thinking, "先看乐谱");
    assert_eq!(step.model, "MiniMax-M4");
    assert_eq!(step.usage["output_tokens"], 99, "后面的 usage 字段覆盖前面的");
    assert_eq!(step.usage["input_tokens"], 12);
    assert_eq!(step.tool_calls.len(), 1);
    assert_eq!(step.tool_calls[0].id, "toolu_1");
    assert_eq!(step.tool_calls[0].name, "music_compose");
    assert_eq!(step.tool_calls[0].arguments["project_id"], "p1");
    assert_eq!(step.tool_calls[0].arguments["save"], true);
    assert_eq!(deltas, vec!["think:先看", "think:乐谱", "text:好的"]);
}

#[test]
fn stream_anthropic_reports_error_events() {
    let body = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n".to_string();
    let (addr, server) = serve_sse("text/event-stream".to_string(), body);
    let mut req = build_for("mock", "s", "anthropic-messages", &format!("http://{addr}"), "m", "k", &[], &[], 0.0, 64).unwrap();
    let e = stream_anthropic(req, &mut |_| {}, &|| false).unwrap_err();
    server.join().unwrap();
    assert!(e.contains("Overloaded"), "{e}");
}

#[test]
fn stream_google_assembles_chunks_and_function_calls() {
    let body = [
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"想一想\",\"thought\":true}]}}],\"modelVersion\":\"gemini-mock\"}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"来了\"},{\"functionCall\":{\"name\":\"music_status\",\"args\":{\"project_id\":\"p1\"}}}]}}],\"usageMetadata\":{\"totalTokenCount\":7}}\n\n",
    ]
    .concat();
    let (addr, server) = serve_sse("text/event-stream".to_string(), body);
    let mut deltas = Vec::new();
    let mut on = |d: Delta| match d {
        Delta::Text(t) => deltas.push(format!("text:{t}")),
        Delta::Thinking(t) => deltas.push(format!("think:{t}")),
    };
    let mut req = build_for("mock", "s", "google-generative-ai", &format!("http://{addr}/v1beta"), "gem", "k", &[], &[], 0.0, 64).unwrap();
    assert!(req.url.contains(":generateContent?"), "构造时是非流式地址：{}", req.url);
    let step = stream_google(req, &mut on, &|| false).unwrap();
    server.join().unwrap();
    assert_eq!(step.text, "来了");
    assert_eq!(step.thinking, "想一想");
    assert_eq!(step.model, "gemini-mock");
    assert_eq!(step.usage["totalTokenCount"], 7);
    assert_eq!(step.tool_calls.len(), 1);
    assert_eq!(step.tool_calls[0].name, "music_status");
    assert_eq!(step.tool_calls[0].arguments["project_id"], "p1");
    assert_eq!(deltas, vec!["think:想一想", "text:来了"]);
}

#[test]
fn stream_responses_assembles_events() {
    let body = [
        "event: response.reasoning_text.delta\ndata: {\"type\":\"response.reasoning_text.delta\",\"delta\":\"思考中\"}\n\n",
        "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"完成\"}\n\n",
        "event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"function_call\",\"call_id\":\"call_9\",\"name\":\"music_polish\",\"arguments\":\"\"}}\n\n",
        "event: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":0,\"delta\":\"{\\\"preset\\\":\"}\n\n",
        "event: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":0,\"delta\":\"\\\"warm\\\"}\"}\n\n",
        "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"model\":\"gpt-mock\",\"usage\":{\"input_tokens\":3,\"output_tokens\":5}}}\n\n",
    ]
    .concat();
    let (addr, server) = serve_sse("text/event-stream".to_string(), body);
    let mut deltas = Vec::new();
    let mut on = |d: Delta| match d {
        Delta::Text(t) => deltas.push(format!("text:{t}")),
        Delta::Thinking(t) => deltas.push(format!("think:{t}")),
    };
    let mut req = build_for("mock", "s", "openai-responses", &format!("http://{addr}/v1"), "m", "k", &[], &[], 0.0, 64).unwrap();
    let step = stream_responses(req, &mut on, &|| false).unwrap();
    server.join().unwrap();
    assert_eq!(step.text, "完成");
    assert_eq!(step.thinking, "思考中");
    assert_eq!(step.model, "gpt-mock");
    assert_eq!(step.usage["output_tokens"], 5);
    assert_eq!(step.tool_calls.len(), 1);
    assert_eq!(step.tool_calls[0].id, "call_9");
    assert_eq!(step.tool_calls[0].arguments["preset"], "warm");
    assert_eq!(deltas, vec!["think:思考中", "text:完成"]);
}

#[test]
fn stream_falls_back_to_json_when_gateway_ignores_stream() {
    let (addr, server) = serve_sse("application/json".to_string(), r#"{"content":[{"type":"text","text":"直接回 JSON"}],"usage":{"output_tokens":2}}"#.to_string());
    let mut req = build_for("mock", "s", "anthropic-messages", &format!("http://{addr}"), "m", "k", &[], &[], 0.0, 64).unwrap();
    let step = stream_anthropic(req, &mut |_| {}, &|| false).unwrap();
    server.join().unwrap();
    assert_eq!(step.text, "直接回 JSON");
}
#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> Vec<Value> {
        vec![
            json!({"role": "system", "content": "你是作曲助手"}),
            json!({"role": "user", "content": "写一段"}),
            json!({"role": "assistant", "content": null, "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": "music_status", "arguments": "{\"a\":1}"}}]}),
            json!({"role": "tool", "tool_call_id": "call_1", "content": "{\"ok\":true}"}),
        ]
    }

    fn tool_defs() -> Vec<Value> {
        vec![json!({"type": "function", "function": {"name": "music_status", "description": "状态", "parameters": {"type": "object", "properties": {}}}})]
    }

    #[test]
    fn openai_completions_shape() {
        let r = build("openai-completions", "https://api.deepseek.com", "deepseek-v4-flash", "k", &history(), &tool_defs(), 0.3, 0).unwrap();
        assert_eq!(r.url, "https://api.deepseek.com/chat/completions");
        assert!(r.headers.iter().any(|(k, v)| k == "authorization" && v == "Bearer k"));
        assert_eq!(r.body["messages"].as_array().unwrap().len(), 4);
        assert_eq!(r.body["tools"].as_array().unwrap().len(), 1);
        assert_eq!(r.body["tool_choice"], "auto");
        assert_eq!(r.body["temperature"], 0.3);
        // 已是完整端点时不重复拼接
        let r2 = build("openai-completions", "https://x/v1/chat/completions", "m", "", &[], &[], 0.0, 0).unwrap();
        assert_eq!(r2.url, "https://x/v1/chat/completions");
    }

    #[test]
    fn output_limit_is_not_clamped() {
        let r = build("openai-completions", "https://api.deepseek.com", "deepseek-v4.1-flash", "k", &history(), &tool_defs(), 0.3, 384000).unwrap();
        assert_eq!(r.body["max_tokens"], 384000, "模型上限原样下发，不再 min(8192)");
        let r0 = build("openai-completions", "https://api.deepseek.com", "m", "k", &history(), &tool_defs(), 0.3, 0).unwrap();
        assert!(r0.body.get("max_tokens").is_none(), "未知上限时不发 max_tokens，交给 provider 默认");
        let a0 = build("anthropic-messages", "https://api.anthropic.com", "m", "k", &history(), &tool_defs(), 0.2, 0).unwrap();
        assert_eq!(a0.body["max_tokens"], 8192, "Anthropic 必填，未知时退回 8192");
        let g = build("google-generative-ai", "https://generativelanguage.googleapis.com/v1beta", "gemini-3-pro", "AIza", &history(), &tool_defs(), 0.0, 65536).unwrap();
        assert_eq!(g.body["generationConfig"]["maxOutputTokens"], 65536);
    }

    #[test]
    fn reasoning_effort_is_mapped_per_protocol_and_strippable() {
        let hist = history();
        let defs = tool_defs();
        // openai-completions
        let mut r = build("openai-completions", "https://x", "m", "k", &hist, &defs, 0.3, 0).unwrap();
        apply_reasoning(&mut r, "openai-completions", "High");
        assert_eq!(r.body["reasoning_effort"], "high");
        strip_reasoning(&mut r, "openai-completions");
        assert!(r.body.get("reasoning_effort").is_none());
        // none 原样下发；空 / 不认识的值不发字段
        apply_reasoning(&mut r, "openai-completions", "minimal");
        assert_eq!(r.body["reasoning_effort"], "none");
        strip_reasoning(&mut r, "openai-completions");
        apply_reasoning(&mut r, "openai-completions", "");
        assert!(r.body.get("reasoning_effort").is_none());
        apply_reasoning(&mut r, "openai-completions", "ultra");
        assert!(r.body.get("reasoning_effort").is_none());
        // openai-responses
        let mut r = build("openai-responses", "https://x", "m", "k", &hist, &defs, 0.3, 0).unwrap();
        apply_reasoning(&mut r, "openai-responses", "low");
        assert_eq!(r.body["reasoning"]["effort"], "low");
        strip_reasoning(&mut r, "openai-responses");
        assert!(r.body.get("reasoning").is_none());
        // anthropic：budget 按档位，开启时去掉 temperature，max_tokens 抬到 budget 之上
        let mut r = build("anthropic-messages", "https://x", "m", "k", &hist, &defs, 0.7, 0).unwrap();
        assert_eq!(r.body["temperature"], 0.7);
        apply_reasoning(&mut r, "anthropic-messages", "medium");
        assert_eq!(r.body["thinking"]["budget_tokens"], 8192);
        assert!(r.body.get("temperature").is_none(), "Anthropic 开启思考时不能带 temperature");
        assert!(r.body["max_tokens"].as_u64().unwrap() > 8192);
        apply_reasoning(&mut r, "anthropic-messages", "none");
        assert!(r.body.get("thinking").is_none(), "none = 不开思考");
        strip_reasoning(&mut r, "anthropic-messages");
        assert!(r.body.get("thinking").is_none());
        // google
        let mut r = build("google-generative-ai", "https://x", "m", "k", &hist, &defs, 0.0, 65536).unwrap();
        apply_reasoning(&mut r, "google-generative-ai", "high");
        assert_eq!(r.body["generationConfig"]["thinkingConfig"]["thinkingBudget"], 24576);
        assert_eq!(r.body["generationConfig"]["maxOutputTokens"], 65536, "其它 generationConfig 字段保留");
        strip_reasoning(&mut r, "google-generative-ai");
        assert!(r.body["generationConfig"].get("thinkingConfig").is_none());
        assert_eq!(normalize_effort("关"), "none");
        assert_eq!(normalize_effort("LOW"), "low");
    }

    #[test]
    fn anthropic_shape_merges_tool_results_and_lifts_system() {
        let r = build("anthropic-messages", "https://api.anthropic.com", "claude-sonnet-4-6", "sk-ant", &history(), &tool_defs(), 0.2, 64000).unwrap();
        assert_eq!(r.url, "https://api.anthropic.com/v1/messages");
        assert!(r.headers.iter().any(|(k, v)| k == "x-api-key" && v == "sk-ant"));
        assert!(r.headers.iter().any(|(k, _)| k == "anthropic-version"));
        assert_eq!(r.body["system"], "你是作曲助手");
        assert_eq!(r.body["max_tokens"], 64000, "Anthropic 直接使用模型上限，不再压到 8192");
        let msgs = r.body["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0]["role"], "user");
        assert_eq!(msgs[1]["role"], "assistant");
        assert_eq!(msgs[1]["content"][0]["type"], "tool_use");
        assert_eq!(msgs[1]["content"][0]["input"]["a"], 1);
        assert_eq!(msgs[2]["role"], "user");
        assert_eq!(msgs[2]["content"][0]["type"], "tool_result");
        assert_eq!(msgs[2]["content"][0]["tool_use_id"], "call_1");
        assert_eq!(r.body["tools"][0]["input_schema"]["type"], "object");
    }

    #[test]
    fn anthropic_base_with_v1_and_anthropic_suffix() {
        let a = build("anthropic-messages", "https://api.minimaxi.com/anthropic", "m", "", &[], &[], 0.0, 0).unwrap();
        assert_eq!(a.url, "https://api.minimaxi.com/anthropic/v1/messages");
        let b = build("anthropic-messages", "https://x/v1", "m", "", &[], &[], 0.0, 0).unwrap();
        assert_eq!(b.url, "https://x/v1/messages");
    }

    #[test]
    fn google_shape_uses_function_response_name() {
        let r = build("google-generative-ai", "https://generativelanguage.googleapis.com/v1beta", "gemini-3-pro", "AIza key", &history(), &tool_defs(), 0.0, 0).unwrap();
        assert!(r.url.starts_with("https://generativelanguage.googleapis.com/v1beta/models/gemini-3-pro:generateContent?key="));
        assert!(r.url.contains("AIza%20key"), "key 需要 URL 编码：{}", r.url);
        assert_eq!(r.body["system_instruction"]["parts"][0]["text"], "你是作曲助手");
        let contents = r.body["contents"].as_array().unwrap();
        assert_eq!(contents[0]["role"], "user");
        assert_eq!(contents[1]["role"], "model");
        assert_eq!(contents[1]["parts"][0]["functionCall"]["name"], "music_status");
        assert_eq!(contents[2]["role"], "user");
        assert_eq!(contents[2]["parts"][0]["functionResponse"]["name"], "music_status");
        assert_eq!(r.body["tools"][0]["functionDeclarations"][0]["name"], "music_status");
    }

    #[test]
    fn responses_shape_uses_items() {
        let r = build("openai-responses", "https://api.openai.com/v1", "gpt-6.2-astra", "sk-oai", &history(), &tool_defs(), 0.0, 0).unwrap();
        assert_eq!(r.url, "https://api.openai.com/v1/responses");
        let input = r.body["input"].as_array().unwrap();
        assert_eq!(input[0]["role"], "system");
        assert_eq!(input[2]["type"], "function_call");
        assert_eq!(input[2]["call_id"], "call_1");
        assert_eq!(input[2]["arguments"], "{\"a\":1}");
        assert_eq!(input[3]["type"], "function_call_output");
        assert_eq!(input[3]["output"], "{\"ok\":true}");
        assert_eq!(r.body["tools"][0]["type"], "function");
    }

    #[test]
    fn parses_each_protocol() {
        let o = parse("openai-completions", &json!({"model": "m", "choices": [{"message": {"content": "hi", "tool_calls": [{"id": "c", "function": {"name": "t", "arguments": "{\"x\":2}"}}]}}]})).unwrap();
        assert_eq!(o.text, "hi");
        assert_eq!(o.tool_calls[0].name, "t");
        assert_eq!(o.tool_calls[0].arguments["x"], 2);

        let a = parse("anthropic-messages", &json!({"model": "claude", "content": [{"type": "text", "text": "好"}, {"type": "tool_use", "id": "tu_1", "name": "music_status", "input": {"a": 1}}], "usage": {"input_tokens": 3}})).unwrap();
        assert_eq!(a.text, "好");
        assert_eq!(a.tool_calls[0].id, "tu_1");
        assert_eq!(a.tool_calls[0].arguments["a"], 1);

        let g = parse("google-generative-ai", &json!({"candidates": [{"content": {"parts": [{"text": "嗯"}, {"functionCall": {"name": "music_status", "args": {"k": "v"}}}]}}]})).unwrap();
        assert_eq!(g.text, "嗯");
        assert_eq!(g.tool_calls[0].name, "music_status");
        assert_eq!(g.tool_calls[0].arguments["k"], "v");

        let r = parse("openai-responses", &json!({"model": "gpt", "output": [{"type": "message", "content": [{"type": "output_text", "text": "OK"}]}, {"type": "function_call", "call_id": "call_9", "name": "music_status", "arguments": "{}"}]})).unwrap();
        assert_eq!(r.text, "OK");
        assert_eq!(r.tool_calls[0].id, "call_9");

        assert!(parse("bedrock-converse-stream", &json!({})).is_err());
        assert!(build("bedrock-converse-stream", "https://x", "m", "", &[], &[], 0.0, 0).is_err());
    }
}

//! MCP（Model Context Protocol）stdio 模式：逐行 JSON-RPC 2.0。
//!
//! 实现 `initialize` / `notifications/initialized` / `ping` / `tools/list` / `tools/call`，
//! 协议版本固定 `2024-11-05`。所有工具调用直接在进程内分派，不经 HTTP。

use std::io::{BufRead, Write};
use std::sync::Arc;

use mc_agent::{ToolContext, ToolError};
use serde_json::{json, Value};

const PROTOCOL: &str = "2024-11-05";

/// 阻塞运行直到 stdin 关闭
pub fn run_stdio(ctx: Arc<ToolContext>) {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let _ = writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("解析失败：{e}")}}));
                let _ = out.flush();
                continue;
            }
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("").to_string();
        let is_notification = id.is_none();
        let reply = match method.as_str() {
            "initialize" => json!({"protocolVersion": PROTOCOL, "capabilities": {"tools": {"listChanged": false}}, "serverInfo": {"name": "music-composer-iii", "version": mc_agent::registry::HOST_VERSION}}),
            "notifications/initialized" | "initialized" => {
                if is_notification {
                    continue;
                }
                json!({})
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools": mc_agent::tools::tool_specs().iter().map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.input_schema})).collect::<Vec<_>>()}),
            "tools/call" => {
                let name = msg["params"]["name"].as_str().unwrap_or("").to_string();
                let args = msg["params"]["arguments"].clone();
                match mc_agent::runtime::call_tool(&ctx, &name, if args.is_object() { args } else { json!({}) }) {
                    Ok(v) => json!({"content": [{"type": "text", "text": pretty(&v)}], "isError": false, "structuredContent": v}),
                    Err(e) => json!({"content": [{"type": "text", "text": e.to_string()}], "isError": true}),
                }
            }
            "resources/list" => json!({"resources": []}),
            "prompts/list" => json!({"prompts": []}),
            other => {
                if is_notification {
                    continue;
                }
                let _ = writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("Method not found: {other}")}}));
                let _ = out.flush();
                continue;
            }
        };
        let _ = writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": id, "result": reply}));
        let _ = out.flush();
    }
}

fn pretty(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 60_000 {
        format!("{}…（结果过长，已截断；请用 music_projects / music_agent_jobs 分段读取）", s.chars().take(60_000).collect::<String>())
    } else {
        s
    }
}

/// 供外部适配器复用：进程内调用（返回 JSON-RPC 的 result / error）
#[cfg_attr(not(test), allow(dead_code))]
pub fn call_rpc(ctx: &Arc<ToolContext>, name: &str, args: Value) -> Result<Value, ToolError> {
    mc_agent::runtime::call_tool(ctx, name, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_shape() {
        let dir = std::env::temp_dir().join(format!("mc3-mcp-{}", mc_core::model::new_id()));
        let ctx = ToolContext::new(Arc::new(mc_store::Store::open(&dir).unwrap()), Arc::new(mc_agent::JobRegistry::new()), Arc::new(mc_agent::registry::NoRenderer), Box::new(|| (false, String::new(), String::new())));
        let v = call_rpc(&ctx, "music_status", json!({})).unwrap();
        assert_eq!(v["engine"], "mc3-rust");
        let e = call_rpc(&ctx, "nope", json!({})).unwrap_err();
        assert_eq!(e.code, "UNKNOWN_TOOL");
        assert!(pretty(&json!({"a": 1})) == r#"{"a":1}"#);
        std::fs::remove_dir_all(&dir).ok();
    }
}

//! 大模型目录：与 DSH（DeepSeek Harness）同一份模型清单。
//!
//! * 内置清单 `resources/models/catalog.json` 由 `scripts/build-models.mjs` 从 pi-ai 生成
//!   （40 个 provider / 1500+ 个对话模型，含 baseUrl、接口类型、鉴权环境变量）；
//! * 启动时再从本机 DSH 配置里叠加：`~/.dsh/profiles/*/cordis.patch.yml` 的 `dsh-llm-pi-ai`
//!   段落（自定义 provider、模型清单、baseURL、apiKeyEnv）与默认模型；
//! * API Key 解析顺序：MC3 设置 → 环境变量 → DSH 凭据 `~/.dsh/.credentials.yaml` 的 `refs`。
//!
//! 只有四种接口能直接调用：`openai-completions`、`openai-responses`、`anthropic-messages`、
//! `google-generative-ai`；其余（bedrock / vertex / mistral / codex …）只做展示，选中会明确报错。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 能直接调用的接口类型
pub const SUPPORTED_APIS: [&str; 4] = ["openai-completions", "openai-responses", "anthropic-messages", "google-generative-ai"];

pub fn api_supported(api: &str) -> bool {
    SUPPORTED_APIS.contains(&api)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    /// 上下文窗口（token）
    pub context: u64,
    /// 单次最大输出（token）
    pub max_tokens: u64,
    pub reasoning: bool,
    /// 输入模态（text / image）
    pub input: Vec<String>,
    /// 与 provider 默认接口不同时给出
    pub api: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    /// 默认接口类型
    pub api: String,
    /// 鉴权环境变量名（按顺序尝试）
    pub env: Vec<String>,
    pub models: Vec<ModelInfo>,
    /// 来源：catalog（pi-ai）/ dsh（本机 DSH 配置）
    pub source: String,
}

impl Provider {
    /// 某个模型实际使用的接口
    pub fn api_of(&self, model: &ModelInfo) -> String {
        if model.api.is_empty() {
            self.api.clone()
        } else {
            model.api.clone()
        }
    }

    pub fn model(&self, id: &str) -> Option<&ModelInfo> {
        self.models.iter().find(|m| m.id == id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Catalog {
    pub version: u32,
    pub source: String,
    pub providers: Vec<Provider>,
}

impl Catalog {
    fn from_embedded() -> Catalog {
        let text = include_str!("../../../resources/models/catalog.json");
        let mut c: Catalog = serde_json::from_str(text).unwrap_or_default();
        for p in &mut c.providers {
            p.source = "catalog".into();
        }
        c
    }

    pub fn provider(&self, id: &str) -> Option<&Provider> {
        self.providers.iter().find(|p| p.id == id)
    }

    pub fn model(&self, provider: &str, model: &str) -> Option<(&Provider, &ModelInfo)> {
        let p = self.provider(provider)?;
        let m = p.model(model)?;
        Some((p, m))
    }

    /// 合并 DSH 的 provider 配置（同名覆盖，新名追加），并按来源排序
    fn merged_with(mut self, overlay: Vec<Provider>) -> Catalog {
        for p in overlay {
            match self.providers.iter_mut().find(|q| q.id == p.id) {
                Some(existing) => {
                    if !p.name.is_empty() {
                        existing.name = p.name;
                    }
                    if !p.base_url.is_empty() {
                        existing.base_url = p.base_url;
                    }
                    if !p.api.is_empty() {
                        existing.api = p.api;
                    }
                    if !p.env.is_empty() {
                        existing.env = p.env;
                    }
                    if !p.models.is_empty() {
                        existing.models = p.models;
                    }
                    existing.source = "dsh".into();
                }
                None => self.providers.push(p),
            }
        }
        self.providers.sort_by(|a, b| {
            let rank = |p: &Provider| if p.source == "dsh" { 0 } else { 1 };
            rank(a).cmp(&rank(b)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        self
    }

    /// 本机可用的完整目录（内置 + DSH 叠加），只解析一次
    pub fn installed() -> &'static Catalog {
        static CATALOG: OnceLock<Catalog> = OnceLock::new();
        CATALOG.get_or_init(|| {
            let base = Catalog::from_embedded();
            let overlay = dsh_overlay().providers;
            base.merged_with(overlay)
        })
    }

    /// 给界面用的 JSON：provider 列表 + 是否已具备 Key + 支持与否
    pub fn public_json(keys: &HashMap<String, String>, default_model: Option<(&str, &str)>) -> Value {
        let cat = Catalog::installed();
        let providers: Vec<Value> = cat
            .providers
            .iter()
            .map(|p| {
                let keyed = p.env.iter().any(|e| keys.get(e).map(|v| !v.is_empty()).unwrap_or(false));
                json!({
                    "id": p.id,
                    "name": p.name,
                    "baseUrl": p.base_url,
                    "api": p.api,
                    "env": p.env,
                    "source": p.source,
                    "keyed": keyed,
                    "models": p.models.iter().map(|m| json!({
                        "id": m.id,
                        "name": m.name,
                        "context": m.context,
                        "maxTokens": m.max_tokens,
                        "reasoning": m.reasoning,
                        "input": m.input,
                        "api": p.api_of(m),
                        "supported": api_supported(&p.api_of(m)),
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "default": default_model.map(|(p, m)| json!({"provider": p, "model": m})),
            "supportedApis": SUPPORTED_APIS,
            "providers": providers,
        })
    }
}

// ---------------------------------------------------------------------------
// 极简 YAML（只覆盖 DSH 的 cordis.patch.yml / credentials.yaml 用到的子集）
// ---------------------------------------------------------------------------

pub mod yaml {
    use serde_json::{Map, Value};

    struct Line {
        indent: usize,
        text: String,
    }

    fn strip_comment(s: &str) -> &str {
        let mut in_single = false;
        let mut in_double = false;
        for (i, c) in s.char_indices() {
            match c {
                '\'' if !in_double => in_single = !in_single,
                '"' if !in_single => in_double = !in_double,
                '#' if !in_single && !in_double => {
                    // `#` 前必须是行首或空白，才是注释
                    if i == 0 || s[..i].ends_with(' ') || s[..i].ends_with('\t') {
                        return s[..i].trim_end();
                    }
                }
                _ => {}
            }
        }
        s.trim_end()
    }

    fn scalar(raw: &str) -> Value {
        let s = raw.trim();
        if s.is_empty() {
            return Value::Null;
        }
        let unquoted = if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2) || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2) {
            &s[1..s.len() - 1]
        } else {
            s
        };
        match unquoted {
            "true" | "yes" | "on" => return Value::Bool(true),
            "false" | "no" | "off" => return Value::Bool(false),
            "null" | "~" => return Value::Null,
            _ => {}
        }
        if let Ok(i) = unquoted.parse::<i64>() {
            return Value::Number(i.into());
        }
        if let Ok(f) = unquoted.parse::<f64>() {
            if let Some(n) = serde_json::Number::from_f64(f) {
                return Value::Number(n);
            }
        }
        Value::String(unquoted.to_string())
    }

    /// 解析 YAML 文本；失败时返回 Null（调用方会退回内置清单）
    pub fn parse(text: &str) -> Value {
        let mut lines: Vec<Line> = Vec::new();
        for raw in text.lines() {
            let no_tab = raw.replace('\t', "  ");
            let stripped = strip_comment(&no_tab);
            if stripped.trim().is_empty() {
                continue;
            }
            let indent = stripped.len() - stripped.trim_start().len();
            lines.push(Line { indent, text: stripped.trim_start().to_string() });
        }
        if lines.is_empty() {
            return Value::Null;
        }
        let mut i = 0usize;
        parse_block(&lines, &mut i, lines[0].indent)
    }

    fn parse_block(lines: &[Line], i: &mut usize, indent: usize) -> Value {
        if *i >= lines.len() {
            return Value::Null;
        }
        if lines[*i].text.starts_with("- ") || lines[*i].text == "-" {
            parse_seq(lines, i, indent)
        } else {
            parse_map(lines, i, indent)
        }
    }

    fn parse_seq(lines: &[Line], i: &mut usize, indent: usize) -> Value {
        let mut out = Vec::new();
        while *i < lines.len() && lines[*i].indent == indent && (lines[*i].text.starts_with("- ") || lines[*i].text == "-") {
            let content = lines[*i].text.trim_start_matches('-').trim_start().to_string();
            *i += 1;
            if content.is_empty() {
                if *i < lines.len() && lines[*i].indent > indent {
                    out.push(parse_block(lines, i, lines[*i].indent));
                } else {
                    out.push(Value::Null);
                }
                continue;
            }
            // `- key: value` → 以该键开头的 map，后续同层缩进的行都是它的字段
            if let Some((k, v)) = split_kv(&content) {
                let mut map = Map::new();
                let rest = v.trim();
                if rest.is_empty() {
                    if *i < lines.len() && lines[*i].indent > indent {
                        map.insert(k.to_string(), parse_block(lines, i, lines[*i].indent));
                    } else {
                        map.insert(k.to_string(), Value::Null);
                    }
                } else {
                    map.insert(k.to_string(), scalar(rest));
                }
                // 后续字段（比 "- " 的缩进更深一层）
                while *i < lines.len() && lines[*i].indent > indent && !(lines[*i].indent == indent && lines[*i].text.starts_with("- ")) {
                    let child_indent = lines[*i].indent;
                    if let Some((ck, cv)) = split_kv(&lines[*i].text) {
                        *i += 1;
                        if cv.trim().is_empty() {
                            if *i < lines.len() && lines[*i].indent > child_indent {
                                map.insert(ck.to_string(), parse_block(lines, i, lines[*i].indent));
                            } else {
                                map.insert(ck.to_string(), Value::Null);
                            }
                        } else {
                            map.insert(ck.to_string(), scalar(&cv));
                        }
                    } else {
                        *i += 1;
                    }
                }
                out.push(Value::Object(map));
            } else {
                out.push(scalar(&content));
            }
        }
        Value::Array(out)
    }

    fn parse_map(lines: &[Line], i: &mut usize, indent: usize) -> Value {
        let mut map = Map::new();
        while *i < lines.len() && lines[*i].indent == indent {
            let text = lines[*i].text.clone();
            let Some((k, v)) = split_kv(&text) else {
                *i += 1;
                continue;
            };
            *i += 1;
            let rest = v.trim();
            if rest.is_empty() {
                if *i < lines.len() && (lines[*i].indent > indent || (lines[*i].indent == indent && (lines[*i].text.starts_with("- ") || lines[*i].text == "-"))) {
                    let child_indent = lines[*i].indent;
                    map.insert(k.to_string(), parse_block(lines, i, child_indent));
                } else {
                    map.insert(k.to_string(), Value::Null);
                }
            } else {
                map.insert(k.to_string(), scalar(rest));
            }
        }
        Value::Object(map)
    }

    /// 拆 `key: value`（键不含引号，值可含冒号）
    fn split_kv(text: &str) -> Option<(String, String)> {
        let mut in_single = false;
        let mut in_double = false;
        for (i, c) in text.char_indices() {
            match c {
                '\'' if !in_double => in_single = !in_single,
                '"' if !in_single => in_double = !in_double,
                ':' if !in_single && !in_double => {
                    let key = text[..i].trim();
                    if key.is_empty() || key.contains(' ') && !key.starts_with('"') {
                        // 允许带空格的键（如 `models:` 后面的说明文字），只取第一个像样的键
                    }
                    let value = text[i + 1..].to_string();
                    return Some((key.trim_matches('"').trim_matches('\'').to_string(), value));
                }
                _ => {}
            }
        }
        None
    }
}

/// 首次运行时推荐给 MC3 的模型档案（只挑「已有 Key 且接口可用」的 provider）
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileSeed {
    pub provider: String,
    pub model: String,
    pub name: String,
    pub api: String,
}

/// 生成推荐档案：DSH 默认模型优先，然后是各「已配置 Key」的 provider（每个取第一个可用模型）
pub fn seed_profiles(limit: usize) -> Vec<ProfileSeed> {
    let cat = Catalog::installed();
    let keys = known_keys();
    let dsh = dsh_overlay();
    let mut out: Vec<ProfileSeed> = Vec::new();
    let mut push = |provider: &Provider, model: &ModelInfo| {
        if out.len() >= limit || !api_supported(&provider.api_of(model)) {
            return;
        }
        if out.iter().any(|s| s.provider == provider.id && s.model == model.id) {
            return;
        }
        out.push(ProfileSeed {
            provider: provider.id.clone(),
            model: model.id.clone(),
            name: format!("{} · {}", provider.name, model.name),
            api: provider.api_of(model),
        });
    };
    // 1) DSH 默认模型
    if let Some((dp, dm)) = &dsh.default_model {
        if let Some((p, m)) = cat.model(dp, dm) {
            let keyed = p.env.iter().any(|e| keys.get(e).map(|v| !v.is_empty()).unwrap_or(false)) || p.env.is_empty();
            if keyed {
                push(p, m);
            }
        }
    }
    // 2) DSH 配置里出现过的 provider（用户实际在用）
    let dsh_ids: Vec<&str> = dsh.providers.iter().map(|p| p.id.as_str()).collect();
    for id in dsh_ids {
        if let Some(p) = cat.provider(id) {
            let keyed = p.env.iter().any(|e| keys.get(e).map(|v| !v.is_empty()).unwrap_or(false));
            if !keyed {
                continue;
            }
            if let Some(m) = p.models.iter().find(|m| api_supported(&p.api_of(m))) {
                push(p, m);
            }
        }
    }
    // 3) 其余已有 Key 的 provider
    for p in &cat.providers {
        let keyed = p.env.iter().any(|e| keys.get(e).map(|v| !v.is_empty()).unwrap_or(false));
        if !keyed {
            continue;
        }
        if let Some(m) = p.models.iter().find(|m| api_supported(&p.api_of(m))) {
            push(p, m);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// DSH 导入
// ---------------------------------------------------------------------------

/// DSH 主目录：`DSH_HOME` 优先，否则 `%USERPROFILE%\.dsh`
pub fn dsh_home() -> Option<PathBuf> {
    if let Ok(h) = std::env::var("DSH_HOME") {
        if !h.trim().is_empty() {
            return Some(PathBuf::from(h));
        }
    }
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok()?;
    let p = PathBuf::from(home).join(".dsh");
    p.is_dir().then_some(p)
}

#[derive(Debug, Default)]
pub struct DshInfo {
    pub providers: Vec<Provider>,
    pub default_model: Option<(String, String)>,
    pub profiles: Vec<String>,
}

fn model_from_value(v: &Value) -> Option<ModelInfo> {
    let id = v.get("id")?.as_str()?.to_string();
    let num = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let input = v
        .get("input")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|s| s.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    Some(ModelInfo {
        name: v.get("name").and_then(|x| x.as_str()).unwrap_or(&id).to_string(),
        id,
        context: num("contextWindow"),
        max_tokens: num("maxTokens"),
        reasoning: v.get("reasoning").and_then(|x| x.as_bool()).unwrap_or(false),
        input,
        api: v.get("api").and_then(|x| x.as_str()).unwrap_or("").to_string(),
    })
}

/// 读取本机 DSH 配置里的 provider / 默认模型（headless 先、web 后，后者覆盖）
pub fn dsh_overlay() -> DshInfo {
    let mut info = DshInfo::default();
    let Some(home) = dsh_home() else { return info };
    let profiles_dir = home.join("profiles");
    let Ok(entries) = std::fs::read_dir(&profiles_dir) else { return info };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for dir in dirs {
        let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name == "node_modules" {
            continue;
        }
        let patch = dir.join("cordis.patch.yml");
        let Ok(text) = std::fs::read_to_string(&patch) else { continue };
        let doc = yaml::parse(&text);
        let Some(entries) = doc.as_array() else { continue };
        let mut found = false;
        for entry in entries {
            let plugin = entry.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let config = entry.get("config").cloned().unwrap_or(Value::Null);
            if plugin == "@deepseek-ai/dsh-llm-pi-ai" {
                found = true;
                let Some(providers) = config.get("providers").and_then(|v| v.as_object()) else { continue };
                for (pid, pv) in providers {
                    let mut p = Provider { id: pid.clone(), name: pv.get("displayName").and_then(|v| v.as_str()).unwrap_or(pid).to_string(), source: "dsh".into(), ..Default::default() };
                    p.base_url = pv.get("baseURL").or_else(|| pv.get("baseUrl")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                    p.api = pv.get("api").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    if let Some(env) = pv.get("apiKeyEnv").and_then(|v| v.as_str()) {
                        p.env.push(env.to_string());
                    }
                    if let Some(list) = pv.get("models").and_then(|v| v.as_array()) {
                        p.models = list.iter().filter_map(model_from_value).collect();
                    }
                    info.providers.push(p);
                }
            } else if plugin == "@deepseek-ai/dsh-agent-default-model" {
                if let (Some(p), Some(m)) = (config.get("provider").and_then(|v| v.as_str()), config.get("model").and_then(|v| v.as_str())) {
                    info.default_model = Some((p.to_string(), m.to_string()));
                }
            }
        }
        if found {
            info.profiles.push(name);
        }
    }
    info
}

/// DSH 保存的 API Key（`.credentials.yaml` 的 `refs` 段），键是环境变量名
pub fn dsh_credentials() -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(home) = dsh_home() else { return out };
    let Ok(text) = std::fs::read_to_string(home.join(".credentials.yaml")) else { return out };
    let doc = yaml::parse(&text);
    if let Some(refs) = doc.get("refs").and_then(|v| v.as_object()) {
        for (k, v) in refs {
            if let Some(s) = v.as_str() {
                if !s.is_empty() {
                    out.insert(k.clone(), s.to_string());
                }
            }
        }
    }
    out
}

/// 汇总可用 Key：DSH 凭据 + 环境变量（环境变量优先，便于临时覆盖）
pub fn known_keys() -> HashMap<String, String> {
    let mut keys = dsh_credentials();
    for (k, v) in std::env::vars() {
        if !v.is_empty() && (k.ends_with("_API_KEY") || k.ends_with("_KEY") || k == "GEMINI_API_KEY") {
            keys.insert(k, v);
        }
    }
    keys
}

/// 某个 provider 的 Key：设置里填的优先，其次按 env 顺序找环境变量 / DSH 凭据
pub fn key_for(provider: &Provider, explicit: &str, keys: &HashMap<String, String>) -> String {
    if !explicit.trim().is_empty() {
        return explicit.trim().to_string();
    }
    for env in &provider.env {
        if let Ok(v) = std::env::var(env) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
        if let Some(v) = keys.get(env) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_has_providers_and_models() {
        let c = Catalog::from_embedded();
        assert!(c.providers.len() >= 30, "provider 数量 {}", c.providers.len());
        let total: usize = c.providers.iter().map(|p| p.models.len()).sum();
        assert!(total >= 1000, "模型数量 {total}");
        let deepseek = c.provider("deepseek").expect("deepseek");
        assert!(deepseek.base_url.contains("deepseek.com"));
        assert!(deepseek.models.iter().any(|m| m.id.contains("deepseek")));
    }

    #[test]
    fn yaml_subset_parses_dsh_patch_shape() {
        let text = r#"
# 注释
- id: llm-pi-ai
  name: "@deepseek-ai/dsh-llm-pi-ai"
  config:
    providers:
      ustc:
        displayName: 中科大
        apiKeyEnv: USTC_API_KEY
        api: openai-completions
        baseURL: https://api.llm.ustc.edu.cn/v1
        models:
          - id: qwen3.5
          - id: deepseek-v4-pro
            maxTokens: 8192
      minimax-cn:
        apiKeyEnv: MINIMAX_CN_API_KEY
- id: agent-default-model
  name: "@deepseek-ai/dsh-agent-default-model"
  config:
    provider: ustc
    model: qwen3.5
"#;
        let doc = yaml::parse(text);
        let entries = doc.as_array().expect("array");
        assert_eq!(entries.len(), 2);
        let providers = &entries[0]["config"]["providers"];
        assert_eq!(providers["ustc"]["apiKeyEnv"], "USTC_API_KEY");
        assert_eq!(providers["ustc"]["models"][0]["id"], "qwen3.5");
        assert_eq!(providers["ustc"]["models"][1]["maxTokens"], 8192);
        assert_eq!(&entries[1]["config"]["model"], "qwen3.5");
    }

    #[test]
    fn overlay_merges_into_catalog() {
        let base = Catalog::from_embedded();
        let before = base.provider("minimax-cn").map(|p| p.models.len()).unwrap_or(0);
        let overlay = vec![Provider {
            id: "minimax-cn".into(),
            name: "MiniMax CN".into(),
            api: "anthropic-messages".into(),
            env: vec!["MINIMAX_CN_API_KEY".into()],
            models: vec![ModelInfo { id: "minimax-m2".into(), name: "MiniMax M2".into(), ..Default::default() }],
            source: "dsh".into(),
            ..Default::default()
        }];
        let merged = base.merged_with(overlay);
        let p = merged.provider("minimax-cn").expect("minimax-cn");
        assert_eq!(p.source, "dsh");
        assert_eq!(p.models.len(), 1, "覆盖前 {before}");
        assert_eq!(p.models[0].id, "minimax-m2");
    }

    #[test]
    fn credentials_parse_refs() {
        let doc = yaml::parse("version: 1\nrefs:\n  USTC_API_KEY: sk-test\n  MINIMAX_CN_API_KEY: sk-mm\nrecords:\n  a/b:\n    kind: grant\n");
        assert_eq!(doc["refs"]["USTC_API_KEY"], "sk-test");
        assert_eq!(doc["refs"]["MINIMAX_CN_API_KEY"], "sk-mm");
        assert_eq!(doc["records"]["a/b"]["kind"], "grant");
    }

    #[test]
    fn real_dsh_config_imports() {
        let info = dsh_overlay();
        if info.providers.is_empty() {
            return; // 本机没装 DSH 时跳过
        }
        println!("default = {:?}, profiles = {:?}", info.default_model, info.profiles);
        for p in &info.providers {
            println!("  {} api={} models={} base={}", p.id, p.api, p.models.len(), p.base_url);
        }
        let base = Catalog::from_embedded();
        for p in &info.providers {
            assert!(!p.id.is_empty());
            // DSH 里可以只写 apiKeyEnv，其余字段沿用 pi-ai 内置清单
            assert!(!p.api.is_empty() || !p.models.is_empty() || base.provider(&p.id).is_some(), "{} 既没有 api 也没有模型", p.id);
        }
        let cat = Catalog::installed();
        for p in &info.providers {
            let merged = cat.provider(&p.id).expect("合并后应存在");
            assert_eq!(merged.source, "dsh");
            // web 与 headless 两个 profile 都会给出同名 provider，后者覆盖前者；这里只要求合并非空
            if !p.models.is_empty() {
                assert!(merged.models.len() >= p.models.len().min(1), "{} 模型丢失", p.id);
            }
        }
    }

    #[test]
    fn seeds_prefer_dsh_default_and_keyed_providers() {
        let seeds = seed_profiles(12);
        assert!(!seeds.is_empty(), "至少应有一个推荐档案（本机有 DSH 凭据）");
        assert!(seeds.len() <= 12);
        for s in &seeds {
            assert!(api_supported(&s.api), "{} 的接口 {} 不可用", s.provider, s.api);
            assert!(!s.model.is_empty() && !s.name.is_empty());
        }
        // 不重复
        let mut seen = std::collections::HashSet::new();
        for s in &seeds {
            assert!(seen.insert((s.provider.clone(), s.model.clone())), "重复档案 {}/{}", s.provider, s.model);
        }
    }

    #[test]
    fn api_support_is_explicit() {
        assert!(api_supported("openai-completions"));
        assert!(api_supported("anthropic-messages"));
        assert!(api_supported("google-generative-ai"));
        assert!(api_supported("openai-responses"));
        assert!(!api_supported("bedrock-converse-stream"));
    }
}

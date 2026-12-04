//! Music Composer III 主机入口。
//!
//! ```text
//! music-composer-iii serve   [--port 0] [--library DIR] [--web-root DIR] [--no-browser]
//!                           [--llm-provider P] [--llm-api KIND] [--llm-endpoint URL] [--llm-model M] [--llm-key K]
//! music-composer-iii status  [--library DIR]
//! music-composer-iii mcp     [--library DIR]           # MCP stdio
//! music-composer-iii demo    [--library DIR] [--style pop] [--brief "..."]
//! ```

use crate::http;
use crate::mcp;
use crate::window;

use std::path::PathBuf;
use std::sync::Arc;

use mc_agent::registry::HOST_VERSION;
use mc_agent::{JobRegistry, ToolContext};
use serde_json::json;

struct Args {
    command: String,
    /// None = 未指定（默认 4317）；Some(0) = 随机端口
    port: Option<u16>,
    library: Option<PathBuf>,
    web_root: Option<PathBuf>,
    no_browser: bool,
    llm_provider: Option<String>,
    llm_api: Option<String>,
    llm_endpoint: Option<String>,
    llm_model: Option<String>,
    llm_key: Option<String>,
    style: Option<String>,
    brief: Option<String>,
    json: bool,
    timbres: Option<PathBuf>,
}

fn parse_args(default_command: &str) -> Args {
    let mut a = Args { command: default_command.to_string(), port: None, library: None, web_root: None, no_browser: false, llm_provider: None, llm_api: None, llm_endpoint: None, llm_model: None, llm_key: None, style: None, brief: None, json: false, timbres: None };
    let mut it = std::env::args().skip(1).peekable();
    if let Some(first) = it.peek() {
        if !first.starts_with('-') {
            a.command = it.next().unwrap().to_lowercase();
        }
    }
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--port" | "-p" => a.port = Some(it.next().and_then(|v| v.parse().ok()).unwrap_or(0)),
            "--library" | "--data-directory" | "-d" => a.library = Some(PathBuf::from(it.next().unwrap_or_default())),
            "--web-root" | "-w" => a.web_root = Some(PathBuf::from(it.next().unwrap_or_default())),
            "--no-browser" => a.no_browser = true,
            "--llm-provider" => a.llm_provider = it.next(),
            "--llm-api" => a.llm_api = it.next(),
            "--llm-endpoint" => a.llm_endpoint = it.next(),
            "--llm-model" => a.llm_model = it.next(),
            "--llm-key" | "--llm-api-key" => a.llm_key = it.next(),
            "--timbres" => a.timbres = Some(PathBuf::from(it.next().unwrap_or_default())),
            "--style" => a.style = it.next(),
            "--brief" => a.brief = it.next().map(|s| s.trim_matches('"').to_string()),
            "--json" => a.json = true,
            "--all" => {} // models init --all：导入 DSH 全部模型
            "--help" | "-h" => {
                println!("Music Composer III {HOST_VERSION}\n\n用法：\n  music-composer-iii serve [--port N] [--library DIR] [--web-root DIR] [--no-browser]\n  music-composer-iii status [--library DIR]\n  music-composer-iii mcp   [--library DIR]\n  music-composer-iii demo  [--library DIR] [--style pop] [--brief 文本]\n  music-composer-iii models [--json]            列出模型档案与当前模型\n  music-composer-iii models use <id|provider/model>   切换档案\n  music-composer-iii models init               从本机 DSH 导入推荐档案\n  music-composer-iii models add --llm-provider P --llm-model M [--llm-key K]\n\n环境变量：MC3_PORT、MC3_LIBRARY、MC3_WEB_ROOT、MC3_LLM_ENDPOINT、MC3_LLM_MODEL、MC3_LLM_API_KEY");
                std::process::exit(0);
            }
            // models 的 use / init / add 等是位置参数，不当作未知选项告警
            other if !other.starts_with('-') => {}
            other => eprintln!("忽略未知参数 {other}"),
        }
    }
    if a.port.is_none() {
        // 默认 4317：file:// 打开的界面会探测这个端口；被占用时自动改用随机端口。
        // 显式 --port 0 表示「随便给我一个端口」（测试用）。
        a.port = std::env::var("MC3_PORT").ok().and_then(|v| v.parse().ok()).or(Some(4317));
    }
    if a.library.is_none() {
        a.library = std::env::var("MC3_LIBRARY").ok().map(PathBuf::from);
    }
    if a.web_root.is_none() {
        a.web_root = std::env::var("MC3_WEB_ROOT").ok().map(PathBuf::from);
    }
    a
}

fn library_path(args: &Args) -> PathBuf {
    args.library.clone().unwrap_or_else(mc_store::default_library_dir)
}

fn build_context(args: &Args) -> anyhow_result::Result<Arc<ToolContext>, String> {
    let store = match mc_store::Store::open(library_path(args)) {
        Ok(s) => Arc::new(s),
        Err(mc_store::StoreError::Locked(holder)) => {
            // 只读命令在资料库被占用时仍可给出信息
            if args.command == "status" || args.command == "info" {
                let settings = mc_store::read_settings(&library_path(args));
                println!("{}", serde_json::to_string_pretty(&json!({"locked": true, "holder": holder, "library": library_path(args), "note": "资料库正被另一个主机占用；运行中的主机请访问 http://127.0.0.1:<port>/health", "settings": settings})).unwrap_or_default());
                std::process::exit(0);
            }
            return Err(format!("资料库已被另一个主机占用（{holder}）"));
        }
        Err(e) => return Err(e.to_string()),
    };
    // 命令行传入的大模型配置覆盖资料库设置
    if args.llm_provider.is_some() || args.llm_api.is_some() || args.llm_endpoint.is_some() || args.llm_model.is_some() || args.llm_key.is_some() {
        store
            .update_settings(|s| {
                if let Some(p) = &args.llm_provider {
                    s.llm.provider = p.clone();
                }
                if let Some(api) = &args.llm_api {
                    s.llm.api = api.clone();
                }
                if let Some(e) = &args.llm_endpoint {
                    s.llm.endpoint = e.clone();
                }
                if let Some(m) = &args.llm_model {
                    s.llm.model = m.clone();
                }
                if let Some(k) = &args.llm_key {
                    s.llm.api_key = k.clone();
                }
            })
            .map_err(|e| e.to_string())?;
    }
    let store2 = store.clone();
    let jobs = Arc::new(JobRegistry::new());
    // 音色库：--timbres > MC3_TIMBRES > exe 旁 timbres/ > 仓库 resources/timbres
    let bank = mc_core::timbres::resolve_bank_root(args.timbres.clone())
        .and_then(|root| mc_core::timbres::Bank::shared(&root))
        .map(|b| {
            // 注册为进程级音色库：乐谱校验、格式互转与渲染都据此识别采样音色 ID
            mc_core::timbres::install(b);
            // 用户自行导入的音色放在资料库 timbres/（目录不存在也不报错：导入时再创建）
            if let Err(e) = b.set_user_root(store.root().join("timbres")) {
                eprintln!("用户音色目录不可用（导入音色功能停用）：{e}");
            }
            b
        })
        .map_err(|e| eprintln!("音色库不可用（渲染与音色列表将退回 15 个内置合成音色）：{e}"))
        .ok();
    // 采样器：把音色库接入离线渲染，渲染出来的 WAV 用真实采样
    let renderer: Arc<dyn mc_agent::Renderer> = match bank {
        Some(b) => {
            let sampler: &'static mc_render::sampler::SampleBank = Box::leak(Box::new(mc_render::sampler::SampleBank::new(b)));
            Arc::new(mc_render::WavRenderer::with_bank(sampler))
        }
        None => Arc::new(mc_render::WavRenderer::new()),
    };
    let mut ctx = ToolContext::new(
        store,
        jobs,
        renderer,
        Box::new(move || {
            let s = store2.settings().llm;
            (s.configured(), s.model, s.endpoint)
        }),
    );
    if let Some(b) = bank {
        if let Some(slot) = Arc::get_mut(&mut ctx) {
            slot.timbres = Some(b);
        }
    }
    Ok(ctx)
}

mod anyhow_result {
    pub type Result<T, E> = std::result::Result<T, E>;
}

fn resolve_web_root(args: &Args) -> PathBuf {
    if let Some(w) = &args.web_root {
        return w.clone();
    }
    if let Ok(exe) = std::env::current_exe() {
        let beside = exe.parent().map(|p| p.join("web")).filter(|p| p.join("index.html").exists());
        if let Some(b) = beside {
            return b;
        }
        let beside_root = exe.parent().map(|p| p.to_path_buf()).filter(|p| p.join("index.html").exists());
        if let Some(b) = beside_root {
            return b;
        }
    }
    // 开发环境：workspace 根目录（index.html 与 crates 同级）
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    if dev.join("index.html").exists() {
        return dev.canonicalize().unwrap_or(dev);
    }
    PathBuf::from(".")
}

fn open_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// 运行主机。default_command 为不带参数时的默认子命令：桌面窗口用 pp，命令行用 serve。
pub fn run(default_command: &str) {
    run_with(default_command)
}

fn run_with(default_command: &str) {
    let args = parse_args(default_command);
    let ctx = match build_context(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("启动失败：{e}");
            std::process::exit(1);
        }
    };
    match args.command.as_str() {
        "status" | "info" => {
            let v = mc_agent::runtime::call_tool(&ctx, "music_status", json!({})).unwrap_or_else(|e| json!({"error": e.to_string()}));
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        }
        // 模型档案：列出 / 切换 / 导入 / 新增（都可脚本化，便于给已安装的程序做初始化）
        "models" => {
            let rest: Vec<String> = std::env::args().skip(2).filter(|a| !a.starts_with("--")).collect();
            let sub = rest.first().map(|s| s.as_str()).unwrap_or("list");
            let store = ctx.store.clone();
            if sub == "use" {
                let target = rest.get(1).cloned().unwrap_or_default();
                let (id, from_catalog) = if target.contains('/') && !target.contains("--") {
                    let mut it = target.splitn(2, '/');
                    let (p, m) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_string());
                    (mc_store::profile_id(&p, &m), Some((p, m)))
                } else {
                    (target.clone(), None)
                };
                let mut found = false;
                match store.update_settings(|s| {
                    if let Some(p) = s.llm.profiles.iter().find(|p| p.id == id).cloned() {
                        s.llm.apply_profile(&p);
                        found = true;
                        return;
                    }
                    // 目录里有这个 provider/model 时顺手建档案（`models use provider/model`）
                    if let Some((provider, model)) = &from_catalog {
                        let cat = mc_core::models::Catalog::installed();
                        if let Some((prov, mi)) = cat.model(provider, model) {
                            let profile = mc_store::LlmProfile {
                                id: id.clone(),
                                name: format!("{} · {}", prov.name, mi.name),
                                provider: provider.clone(),
                                api: prov.api_of(mi),
                                endpoint: String::new(),
                                model: model.clone(),
                                api_key: String::new(),
                                reasoning_effort: String::new(),
                            };
                            s.llm.profiles.push(profile.clone());
                            s.llm.apply_profile(&profile);
                            found = true;
                        }
                    }
                }) {
                    Ok(s) => {
                        if !found {
                            eprintln!("没有这个档案或模型：{target}");
                            std::process::exit(1);
                        }
                        let r = mc_agent::llm::LlmConfig { provider: s.llm.provider.clone(), api: s.llm.api.clone(), endpoint: s.llm.endpoint.clone(), model: s.llm.model.clone(), api_key: s.llm.api_key.clone(), ..Default::default() }.resolve();
                        println!("已切换：{} · {}（{}）{}", r.provider, r.model, r.api, if r.key.is_empty() { "  ⚠ 无 Key" } else { "" });
                    }
                    Err(e) => {
                        eprintln!("切换失败：{e}");
                        std::process::exit(1);
                    }
                }
            } else if sub == "init" || sub == "import" {
                // --all：把本机 DSH 配置里所有模型都写进档案（默认只挑每个 provider 一个）
                let all = std::env::args().any(|a| a == "--all");
                let seeds: Vec<mc_core::models::ProfileSeed> = if all {
                    let cat = mc_core::models::Catalog::installed();
                    let dsh = mc_core::models::dsh_overlay();
                    let mut out = Vec::new();
                    let mut seen = std::collections::HashSet::new();
                    for p in &dsh.providers {
                        let Some(prov) = cat.provider(&p.id) else { continue };
                        for m in &prov.models {
                            let api = prov.api_of(m);
                            if !mc_core::models::api_supported(&api) || !seen.insert((prov.id.clone(), m.id.clone())) {
                                continue;
                            }
                            out.push(mc_core::models::ProfileSeed { provider: prov.id.clone(), model: m.id.clone(), name: format!("{} · {}", prov.name, m.name), api });
                        }
                    }
                    out
                } else {
                    mc_core::models::seed_profiles(16)
                };
                let res = store.update_settings(|s| {
                    for seed in &seeds {
                        let id = mc_store::profile_id(&seed.provider, &seed.model);
                        if s.llm.profiles.iter().any(|p| p.id == id) {
                            continue;
                        }
                        s.llm.profiles.push(mc_store::LlmProfile { id, name: seed.name.clone(), provider: seed.provider.clone(), api: seed.api.clone(), endpoint: String::new(), model: seed.model.clone(), api_key: String::new(), reasoning_effort: String::new() });
                    }
                    if !s.llm.configured() {
                        if let Some((p, m)) = mc_core::models::dsh_overlay().default_model {
                            let id = mc_store::profile_id(&p, &m);
                            if let Some(x) = s.llm.profiles.iter().find(|x| x.id == id).cloned() {
                                s.llm.apply_profile(&x);
                            }
                        }
                    }
                });
                match res {
                    Ok(s) => println!("已导入推荐档案：{} 条（当前 {} 条）", seeds.len(), s.llm.profiles.len()),
                    Err(e) => {
                        eprintln!("导入失败：{e}");
                        std::process::exit(1);
                    }
                }
            } else if sub == "add" {
                let provider = args.llm_provider.clone().unwrap_or_default();
                let model = args.llm_model.clone().unwrap_or_default();
                if provider.is_empty() || model.is_empty() {
                    eprintln!("用法：models add --llm-provider <provider> --llm-model <model> [--llm-key K]");
                    std::process::exit(2);
                }
                let id = mc_store::profile_id(&provider, &model);
                let name = mc_core::models::Catalog::installed().provider(&provider).map(|p| format!("{} · {model}", p.name)).unwrap_or_else(|| format!("{provider} · {model}"));
                let res = store.update_settings(|s| {
                    let p = mc_store::LlmProfile { id: id.clone(), name, provider: provider.clone(), api: String::new(), endpoint: String::new(), model: model.clone(), api_key: args.llm_key.clone().unwrap_or_default(), reasoning_effort: String::new() };
                    match s.llm.profiles.iter_mut().find(|x| x.id == id) {
                        Some(x) => *x = p,
                        None => s.llm.profiles.push(p),
                    }
                    if let Some(x) = s.llm.profiles.iter().find(|x| x.id == id).cloned() {
                        s.llm.apply_profile(&x);
                    }
                });
                match res {
                    Ok(_) => println!("已新增并切换：{id}"),
                    Err(e) => {
                        eprintln!("新增失败：{e}");
                        std::process::exit(1);
                    }
                }
            } else {
                let s = store.settings();
                let r = mc_agent::llm::LlmConfig { provider: s.llm.provider.clone(), api: s.llm.api.clone(), endpoint: s.llm.endpoint.clone(), model: s.llm.model.clone(), api_key: s.llm.api_key.clone(), ..Default::default() }.resolve();
                if args.json {
                    let profiles: Vec<serde_json::Value> = s.llm.profiles.iter().map(|p| json!({"id": p.id, "name": p.name, "provider": p.provider, "api": p.api, "model": p.model, "active": p.id == s.llm.active})).collect();
                    println!("{}", serde_json::to_string_pretty(&json!({"active": s.llm.active, "current": {"provider": r.provider, "model": r.model, "api": r.api, "base": r.base, "keySet": !r.key.is_empty()}, "profiles": profiles})).unwrap_or_default());
                } else {
                    println!("当前模型：{} · {}（{}）{}", r.provider, r.model, r.api, if r.key.is_empty() { "  ⚠ 无 Key" } else { "" });
                    println!("档案（{} 条，active = {}）：", s.llm.profiles.len(), if s.llm.active.is_empty() { "无" } else { &s.llm.active });
                    for p in &s.llm.profiles {
                        println!("  {} {}  {}", if p.id == s.llm.active { "●" } else { "○" }, p.id, p.name);
                    }
                }
            }
        }
        "mcp" => {
            mcp::run_stdio(ctx);
        }
        "demo" => {
            let style = args.style.clone().unwrap_or_else(|| "pop".into());
            let brief = args.brief.clone().unwrap_or_else(|| "一首温暖的流行钢琴曲，16小节".into());
            let params = if args.brief.is_some() { json!({"brief": brief, "save": true}) } else { json!({"spec": {"style": style, "bars": 16}, "save": true}) };
            match mc_agent::runtime::call_tool(&ctx, "music_compose", params) {
                Ok(v) if args.json => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
                Ok(v) => {
                    // 人读摘要：不把整份工程打到终端（music_compose 的 tracks 是乐谱 v3，声部清单取自 changes）
                    let rep = &v["report"];
                    let ch = &v["changes"];
                    let tracks: Vec<&serde_json::Value> = ch["add_tracks"].as_array().into_iter().flatten().chain(ch["replace_tracks"].as_array().into_iter().flatten()).collect();
                    let parts: Vec<String> = tracks
                        .iter()
                        .map(|t| {
                            let notes: usize = t["clips"].as_array().map(|cs| cs.iter().map(|c| c["notes"].as_array().map(|n| n.len()).unwrap_or(0)).sum()).unwrap_or(0);
                            format!("{}（{} 音）", t["name"].as_str().unwrap_or(""), notes)
                        })
                        .collect();
                    println!("{}", rep["title"].as_str().unwrap_or("（未命名）"));
                    println!("  风格      {}", rep["style_title"].as_str().unwrap_or(""));
                    println!("  速度 / 调 {} BPM · {}", rep["bpm"].as_f64().unwrap_or(0.0) as i64, rep["key_label"].as_str().unwrap_or(""));
                    println!("  长度      {} 小节 · {:.1} 秒", rep["bars"], rep["seconds"].as_f64().unwrap_or(0.0));
                    println!("  声部      {}", if parts.is_empty() { "—".to_string() } else { parts.join("、") });
                    println!("  和弦      {}", rep["chord_timeline"].as_array().map(|c| c.iter().take(8).map(|x| x.as_str().unwrap_or("")).collect::<Vec<_>>().join(" ")).unwrap_or_default());
                    if let Some(w) = rep["warnings"].as_array().filter(|w| !w.is_empty()) {
                        println!("  提示      {}", w.iter().map(|x| x.as_str().unwrap_or("")).collect::<Vec<_>>().join("；"));
                    }
                    println!("  项目      {}", v["project_id"].as_str().unwrap_or(""));
                    println!("  版本      {}", v["version_id"].as_str().unwrap_or(""));
                    println!("  资料库    {}", ctx.store.root().display());
                    println!("\n完整 JSON 加 --json；界面： music-composer-iii serve → 编曲 Agent 面板。");
                }
                Err(e) => {
                    eprintln!("demo 失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        "serve" | "server" | "web" => serve(args, ctx, false),
        // 双击 / 无参数：打开本机桌面窗口（WebView2），不再是浏览器标签页
        "app" | "gui" | "desktop" | "window" => serve(args, ctx, true),
        other => {
            eprintln!("未知命令 {other}；可用：app（桌面窗口）/ serve / status / mcp / demo");
            std::process::exit(1);
        }
    }
}

/// `serve`：无界面主机（浏览器 / 外部 Agent / 调试）；`app`：本机桌面窗口
fn serve(args: Args, ctx: Arc<ToolContext>, gui: bool) {
    let web_root = resolve_web_root(&args);
    let settings = ctx.store.settings();
    let token = settings.gateway_token.clone();
    let library = ctx.store.root().to_string_lossy().to_string();
    let timbres = ctx.timbres.map(|b| b.root().to_path_buf());
    let state = Arc::new(http::AppState { ctx: ctx.clone(), web_root: web_root.clone(), timbres });
    let app = http::router(state);

    // 先同步绑定，拿到端口后再决定打印与开窗
    let want = args.port.unwrap_or(0);
    let listener = match std::net::TcpListener::bind(("127.0.0.1", want)) {
        Ok(l) => l,
        // 端口被占用（多半是另一个主机在跑）：改用随机端口，界面地址仍会打印
        Err(e) if want != 0 => {
            eprintln!("监听 127.0.0.1:{want} 失败：{e}；改用随机端口");
            std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind random port")
        }
        Err(e) => {
            eprintln!("监听 127.0.0.1:{want} 失败：{e}");
            std::process::exit(1);
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(want);
    listener.set_nonblocking(true).expect("nonblocking listener");
    let url = format!("http://127.0.0.1:{port}/");
    let llm = settings.llm.configured();
    let resolved = mc_agent::llm::LlmConfig { provider: settings.llm.provider.clone(), api: settings.llm.api.clone(), endpoint: settings.llm.endpoint.clone(), model: settings.llm.model.clone(), api_key: settings.llm.api_key.clone(), reasoning_effort: settings.llm.reasoning_effort.clone(), temperature: 0.0, max_steps: 1, timeout_secs: 60, ..Default::default() }.resolve();
    println!("Music Composer III {HOST_VERSION} 已启动");
    println!("  界面      {url}");
    println!("  资料      {library}");
    println!("  静态目录  {}", web_root.display());
    println!("  音色库    {}", ctx.timbres.map(|b| b.root().display().to_string()).unwrap_or_else(|| "未安装（仅内置合成音色）".into()));
    println!(
        "  大模型    {}",
        if llm {
            format!("{} · {}（{}）{}{}", resolved.provider, resolved.model, resolved.api, resolved.base, if resolved.key.is_empty() { "  ⚠ 无 Key" } else { "" })
        } else {
            "未配置（界面「设置」里选 DSH 里的模型即可）".to_string()
        }
    );
    println!("  工具网关  {url}v1/tools   令牌 {token}");
    println!("  MCP       music-composer-iii mcp --library \"{library}\"");
    let _ = ctx.store.log_event("host", &json!({"event": "start", "url": url, "pid": std::process::id(), "gui": gui}));

    let run = move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let listener = match tokio::net::TcpListener::from_std(listener) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("接管监听失败：{e}");
                    return;
                }
            };
            let shutdown = async {
                let _ = tokio::signal::ctrl_c().await;
            };
            if let Err(e) = axum::serve(listener, app).with_graceful_shutdown(shutdown).await {
                eprintln!("服务结束：{e}");
            }
        });
    };

    if gui {
        // 后台跑主机，主线程开 WebView2 窗口；关窗即退出进程
        std::thread::spawn(run);
        if !window::wait_ready(url.clone(), std::time::Duration::from_secs(10)) {
            eprintln!("主机未在 10 秒内就绪，仍尝试打开窗口");
        }
        window::run(url, format!("Music Composer III {HOST_VERSION}"));
    } else {
        if settings.open_browser && !args.no_browser {
            open_browser(&url);
        }
        run();
    }
}

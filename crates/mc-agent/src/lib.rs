//! # mc-agent — Music Composer III 的 Agent 层
//!
//! * [`tools`]：`music_*` 工具契约（名称 / 说明 / JSON Schema / 只读标记）
//! * [`registry`]：工具分派到资料库、作曲引擎、和声、校验、渲染与导出
//! * [`jobs`]：异步任务（Agent、渲染）
//! * [`llm`]：OpenAI 兼容大模型客户端与工具循环路由
//! * [`runtime`]：独立作曲 / 辅助润色 / 指定音轨编辑三种委托模式
//! * [`prompts`] / [`guide`]：常驻提示词、技能与风格指南（编译期嵌入）

pub mod coerce;
pub mod guide;
pub mod jobs;
pub mod harness;
pub mod llm;
pub mod prompts;
pub mod registry;
pub mod runtime;
pub mod tools;

pub use jobs::{Job, JobRegistry, JobStatus};
pub use llm::LlmConfig;
pub use registry::{RenderReport, Renderer, ToolContext, ToolError};
pub use runtime::AgentRequest;

#[cfg(test)]
mod tests {
    use super::*;
    use mc_store::Store;
    use serde_json::{json, Value};
    use std::sync::Arc;

    fn ctx() -> (Arc<ToolContext>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mc3-agent-{}-{}", std::process::id(), mc_core::model::new_id()));
        let store = Arc::new(Store::open(&dir).unwrap());
        let jobs = Arc::new(JobRegistry::new());
        (ToolContext::new(store, jobs, Arc::new(registry::NoRenderer), Box::new(|| (false, String::new(), String::new()))), dir)
    }

    fn call(ctx: &Arc<ToolContext>, name: &str, params: Value) -> Value {
        runtime::call_tool(ctx, name, params).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn wait(ctx: &Arc<ToolContext>, id: &str) -> Value {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let j = ctx.jobs.get(id).unwrap();
            if j.status().is_terminal() {
                return j.to_json(true);
            }
            assert!(std::time::Instant::now() < deadline, "job timeout");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn read_only_tools() {
        let (ctx, dir) = ctx();
        let st = call(&ctx, "music_status", json!({}));
        assert_eq!(st["engine"], "mc3-rust");
        assert_eq!(st["llm"]["configured"], false);
        assert!(st["tools"].as_array().unwrap().len() >= 18);
        let tb = call(&ctx, "music_timbres", json!({"limit": 50}));
        assert_eq!(tb["total"], 15);
        assert_eq!(tb["items"].as_array().unwrap().len(), 15);
        assert_eq!(call(&ctx, "music_timbres", json!({"is_drum": true}))["total"], 2);
        assert_eq!(call(&ctx, "music_timbres", json!({"query": "钢琴"}))["total"], 2);
        let sch = call(&ctx, "music_score_schema", json!({}));
        assert_eq!(sch["limits"]["max_polyphony"], 128);
        assert_eq!(sch["preferences_schema"]["genre"].as_array().unwrap().len(), 11);
        let g = call(&ctx, "music_guide", json!({"brief": "爵士"}));
        assert_eq!(g["genre"], "jazz");
        let bad = runtime::call_tool(&ctx, "music_validate_score", json!({"score": {"schema_version": 3, "duration": 4, "tracks": [{"id": "t", "is_drum": false, "events": [{"id": "e", "start": 0, "duration": 1, "pitch": 200}]}]}})).unwrap_err();
        assert_eq!(bad.code, "VALIDATION_FAILED");
        assert!(runtime::call_tool(&ctx, "music_shell", json!({})).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn project_lifecycle_and_versions() {
        let (ctx, dir) = ctx();
        let mut demo = mc_compose::compose(&mc_compose::ComposeSpec { style: "pop".into(), bars: Some(8), layers: Some(vec!["melody".into()]), ..Default::default() }).unwrap().0;
        demo.name = "测试".into();
        let score = mc_core::convert::project_to_score(&demo);
        let created = call(&ctx, "music_create_project", json!({"title": "测试", "score": score}));
        let pid = created["project_id"].as_str().unwrap().to_string();
        let v1 = created["version_id"].as_str().unwrap().to_string();
        let proj = call(&ctx, "music_projects", json!({"project_id": pid}));
        assert_eq!(proj["current_version_id"], v1);
        assert_eq!(proj["tracks"].as_array().unwrap().len(), 1);
        assert!(proj.get("project_json").is_none());
        // put_track 新增低音轨
        let bass = json!({"id": "bass1", "name": "低音", "instrument_id": "bass", "is_drum": false, "events": [{"id": "b1", "start": 0.0, "duration": 4.0, "pitch": 36.0, "velocity": 0.8}, {"id": "b2", "start": 4.0, "duration": 4.0, "pitch": 43.0, "velocity": 0.8}]});
        let put = call(&ctx, "music_put_track", json!({"project_id": pid, "track": bass, "command_id": "c1"}));
        let v2 = put["version_id"].as_str().unwrap().to_string();
        assert_eq!(put["added"], true);
        assert_eq!(put["tracks"].as_array().unwrap().len(), 2);
        // 幂等
        let again = call(&ctx, "music_put_track", json!({"project_id": pid, "track": bass, "command_id": "c1"}));
        assert_eq!(again["version_id"], v2.as_str());
        // 冲突
        let err = runtime::call_tool(&ctx, "music_put_track", json!({"project_id": pid, "base_version_id": v1, "track": bass, "command_id": "c2"})).unwrap_err();
        assert_eq!(err.code, "VERSION_CONFLICT");
        // 同 ID 替换
        let bass2 = json!({"id": "bass1", "name": "低音 II", "instrument_id": "synthbass", "is_drum": false, "events": [{"id": "b1", "start": 0.0, "duration": 8.0, "pitch": 40.0, "velocity": 0.9}]});
        let rep = call(&ctx, "music_put_track", json!({"project_id": pid, "track": bass2, "command_id": "c3"}));
        assert_eq!(rep["added"], false);
        let list = call(&ctx, "music_projects", json!({}));
        assert_eq!(list["projects"][0]["versions"], 3);
        // 鼓轨校验：缺 drum 字段
        let bad_drum = json!({"id": "d", "instrument_id": "drums", "is_drum": true, "events": [{"id": "d1", "start": 0, "duration": 0.5, "pitch": 36}]});
        let err = runtime::call_tool(&ctx, "music_put_track", json!({"project_id": pid, "track": bad_drum, "command_id": "c4"})).unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");
        // save_score
        let mut score2 = score.clone();
        score2.bpm = 100.0;
        let saved = call(&ctx, "music_save_score", json!({"project_id": pid, "score": score2, "command_id": "c5"}));
        assert_ne!(saved["version_id"], Value::Null);
        let _ = &mut demo;
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn compose_polish_edit_and_harmonize_tools() {
        let (ctx, dir) = ctx();
        let created = call(&ctx, "music_create_project", json!({"title": "空"}));
        let pid = created["project_id"].as_str().unwrap().to_string();
        // compose 预览
        let prev = call(&ctx, "music_compose", json!({"brief": "欢快的流行电子舞曲 128bpm 16小节"}));
        assert!(prev.get("project").is_some());
        assert_eq!(prev["report"]["bpm"], 128.0);
        // compose 保存到项目
        let saved = call(&ctx, "music_compose", json!({"project_id": pid, "save": true, "replace": true, "spec": {"style": "pop", "bars": 16, "layers": ["melody", "bass"]}}));
        let _v = saved["version_id"].as_str().unwrap().to_string();
        assert_eq!(saved["changes"]["remove_track_ids"].as_array().unwrap().len(), 0);
        assert_eq!(saved["changes"]["add_tracks"].as_array().unwrap().len(), 2);
        // polish 预览 + 保存
        let pol = call(&ctx, "music_polish", json!({"project_id": pid, "preset": "fuller"}));
        assert_eq!(pol["changes"]["add_tracks"].as_array().unwrap().len(), 3, "{pol}");
        assert!(pol.get("version_id").is_none());
        let pol = call(&ctx, "music_polish", json!({"project_id": pid, "save": true, "operations": [{"op": "humanize", "amount": 0.3}, {"op": "vary_dynamics"}]}));
        assert!(pol.get("version_id").is_some());
        // 无效操作
        let err = runtime::call_tool(&ctx, "music_polish", json!({"project_id": pid, "operations": [{"op": "nonsense"}]})).unwrap_err();
        assert_eq!(err.code, "POLISH_NOOP");
        // edit_track 本地
        let proj = call(&ctx, "music_projects", json!({"project_id": pid}));
        let melody_id = proj["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "旋律").unwrap()["id"].as_str().unwrap().to_string();
        let ed = call(&ctx, "music_edit_track", json!({"project_id": pid, "track_id": melody_id, "instruction": "换成长笛，升八度", "save": true}));
        assert!(ed["version_id"].is_string());
        assert_eq!(ed["changes"]["replace_tracks"].as_array().unwrap().len(), 1);
        let err = runtime::call_tool(&ctx, "music_edit_track", json!({"project_id": pid, "track_id": melody_id, "instruction": "随便"})).unwrap_err();
        assert_eq!(err.code, "EDIT_FAILED");
        // harmonize 保存：工程原有 5 轨（旋律、低音、鼓、低音、铺底），新增和声 + 低音 = 7
        let before = call(&ctx, "music_projects", json!({"project_id": pid}));
        let h = call(&ctx, "music_harmonize", json!({"project_id": pid, "save": true, "command_id": "h1"}));
        let names: Vec<&str> = h["tracks"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap_or("")).collect();
        assert!(h["version_id"].is_string());
        assert_eq!(h["tracks"].as_array().unwrap().len(), before["tracks"].as_array().unwrap().len() + 2, "{names:?}");
        assert!(names.contains(&"和声（钢琴）") || names.iter().any(|n| n.contains("和声")));
        // agent run（本地）
        let job = call(&ctx, "music_agent_run", json!({"mode": "polish", "project_id": pid, "brief": "温暖一点", "use_llm": false}));
        let j = wait(&ctx, job["job_id"].as_str().unwrap());
        assert_eq!(j["status"], "succeeded", "{j}");
        let result = &j["result"];
        assert!(result["summary"].as_str().unwrap().contains("润色"));
        assert!(result["changes"].is_object());
        assert_eq!(result["llm_used"], false);
        // 接受 / 拒绝
        let jobh = ctx.jobs.get(job["job_id"].as_str().unwrap()).unwrap();
        let acc = runtime::accept(&ctx, &jobh).unwrap();
        assert_eq!(acc["accepted"], true);
        let rej = runtime::reject(&ctx, &jobh).unwrap();
        assert_eq!(rej["current_version_id"], result["base_version_id"].as_str().unwrap());
        let jobs = call(&ctx, "music_agent_jobs", json!({}));
        assert_eq!(jobs["jobs"].as_array().unwrap().len(), 1);
        // export（无渲染）
        let exp = call(&ctx, "music_export", json!({"project_id": pid}));
        assert!(exp["zip_path"].as_str().unwrap().ends_with(".zip"));
        assert!(std::path::Path::new(exp["zip_path"].as_str().unwrap()).exists());
        assert_eq!(exp["members"].as_array().unwrap().len(), 3);
        // render 失败于无渲染器
        let r = call(&ctx, "music_render", json!({"project_id": pid, "request_id": "r1"}));
        let rj = wait(&ctx, r["job_id"].as_str().unwrap());
        assert_eq!(rj["status"], "failed");
        assert!(rj["error"].as_str().unwrap().contains("渲染"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn agent_compose_local_and_bad_mode() {
        let (ctx, dir) = ctx();
        let err = runtime::call_tool(&ctx, "music_agent_run", json!({"mode": "nope"})).unwrap_err();
        assert_eq!(err.code, "INVALID_ARGUMENT");
        let err = runtime::call_tool(&ctx, "music_agent_run", json!({"mode": "edit_track", "brief": "x"})).unwrap_err();
        assert!(err.message.contains("track_ids"));
        let job = call(&ctx, "music_agent_run", json!({"mode": "compose", "brief": "一首安静的民谣吉他纯音乐 16小节", "use_llm": false, "project": {"name": "我的工程", "bpm": 100, "tracks": []}}));
        let j = wait(&ctx, job["job_id"].as_str().unwrap());
        assert_eq!(j["status"], "succeeded", "{j}");
        let r = &j["result"];
        assert!(r["summary"].as_str().unwrap().contains("独立作曲"));
        assert_eq!(r["project_id"].as_str().unwrap().starts_with("p_"), true);
        assert!(r["version_id"].is_string());
        assert!(r["project"]["tracks"].as_array().unwrap().len() >= 3);
        assert!(r["log"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains("编辑器快照")));
        let _ = std::fs::remove_dir_all(dir);
    }
}

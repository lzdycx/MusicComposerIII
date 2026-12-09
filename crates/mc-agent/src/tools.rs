//! `music_*` 工具契约：名称、说明、JSON Schema 与只读标记。
//!
//! 工具规格是 HTTP 网关、MCP 与内置大模型路由共用的唯一来源（与 Ⅱ 相同的原则）。
//! 保留 Ⅱ 的 13 个工具名与语义，新增 Ⅲ 的 music_compose / music_polish / music_edit_track /
//! music_agent_run / music_agent_jobs。

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    pub read_only: bool,
}

use serde::Serialize;

fn s(desc: &str) -> Value {
    json!({"type": "string", "description": desc})
}

fn so(desc: &str) -> Value {
    json!({"type": "string", "description": desc})
}

fn n(desc: &str) -> Value {
    json!({"type": "number", "description": desc})
}

fn b(desc: &str) -> Value {
    json!({"type": "boolean", "description": desc})
}

/// 枚举字符串（用于收窄取值，避免模型乱填）
fn en(desc: &str, values: &[&str]) -> Value {
    json!({"type": "string", "description": desc, "enum": values})
}

fn i(desc: &str) -> Value {
    json!({"type": "integer", "description": desc})
}

fn obj(desc: &str) -> Value {
    json!({"type": "object", "description": desc, "additionalProperties": true})
}

fn arr(desc: &str) -> Value {
    json!({"type": "array", "description": desc, "items": {"type": "object"}})
}

/// 整数对（如小节范围 `[起, 止]`）
fn pair(desc: &str) -> Value {
    json!({"type": "array", "description": desc, "items": {"type": "integer"}, "minItems": 2, "maxItems": 2})
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

const PROJECT_ID: &str = "music_create_project / music_projects 返回的项目 ID";
const BASE_VERSION: &str = "读取的基线版本 ID；省略则用当前版本，冲突时重新读取项目再提交";
const COMMAND_ID: &str = "本次编辑的唯一编号；重发相同编辑必须沿用，内容改变使用新编号";
const JOB_ID: &str = "任务 ID";

fn tool(name: &'static str, description: &'static str, properties: Value, required: &[&str], read_only: bool) -> ToolSpec {
    ToolSpec { name, description, input_schema: schema(properties, required), read_only }
}

/// 全部工具
pub fn tool_specs() -> Vec<ToolSpec> {
    vec![
        tool("music_status", "检查 Music Composer III 主机、真实引擎与独立资料库位置。首次使用先调用。", json!({}), &[], true),
        tool(
            "music_guide",
            "根据创作要求读取风格规则、模块手册、细分风格与示例；不调用任何模型。",
            json!({
                "brief": s("用户原始创作要求"),
                "preferences": obj("可选偏好；genre 仅 auto/edm/hiphop/pop/rock/jazz/orchestral/ambient/folk/latin/game，energy 仅 auto/gentle/balanced/intense，substyle 自由文本"),
            }),
            &[],
            true,
        ),
        tool(
            "music_timbres",
            "查询本机安装的音色库（内置 FluidR3 GM / VSCO 2 CE / VCSL 实录 / 原创 DSP 采样音色，以及用户导入的音色），返回分页列表；音色只能使用返回的 ID。",
            json!({
                "query": s("名称、ID、类别、标签或风格关键词，默认全部"),
                "bank": s("只看某个音色库"),
                "offset": i("分页偏移，默认 0"),
                "limit": i("每页 1..50，默认 20"),
                "is_drum": b("只查询鼓或有音高音色；省略时查询全部"),
            }),
            &[],
            true,
        ),
        tool("music_score_schema", "读取严格 v3 乐谱与音轨 JSON Schema、单位、鼓规则与资源上限。写谱前读取。", json!({}), &[], true),
        tool("music_validate_score", "校验符号乐谱的音符、时序、音色、复音与时长，不渲染；通过不等于听感验收。", json!({"score": obj("v3 JSON 乐谱对象，不是代码或文件路径")}), &["score"], true),
        tool(
            "music_projects",
            "读取独立资料库中的项目。传 project_id 返回当前乐谱与版本；再加 track_id 只返回这一条音轨的乐谱（整谱过大时用它读单轨，改完交给 music_put_track）。长轨（音符多时）只返回开头一段小节：按返回的 next_bars / bars=[起, 止] 分段读取。",
            json!({"project_id": so(PROJECT_ID), "track_id": so("可选：只返回这条音轨的乐谱与摘要"), "bars": pair("可选，配合 track_id：只读这一段小节 [起, 止]（从 1 起，闭区间），如 [17, 32]"), "include_project": b("同时返回编辑器工程 JSON")}),
            &[],
            true,
        ),
        tool(
            "music_create_project",
            "创建新项目与初始不可变版本，保留已有作品；可带完整 v3 乐谱或创建空项目。",
            json!({"title": s("曲名，1..200 字符"), "score": obj("可选 v3 JSON 乐谱；省略使用空白乐谱")}),
            &["title"],
            false,
        ),
        tool(
            "music_save_score",
            "在指定基线之上保存完整 v3 乐谱为新版本；乐谱是数据，不执行任意代码。",
            json!({"project_id": s(PROJECT_ID), "base_version_id": so(BASE_VERSION), "command_id": so(COMMAND_ID), "score": obj("完整 v3 乐谱对象"), "label": so("版本标签，默认“保存乐谱”")}),
            &["project_id", "score"],
            false,
        ),
        tool(
            "music_put_track",
            "逐轨新增或替换声部并保存新版本，保留其他声部；适合分段创作和局部修改。带 bars 时只替换这一段小节里起音的音符，其余小节原样保留（长轨分段改写用这个，每段不超过 32 小节）。",
            json!({"project_id": s(PROJECT_ID), "base_version_id": so(BASE_VERSION), "command_id": so(COMMAND_ID), "track": obj("Track 对象 {id, events:[…]}；同 ID 替换整轨，其他 ID 新增；带 bars 时 events 只需这一段的音符"), "bars": pair("可选：分段替换的小节范围 [起, 止]（从 1 起，闭区间）；events 必须都落在这一段内"), "label": so("版本标签")}),
            &["project_id", "track"],
            false,
        ),
        tool(
            "music_harmonize",
            "给指定旋律轨配置钢琴和弦与低音（Music Composer Ⅱ 和声算法 1.2.0 的 Rust 移植）；预览或保存。",
            json!({
                "project_id": so("与 score 二选一"),
                "score": obj("与 project_id 二选一：v3 乐谱对象"),
                "melody_track_id": s("旋律声部 ID；省略取第一个有音符的有音高声部"),
                "key": s("调性，例如 C major、A minor、D dorian；auto 或省略时估计"),
                "style": s("tonal | modal；省略时 major/minor 为 tonal"),
                "bpm": n("30..240"),
                "beats_per_bar": n("2、3、4 或 6"),
                "harmonic_rhythm": s("bar | half | auto（默认）"),
                "chord_span_bars": n("0.5..4 且为 0.5 的整数倍；与 harmony_anchors 互斥"),
                "harmony_anchors": arr("按起音先后排列的旋律音符 ID（1..1200 个，首个为旋律首音）"),
                "accompaniment_pattern": s("sustain（默认）| pulse"),
                "melody_mode": s("preserve（默认）| upper"),
                "melody_min_pitch": n("upper 模式最低音 48..84，默认 60"),
                "repair_short_high_notes": b("修复 MIDI≥84 的极短高音时值"),
                "instrument_id": s("和声轨音色，默认 piano"),
                "save": b("true 时保存到项目；需要 project_id"),
                "base_version_id": so(BASE_VERSION),
                "command_id": so(COMMAND_ID),
            }),
            &[],
            false,
        ),
        tool(
            "music_compose",
            "本地作曲引擎：按风格调色板（和弦进行、段落结构、编制）+ 和声 + 旋律 + 编曲生成完整作品；可预览或保存为新项目 / 新版本。",
            json!({
                "spec": obj("ComposeSpec：title、style（pop/ballad/rock/metal/jazz/rnb/hiphop/trap/edm/house/dnb/ambient/folk/country/latin/salsa/blues/funk/reggae/orchestral/epic/game/chiptune/classical/lullaby/gufeng/lofi）、substyle、bpm、key(0..11)、scale、time_sig、bars、seconds、structure（intro-A-B-outro）、energy、layers、instruments、seed、swing、drum_pattern、comping、bass_style"),
                "brief": s("自然语言需求；没有 spec 或 spec 缺字段时用关键词解析补充"),
                "replace": b("保存到既有项目时 true=整谱替换（先删后加），false=只新增轨道"),
                "save": b("true 时保存：有 project_id 存为新版本，否则新建项目"),
                "project_id": so(PROJECT_ID),
                "base_version_id": so(BASE_VERSION),
                "command_id": so(COMMAND_ID),
                "seed": i("随机种子，相同种子结果一致"),
            }),
            &[],
            false,
        ),
        tool(
            "music_polish",
            "按操作序列润色既有工程（人性化、量化、连奏、断奏、移调、八度叠加、加厚、配和声、加鼓 / 低音 / 铺底 / 琶音 / 对位 / 和弦、段落动态、延长收束、稀疏化、摇摆、声部平衡、音量 / 声像 / 混响、换乐器、重命名、夹音域、加密、力度、分解 / 合拢、按角色重生成、改写为低音 / 旋律），返回变更集；可限定轨道。",
            json!({
                "project_id": s(PROJECT_ID),
                "base_version_id": so(BASE_VERSION),
                "command_id": so(COMMAND_ID),
                "preset": s("warm | fuller | groove | smooth | cinematic"),
                "operations": arr("操作列表：{op, tracks?, amount?, instrument?, style?, semitones?, bars?, direction?, name?}"),
                "track_ids": arr("整体作用轨道 ID；空 = 全部"),
                "save": b("true 时保存为新版本"),
                "seed": i("随机种子"),
            }),
            &["project_id"],
            false,
        ),
        tool(
            "music_edit_track",
            "只编辑指定音轨：把指令解析为操作序列执行（本地），或 use_llm=true 时由内置大模型改写该轨；其它轨道不变。",
            json!({
                "project_id": s(PROJECT_ID),
                "base_version_id": so(BASE_VERSION),
                "command_id": so(COMMAND_ID),
                "track_id": s("目标音轨 ID"),
                "instruction": s("编辑要求，如“换成长笛，升八度，更轻一点”“鼓点换成 trap”“改写为低音线”"),
                "use_llm": b("true 时交给内置大模型路由；默认本地解析"),
                "save": b("true 时保存为新版本"),
            }),
            &["project_id", "track_id", "instruction"],
            false,
        ),
        tool(
            "music_agent_run",
            "启动内置 Agent（独立作曲 / 辅助润色 / 指定音轨编辑），返回任务 ID；用 music_agent_jobs 查进度与结果。",
            json!({
                "mode": s("compose | polish | edit_track"),
                "brief": s("需求或润色 / 编辑说明"),
                "project_id": so(PROJECT_ID),
                "track_ids": arr("edit_track / polish 的目标音轨 ID"),
                "use_llm": b("false 时只用本地引擎；默认按设置"),
                "options": obj("模式相关：compose→spec 字段；polish→preset/operations；edit_track→instruction"),
                "save": b("结果是否保存为版本，默认 true"),
            }),
            &["mode"],
            false,
        ),
        tool(
            "music_agent_jobs",
            "查询内置 Agent 任务：省略 job_id 列出最近任务；传入则返回进度、结果与可接受 / 拒绝的变更集；再带 action=accept|reject 可直接定稿或丢弃该提案。",
            json!({"job_id": so(JOB_ID), "action": en("accept / reject：接受或拒绝该提案", &["accept", "reject"])}),
            &[],
            false,
        ),
        tool("music_render", "提交现有版本进行离线 WAV 渲染，立即返回排队状态。用 music_job 查结果；不自动播放。", json!({"project_id": s(PROJECT_ID), "version_id": so("要渲染的已保存版本 ID；省略为当前版本"), "request_id": s("渲染请求唯一编号；重复提交沿用以避免重复任务")}), &["project_id", "request_id"], false),
        tool("music_job", "查询真实任务状态、错误和结果。只有 succeeded 才返回文件路径；人工听感独立记录。", json!({"job_id": s(JOB_ID)}), &["job_id"], true),
        tool("music_cancel_job", "请求取消任务；再用 music_job 确认终态。", json!({"job_id": s(JOB_ID)}), &["job_id"], false),
        tool("music_export", "导出项目版本：ZIP 内含 score.json、project.json、变更与报告，可选 WAV。", json!({"project_id": s(PROJECT_ID), "version_id": so("版本 ID；省略为当前版本"), "job_id": so("已成功的渲染任务 ID；省略则不含 WAV")}), &["project_id"], false),
    ]
}

pub fn find_tool(name: &str) -> Option<ToolSpec> {
    tool_specs().into_iter().find(|t| t.name == name)
}

/// OpenAI 风格的工具目录
pub fn openai_tools() -> Vec<Value> {
    tool_specs()
        .iter()
        .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.input_schema}}))
        .collect()
}

pub fn tool_names() -> Vec<&'static str> {
    tool_specs().iter().map(|t| t.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_consistent() {
        let specs = tool_specs();
        assert!(specs.len() >= 18);
        let mut names = std::collections::HashSet::new();
        for t in &specs {
            assert!(names.insert(t.name), "duplicate tool {}", t.name);
            assert_eq!(t.input_schema["type"], "object");
            assert!(t.input_schema.get("properties").is_some());
            if let Some(req) = t.input_schema["required"].as_array() {
                for r in req {
                    assert!(t.input_schema["properties"].get(r.as_str().unwrap()).is_some(), "{} required {} missing", t.name, r);
                }
            }
        }
        // Ⅱ 的 13 个工具名全部保留
        for legacy in ["music_status", "music_guide", "music_timbres", "music_score_schema", "music_validate_score", "music_projects", "music_create_project", "music_save_score", "music_put_track", "music_render", "music_job", "music_cancel_job", "music_export"] {
            assert!(find_tool(legacy).is_some(), "{legacy}");
        }
        assert!(find_tool("music_compose").is_some() && find_tool("music_polish").is_some() && find_tool("music_edit_track").is_some());
        assert!(find_tool("music_agent_run").is_some() && find_tool("music_agent_jobs").is_some());
        assert!(find_tool("nope").is_none());
        assert_eq!(openai_tools().len(), specs.len());
        assert_eq!(tool_names().len(), specs.len());
    }
}

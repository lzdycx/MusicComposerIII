// Music Composer III · DeepSeek Harness 插件（Cordis bundle）
//
// 结构与 Music Composer Ⅱ 插件一致：常驻提示词（prompts/core.md）+ 按需技能（music-composer）
// + 一组 music_* 工具。区别在于执行路径：Ⅱ 通过 stdio 桥驱动冻结的 Python 主机，
// Ⅲ 直接调用本机 Rust 主机的回环 HTTP 网关（带 Bearer 令牌），主机自己完成作曲、润色、
// 指定音轨编辑、和声、渲染与导出，并可选择把请求交给内置大模型路由。

import z from "@deepseek-ai/schemastery";
import { defineTool } from "@deepseek-ai/dsh-tools";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { HostClient, resolveToken } from "./bridge-client.mjs";

export const name = "music-composer-iii";
export const inject = ["tools", "systemPrompt"];
export const Config = z.object({
  hostUrl: z.string().default("http://127.0.0.1:4317").description("本机 Rust 主机地址（music-composer-iii.exe serve 打印的界面地址）"),
  token: z.string().description("工具网关令牌；省略时读环境变量 MC3_GATEWAY_TOKEN 或资料库 settings.json"),
  library: z.string().description("资料库目录；省略时读环境变量 MC3_LIBRARY 或 %APPDATA%\\music-composer-iii\\library"),
  timeout: z.number().default(120_000).description("单次工具调用超时（毫秒）"),
  subagent: z.union(["normal", "subagent"]).default("normal").description("subagent=注入分层协作协议提示词").volatile(),
});

const text = (description, required = true) => ({ type: "string", description, ...(required ? { required: true } : {}) });
const json = (description, required = true) => ({ type: "json", description, ...(required ? { required: true } : {}) });
const integer = (description) => ({ type: "integer", description });
const number = (description) => ({ type: "number", description });
const bool = (description) => ({ type: "boolean", description });
const array = (description) => ({ type: "array", items: { type: "object" }, description });
const obj = (description, required = false) => ({ type: "json", description, ...(required ? { required: true } : {}) });

const projectId = text("music_create_project / music_projects 返回的项目 ID");
const baseVersion = text("读取的基线版本 ID；省略则用当前版本，冲突时重新读取项目再提交");
const commandId = text("本次编辑的唯一编号；重发相同编辑必须沿用，内容改变使用新编号");
const jobId = text("任务 ID");

/** 与 Rust 侧 mc-agent/src/tools.rs 一致的工具规格（执行全部转发给主机） */
export const TOOL_SPECS = [
  ["music_status", "检查 Music Composer III 主机、真实引擎与独立资料库位置。首次使用先调用。", {}],
  [
    "music_guide",
    "根据创作要求读取风格规则、模块手册、细分风格与示例，以及作曲引擎的风格档案 / 鼓模板 / 织体 / 润色操作清单；不调用任何模型。",
    { brief: text("用户原始创作要求", false), preferences: obj("可选偏好；genre 仅 auto/edm/hiphop/pop/rock/jazz/orchestral/ambient/folk/latin/game，energy 仅 auto/gentle/balanced/intense") },
  ],
  [
    "music_timbres",
    "查询本机安装的音色库（内置 FluidR3 GM / VSCO 2 CE / VCSL 实录 / 原创 DSP 采样音色，以及用户导入的音色），返回分页列表；音色只能使用返回的 ID。",
    { query: text("名称、ID、类别、标签或风格关键词，默认全部", false), bank: text("只看某个音色库", false), offset: integer("分页偏移，默认 0"), limit: integer("每页 1..50，默认 20"), is_drum: bool("只查询鼓或有音高音色；省略时查询全部") },
  ],
  ["music_score_schema", "读取严格 v3 乐谱与音轨 JSON Schema、单位、鼓规则与资源上限。写谱前读取。", {}],
  ["music_validate_score", "校验符号乐谱的音符、时序、音色、复音与时长，不渲染；通过不等于听感验收。", { score: json("v3 JSON 乐谱对象，不是代码或文件路径") }],
  ["music_projects", "读取独立资料库中的项目；传 project_id 返回含完整当前乐谱与版本的项目。", { project_id: text(projectId, false), track_id: text("可选：只返回这条音轨的乐谱与摘要（工程过大时用它读单轨）", false), include_project: bool("同时返回编辑器工程 JSON") }],
  ["music_create_project", "创建新项目与初始不可变版本，保留已有作品；可带完整 v3 乐谱或创建空项目。", { title: text("曲名，1..200 字符"), score: json("可选 v3 JSON 乐谱；省略使用空白乐谱", false) }],
  [
    "music_save_score",
    "在指定基线之上保存完整 v3 乐谱为新版本；乐谱是数据，不执行任意代码。",
    { project_id: text(projectId), base_version_id: text(baseVersion, false), command_id: text(commandId, false), score: json("完整 v3 乐谱对象"), label: text("版本标签", false) },
  ],
  [
    "music_put_track",
    "逐轨新增或替换声部并保存新版本，保留其他声部；适合分段创作和局部修改。",
    { project_id: text(projectId), base_version_id: text(baseVersion, false), command_id: text(commandId, false), track: json("完整 Track 对象；同 ID 替换整轨，其他 ID 新增"), label: text("版本标签", false) },
  ],
  [
    "music_harmonize",
    "给指定旋律轨配置钢琴和弦与低音（Music Composer Ⅱ 和声算法 1.2.0 的 Rust 移植）；预览或保存。",
    {
      project_id: text("与 score 二选一", false), score: json("与 project_id 二选一：v3 乐谱对象", false),
      melody_track_id: text("旋律声部 ID；省略取第一个有音符的有音高声部", false), key: text("调性，例如 C major、A minor、D dorian；省略时估计", false),
      style: text("tonal | modal", false), bpm: number("30..240"), beats_per_bar: number("2、3、4 或 6"),
      harmonic_rhythm: text("bar | half | auto（默认）", false), chord_span_bars: number("0.5..4 且为 0.5 的整数倍；与 harmony_anchors 互斥"),
      harmony_anchors: array("按起音先后排列的旋律音符 ID（1..1200 个，首个为旋律首音）"),
      accompaniment_pattern: text("sustain（默认）| pulse", false), melody_mode: text("preserve（默认）| upper", false),
      melody_min_pitch: number("upper 模式最低音 48..84，默认 60"), repair_short_high_notes: bool("修复 MIDI≥84 的极短高音时值"),
      instrument_id: text("和声轨音色，默认 piano", false), save: bool("true 时保存到项目；需要 project_id"),
      base_version_id: text(baseVersion, false), command_id: text(commandId, false),
    },
  ],
  [
    "music_compose",
    "本地作曲引擎：按风格调色板（和弦进行、段落结构、编制）+ 和声 + 旋律 + 编曲生成完整作品；可预览或保存为新项目 / 新版本。",
    {
      spec: obj("ComposeSpec：title、style（pop/ballad/rock/metal/jazz/rnb/hiphop/trap/edm/house/dnb/ambient/folk/country/latin/salsa/blues/funk/reggae/orchestral/epic/game/chiptune/classical/lullaby/gufeng/lofi）、substyle、bpm、key(0..11)、scale、time_sig、bars、seconds、structure（intro-A-B-outro）、energy、layers、add_layers、instruments、seed、swing、drum_pattern、comping、bass_style"),
      brief: text("自然语言需求；没有 spec 或 spec 缺字段时用关键词解析补充", false),
      replace: bool("保存到既有项目时 true=整谱替换（先删后加），false=只新增轨道"), save: bool("true 时保存：有 project_id 存为新版本，否则新建项目"),
      project_id: text(projectId, false), base_version_id: text(baseVersion, false), command_id: text(commandId, false), seed: integer("随机种子"),
    },
  ],
  [
    "music_polish",
    "按操作序列润色既有工程（人性化、量化、连奏、断奏、移调、八度叠加、加厚、配和声、加鼓 / 低音 / 铺底 / 琶音 / 对位 / 和弦、段落动态、延长收束、稀疏化、摇摆、声部平衡、音量 / 声像 / 混响、换乐器、重命名、夹音域、加密、力度、分解 / 合拢、按角色重生成、改写为低音 / 旋律），返回变更集；可限定轨道。",
    {
      project_id: text(projectId), base_version_id: text(baseVersion, false), command_id: text(commandId, false),
      preset: text("warm | fuller | groove | smooth | cinematic", false), operations: array("操作列表：{op, tracks?, amount?, instrument?, style?, semitones?, bars?, direction?, name?}"),
      track_ids: array("整体作用轨道 ID；空 = 全部"), save: bool("true 时保存为新版本"), seed: integer("随机种子"),
    },
  ],
  [
    "music_edit_track",
    "只编辑指定音轨：把指令解析为操作序列执行（本地），或 use_llm=true 时由内置大模型改写该轨；其它轨道不变。",
    {
      project_id: text(projectId), base_version_id: text(baseVersion, false), command_id: text(commandId, false),
      track_id: text("目标音轨 ID"), instruction: text("编辑要求，如“换成长笛，升八度，更轻一点”“鼓点换成 trap”“改写为低音线”"),
      use_llm: bool("true 时交给内置大模型路由；默认本地解析"), save: bool("true 时保存为新版本"),
    },
  ],
  [
    "music_agent_run",
    "启动内置 Agent（独立作曲 / 辅助润色 / 指定音轨编辑），返回任务 ID；用 music_agent_jobs 查进度与结果。",
    {
      mode: text("compose | polish | edit_track"), brief: text("需求或润色 / 编辑说明", false), project_id: text(projectId, false),
      track_ids: array("edit_track / polish 的目标音轨 ID"), use_llm: bool("false 时只用本地引擎；默认按设置"),
      options: obj("模式相关：compose→spec 字段；polish→preset/operations；edit_track→instruction"), save: bool("结果是否保存为版本，默认 true"),
    },
  ],
  ["music_agent_jobs", "查询内置 Agent 任务：省略 job_id 列出最近任务；传入则返回进度、结果与变更集；再带 action=accept|reject 可直接定稿或丢弃该提案。", { job_id: text(jobId, false), action: { type: "string", enum: ["accept", "reject"], description: "接受或拒绝该提案" } }],
  [
    "music_render",
    "提交现有版本进行离线 WAV 渲染，立即返回排队状态。用 music_job 查结果；不自动播放。",
    { project_id: text(projectId), version_id: text("要渲染的已保存版本 ID；省略为当前版本", false), request_id: text("渲染请求唯一编号；重复提交沿用以避免重复任务") },
  ],
  ["music_job", "查询真实任务状态、错误和结果。只有 succeeded 才返回文件路径；人工听感独立记录。", { job_id: text(jobId) }],
  ["music_cancel_job", "请求取消任务；再用 music_job 确认终态。", { job_id: text(jobId) }],
  [
    "music_export",
    "导出项目版本：ZIP 内含 score.json、project.json、变更与报告，可选 WAV。",
    { project_id: text(projectId), version_id: text("版本 ID；省略为当前版本", false), job_id: text("已成功的渲染任务 ID；省略则不含 WAV", false) },
  ],
];

export const READ_ONLY_TOOLS = new Set(["music_status", "music_guide", "music_timbres", "music_score_schema", "music_validate_score", "music_projects", "music_job"]);

function splitSkillDocument(source) {
  const match = /^---\r?\n([\s\S]*?)\r?\n---\r?\n?/.exec(source);
  if (!match) return { meta: {}, body: source };
  const meta = {};
  for (const line of match[1].split(/\r?\n/)) {
    const at = line.indexOf(":");
    if (at > 0) meta[line.slice(0, at).trim()] = line.slice(at + 1).trim();
  }
  return { meta, body: source.slice(match[0].length) };
}

function registerTool(tools, [toolName, description, parameters], run) {
  const jsonKeys = Object.entries(parameters)
    .filter(([, p]) => p && p.type === "json")
    .map(([key]) => key);
  tools.register(
    defineTool({
      name: toolName,
      description,
      parameters,
      output: {
        schema: { type: "json" },
        render: (_args, value) => [{ type: "text", text: JSON.stringify(value) }],
      },
      execute: (args, exec) => {
        // GUI 路径会把 json 型参数传成字符串；主机要求真实对象
        let forward = args;
        if (args && typeof args === "object" && jsonKeys.length) {
          let changed = false;
          const next = { ...args };
          for (const key of jsonKeys) {
            if (typeof next[key] === "string") {
              try {
                next[key] = JSON.parse(next[key]);
                changed = true;
              } catch {}
            }
          }
          if (changed) forward = next;
        }
        return run(toolName, forward || {}, exec);
      },
    }),
  );
}

export function apply(ctx, config) {
  const env = process.env;
  const client = new HostClient({
    hostUrl: config.hostUrl || env.MC3_HOST,
    token: resolveToken(config.token, env),
    timeout: config.timeout,
  });
  ctx.effect(() => () => {});
  const subagent = config.subagent?.get ? config.subagent.get() === "subagent" : config.subagent === "subagent";
  // 提示词与技能直接取仓库里的 prompts/ 与 skills/（插件随仓库一起安装）
  const repoRoot = new URL("../../", import.meta.url);
  const core = readFileSync(new URL("prompts/core.md", repoRoot), "utf8");
  const protocol = subagent ? readFileSync(new URL("prompts/subagent.md", repoRoot), "utf8") : "";
  const skillRoot = new URL("skills/music-composer/", repoRoot);
  const referenceDirectory = fileURLToPath(skillRoot);
  const guide = readFileSync(new URL("SKILL.md", skillRoot), "utf8");
  const skills = ctx.get?.("skills");
  const prompt = skills === undefined ? `${core.trimEnd()}\n\n参考文档目录：${referenceDirectory}（score-format.md、harmony.md、composition.md、recovery.md、delivery.md，按需读取）。\n` : core;
  ctx.systemPrompt.section({
    name: "music-composer-iii",
    order: 2700,
    text: subagent ? `${prompt.trimEnd()}\n\n${protocol.trimEnd()}\n` : prompt,
    interpolate: false,
  });
  if (skills !== undefined) {
    const { meta, body } = splitSkillDocument(guide);
    ctx.effect(() =>
      skills.register({
        name: meta.name || "music-composer",
        description: meta.description || "使用 Music Composer III 的受控乐谱、内置音色与本地作曲引擎创作、编辑、润色音乐并交付 WAV。",
        content: subagent ? `${body.trimEnd()}\n\n${protocol.trimEnd()}\n` : body,
        source: "bundled",
        resourceBase: { kind: "directory", path: referenceDirectory },
      }),
    );
  }
  for (const spec of TOOL_SPECS) {
    registerTool(ctx.tools, spec, async (toolName, args, exec) => {
      try {
        return await client.call(toolName, args, exec?.signal);
      } catch (error) {
        if (error?.code === "ECONNREFUSED" || /fetch failed/i.test(error?.message || "")) {
          const e = new Error("无法连接 Music Composer III 主机：请先运行 music-composer-iii.exe serve（默认 http://127.0.0.1:4317）");
          e.code = "HOST_UNREACHABLE";
          throw e;
        }
        throw error;
      }
    });
  }
  ctx.logger?.info?.(`music-composer-iii 已连接 ${client.host}（${TOOL_SPECS.length} 个工具）`);
}

/** 供测试 / 适配器复用 */
export { HostClient };

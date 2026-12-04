# Music Composer Ⅱ 插件技术规格说明书（Rust 重实现蓝图）

> 本文档是对既有 DeepSeek Harness（DSH）插件 `dsh-music-composer-ii` 及其 WorkBuddy MCP 包装层的逐文件逆向规格。所有工具名、参数名、枚举值、默认值、数值阈值、错误文本均**逐字**取自源码；凡源码中没有的东西（例如主机内部实现、完整的 v3 JSON Schema 实体）均明确标注为“主机侧契约”而不臆造。
>
> 分析日期：2026-11-29

---

## 0. 文档信息与总览

### 0.1 分析对象与文件清单

**插件主体目录**：`C:\Users\<user>\.workbuddy\mcp-servers\music-composer-ii\vendor\music-composer-ii\`

| 文件 | 字节 | 角色 |
| --- | --- | --- |
| `index.mjs` | 15889 | Cordis 插件入口：Config、15 个工具规格、提示词/技能注入、旋律路由、协作工具挂载 |
| `harmony.mjs` | 31520 | 确定性旋律配和声算法（调性估计、候选生成、Viterbi、voicing、钢琴织体） |
| `harmony-rhythm.mjs` | 3668 | 节奏调度：锚点窗口、等周期起音网格、伴奏触发点 |
| `harmonize-tool.mjs` | 1878 | `music_harmonize` 工具编排（预览/校验/保存） |
| `guide-tool.mjs` | 1121 | `music_guide` 的示例过滤适配层 |
| `melody-draft.mjs` | 13110 | 旋律草稿模型、和弦白名单、校验、临时文件存储、HTTP 路由处理 |
| `melody-timing.mjs` | 2056 | 极短高音时值修复（MIDI ≥ 84） |
| `collaboration.mjs` | 18372 | 4 个协作工具 + storageDomain 域定义 + zod 计划校验 + 合并提交 |
| `bridge-client.mjs` | 11402 | 与冻结主机 `music-agent-host.exe` 的 stdio JSON 协议客户端 |
| `client.js` | 69397 | Web 客户端模块（配置页、旋律输入钢琴页、试听），不是算法核心 |
| `package.json` | 1455 | 包元数据、`dsh.bundle.patch`、`dsh.client` |
| `cordis.patch.yml` | 178 | bundle 插入补丁 |
| `locale/en.json` / `locale/zh.json` | 237 / 232 | 插件卡片 i18n（仅 title/description） |
| `prompts/core.md` | 3371 | 常驻系统提示词（普通模式与子模式共用） |
| `prompts/subagent.md` | 825 | 子智能体模式追加协议 |
| `prompts/core.md.bak-20261110-000728` | 2408 | 上一版 core.md 备份（无节奏/和声/留白/旋律输入四段） |
| `skills/music-composer/SKILL.md` | 2858 | 技能正文（含 frontmatter） |
| `skills/music-composer/references/score-format.md` | 3344 | v3 乐谱格式要点 |
| `skills/music-composer/references/harmony.md` | 7234 | 和声预设规则与来源 |
| `skills/music-composer/references/composition.md` | 4934 | 结构与材料方法 |
| `skills/music-composer/references/recovery.md` | 2659 | 故障与恢复 |
| `skills/music-composer/references/delivery.md` | 2381 | 渲染/任务/交付 |
| `skills/music-composer/references/collaboration.md` | 2964 | 子智能体协作协议 |
| `.source.json` | 166 | 同步来源与版本快照 |
| `README.md` | 21087 | 版本变更史（agent.2 → agent.17）与部署说明 |
| `icon.svg` | 418 | 插件图标 |

**MCP 包装层目录**：`C:\Users\<user>\.workbuddy\mcp-servers\music-composer-ii\`

| 文件 | 字节 | 角色 |
| --- | --- | --- |
| `server.mjs` | 13947 | MCP stdio 服务：工具表 → JSON Schema、JSON-RPC 分发、空闲释放 |
| `store.mjs` | 1970 | 协作草稿本地 JSON 表存储（对齐 DSH storageDomain 最小接口） |
| `probe.mjs` | 3217 | 冒烟探针（initialize / tools/list / 可选 tools/call） |
| `sync-from-dsh.mjs` | 10796 | 从 DSH profile 同步插件副本 + 依赖闭包 + 技能镜像 |
| `workbuddy-appendix.md` | 1968 | 追加到技能末尾的 WorkBuddy 运行说明 |
| `package.json` | 334 | `music-composer-ii-mcp@1.1.0`，scripts: sync / probe |

### 0.2 版本矩阵

| 项 | 值 | 来源 |
| --- | --- | --- |
| 插件包名 | `dsh-music-composer-ii` | `package.json` |
| 插件版本 | `0.2.1-agent.17` | `package.json`、`.source.json` |
| 和声算法版本 | `HARMONY_VERSION = "1.2.0"` | `harmony.mjs:8` |
| 主机协议 | `PROTOCOL = "music-composer-dsh/1"` | `bridge-client.mjs:7` |
| MCP 服务名/版本 | `music-composer-ii` / `1.1.0` | `server.mjs:19-20` |
| MCP 协议版本集 | `["2025-06-18", "2025-03-26", "2024-11-05"]` | `server.mjs:21` |
| Node 引擎 | `>=22` | `package.json` |
| dsh 引擎区间 | `>=0.2.1-rc.2 <0.2.2` | `package.json` |
| 运行时依赖 | `zod@4.6.7` | `package.json` |
| peerDeps | `@deepseek-ai/dsh-tools@0.2.1-rc.2`、`@deepseek-ai/schemastery@~3.18.5`（均 optional） | `package.json` |
| 同步时间戳 | `sync-from-dsh.mjs` 写入 ISO 时间；当前快照 `2026-11-12T09:13:22.032Z` | `.source.json` |

### 0.3 模块拓扑

```
DSH Agent
  │  tools.register(defineTool)          ← index.mjs:267-304
  │  systemPrompt.section(order 2700)    ← index.mjs:345-350
  │  skills.register(...)                ← index.mjs:351-366
  ▼
index.mjs ──┬─ music_status / timbres / score_schema / validate / projects /
            │  create_project / save_score / put_track / render / job /
            │  cancel_job / export  ───────────────► BridgeClient.call(method, params)
            ├─ music_harmonize ─► harmonize-tool.mjs ─► harmony.mjs ─► harmony-rhythm.mjs
            │                                        └─► melody-timing.mjs
            ├─ music_guide ─► guide-tool.mjs ─► BridgeClient.call("music_guide")
            ├─ music_melody_input ─► melody-draft.mjs（本地临时文件）
            ├─ /api/music-composer-ii/melody-draft（Connection 认证路由，GET/POST/DELETE）
            └─ [subagent] 4 协作工具 ─► collaboration.mjs + storageDomain
                                              └─► BridgeClient.call("music_save_score")
BridgeClient ── stdio JSON lines ──► release\win-unpacked\resources\host\music-agent-host.exe
                                     (--dsh-stdio --data <dataDirectory>)
```

MCP 模式下 `index.mjs` 不被 `apply()` 执行，只被 `import` 以取用 `TOOL_SPECS`；`BridgeClient`、`runHarmonize`、`runGuide`、`melody-draft`、`collaboration` 被直接复用，协作域改为 `store.mjs`。

### 0.4 术语与约定

- **拍（beat）**：四分音符。`timebase: "musical"` 时 `start`/`duration` 的单位；`absolute` 时为秒。
- **窗口（window）**：一个和声段，字段 `start`/`end`/`key`/`notes[{note,index}]`，可能附 `targetStart`、`anchorNoteId`。
- **起音（onset/attack）**：旋律音真实的 `start`；所有伴奏发声必须锚定到真实起音（`sourceStarts` 映射）。
- **保留 ID**：`mc2_harmony`、`mc2_bass`（和声算法产出的两条钢琴轨）。
- **主机（host）**：冻结的 `music-agent-host.exe`，负责 v3 校验、版本库、DSP 渲染、导出；插件不含其实现。

---

## 1. 工具清单（Tool Inventory）

### 1.1 插件配置 `Config`

`index.mjs:22-35`，Schemastery：

```js
export const Config = z.object({
  workspaceRoot: z.string().required(),
  dataDirectory: z.string(),
  melodyDraftFile: z
    .string()
    .description(
      "旋律输入草稿的临时文件；省略时放在系统临时目录，供 web 与 headless 共用",
    ),
  compositionMode: z
    .union(["normal", "subagent"])
    .default("normal")
    .description("作曲模式：normal=普通模式，subagent=子智能体模式")
    .volatile(),
});
```

| 配置键 | 类型 | 必填 | 默认 | 语义 |
| --- | --- | --- | --- | --- |
| `workspaceRoot` | string | 是 | — | 完整桌面包根目录；用于拼 `release/win-unpacked/resources` |
| `dataDirectory` | string | 否 | `%APPDATA%/music-composer-ii/dsh-library` | 独立资料库；禁止指向桌面 `library` |
| `melodyDraftFile` | string | 否 | `<tmpdir>/dsh-music-composer-ii/melody-draft.json` | 旋律草稿文件 |
| `compositionMode` | `"normal"` \| `"subagent"` | 否 | `"normal"` | `.volatile()`：变更触发 `loader/volatile-update` → `ctx.fiber.restart()` |

插件声明：`export const name = "music-composer-ii"; export const inject = ["tools", "systemPrompt"];`

`cordis.patch.yml` 的默认注入：

```yaml
- insert:
    - id: music-composer-ii
      name: dsh-music-composer-ii
      config:
        workspaceRoot: !!js process.env.MUSIC_COMPOSER_WORKSPACE || 'D:/Music Composer Ⅱ'
```

### 1.2 工具注册的通用形态

`index.mjs:37-54` 定义参数构造器：

```js
const text = (description, required = true) => ({
  type: "string",
  description,
  ...(required ? { required: true } : {}),
});
const json = (description, required = true) => ({
  type: "json",
  description,
  ...(required ? { required: true } : {}),
});
```

复用的参数文案常量：

| 常量 | 值（逐字） |
| --- | --- |
| `projectId` | `music_create_project / music_projects 返回的项目 ID` |
| `baseVersion` | `读取的基线版本 ID；冲突时重新读取项目，保留自己的改动合并后再提交` |
| `commandId` | `本次编辑的唯一编号；重发相同编辑沿用，内容改变使用新编号` |
| `jobId` | `music_render 返回的任务 ID` |

注册函数 `index.mjs:267-304`：

```js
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
        render: (_args, value) => [
          { type: "text", text: JSON.stringify(value) },
        ],
      },
      execute: (args, exec) => {
        // GUI invoke 路径会把 json 型参数原样传成字符串；主机要求真实对象。
        // 不直接改写 args（可能被冻结），改为构造浅拷贝后转发。
        let forward = args;
        if (args && typeof args === "object" && jsonKeys.length) {
          let changed = false;
          const next = { ...args };
          for (const key of jsonKeys) {
            const value = next[key];
            if (typeof value === "string") {
              try {
                next[key] = JSON.parse(value);
                changed = true;
              } catch {}
            }
          }
          if (changed) forward = next;
        }
        return run(toolName, forward, exec);
      },
    }),
  );
}
```

**通用输出形状（15 + 4 个工具全部一致）**：

```json
{
  "output": { "schema": { "type": "json" } },
  "render": [{ "type": "text", "text": "<JSON.stringify(execute 返回值)>" }]
}
```

即：`execute` 的返回值总是被序列化成**单个 text content block**，内容本身是 JSON 文本。

**参数类型词表**：`"string"`、`"integer"`、`"number"`、`"boolean"`、`"json"`。`"json"` 是 DSH 私有类型，MCP 侧必须映射为具体容器（见 §8.4）。

### 1.3 主工具集（15 个）

#### 1.3.1 `music_harmonize`

**描述（逐字）**：
> 可选的基础钢琴伴奏预设：由算法选择调式、和弦、voicing 与两条钢琴轨，返回分段和弦、候选、非和弦音说明与置信度。已有和声方案或需要独立伴奏节奏时直接写谱即可；默认仅预览，可保存为新版本。

**参数（全部可省略，`required` 均未设置）**：

| 参数 | 类型 | 必填 | 默认 | 枚举/范围 | 说明（源码原文） |
| --- | --- | --- | --- | --- | --- |
| `project_id` | string | 否 | — | — | 源项目ID；与 score 二选一 |
| `score` | json | 否 | — | — | 源 v3 乐谱；与 project_id 二选一 |
| `melody_track_id` | string | 否 | 第一条有音符的非鼓轨 | — | 旋律轨ID；默认第一条有音符的非鼓轨 |
| `melody_mode` | string | 否 | `preserve` | `preserve` \| `upper` | preserve 保留旋律轨（默认）；upper 将该轨按近同时起音的最高音缩编为旋律 |
| `repair_short_high_notes` | boolean | 否 | `false` | — | 显式补足>=MIDI84极短高音时值，使其按相邻节奏正常参与和声；保留音高/起音/力度，不超过下一起音；默认false |
| `melody_min_pitch` | integer | 否 | `60` | `48..84` | upper 模式旋律最低MIDI音高48..84，默认60；用于排除独立低音起音 |
| `key` | string | 否 | `auto` | 形如 `Db major`、`A minor`、`D dorian`、`C mixolydian`；支持 lydian/phrygian/locrian | auto（默认）或如 Db major、A minor、D dorian、C mixolydian；也支持 lydian/phrygian/locrian |
| `style` | string | 否 | 按调式（major/minor→`tonal`，其余→`modal`） | `auto` \| `tonal` \| `modal` | 默认按调式选择；tonal 使用功能连接与小调升导音候选，modal 保留自然调式语汇 |
| `bpm` | number | 否 | 源乐谱 `bpm` | `30..240` | 30..240，默认源乐谱速度；absolute 音符原时值保留，仅作和声拍点假设 |
| `beats_per_bar` | number | 否 | `4` | `[2, 3, 4, 6]` | 每小节四分音符拍数，默认4；拍点从0起算 |
| `harmonic_rhythm` | string | 否 | `auto` | `auto` \| `bar` \| `half` | auto 有充分旋律证据时半小节换和弦，否则每小节；bar 每小节；half 半小节 |
| `harmony_anchors` | json | 否 | — | 数组，1..1200 个旋律音符 ID | 可选模型和声计划：按顺序给出旋律音符ID数组，包含首音；按本曲乐句安排任意长短的和声段，不预设循环。与 chord_span_bars 二选一 |
| `chord_span_bars` | number | 否 | `null`（不固定周期） | `0.5..4`，步长 `0.5` | 仅需固定周期时填写0.5..4的小节数、步长0.5；如1.5/2/3。默认不固定周期；与 harmony_anchors 二选一 |
| `accompaniment_pattern` | string | 否 | `sustain` | `sustain` \| `pulse` | 本预设的发声方式：sustain（默认）每个和声段同刻发出和弦与低音；pulse 的重弹同样只落在真实旋律起音。这是预设规则，不是通用编曲限制 |
| `replace_harmony` | boolean | 否 | `false` | — | 明确替换已有 mc2_harmony/mc2_bass 轨时为 true，默认false |
| `save` | boolean | 否 | `false` | — | 默认false仅预览；true 保存项目新版本，需要 project_id、base_version_id、command_id |
| `base_version_id` | string | 否 | — | — | save=true 时必填，必须与当前版本相同 |
| `command_id` | string | 否 | — | — | save=true 时必填的唯一编辑ID；相同重发沿用 |

**派生 JSON Schema**：

```json
{"type":"object","properties":{"project_id":{"type":"string"},"score":{},"melody_track_id":{"type":"string"},"melody_mode":{"type":"string","enum":["preserve","upper"]},"repair_short_high_notes":{"type":"boolean"},"melody_min_pitch":{"type":"integer"},"key":{"type":"string"},"style":{"type":"string","enum":["auto","tonal","modal"]},"bpm":{"type":"number"},"beats_per_bar":{"type":"number","enum":[2,3,4,6]},"harmonic_rhythm":{"type":"string","enum":["auto","bar","half"]},"harmony_anchors":{},"chord_span_bars":{"type":"number"},"accompaniment_pattern":{"type":"string","enum":["sustain","pulse"]},"replace_harmony":{"type":"boolean"},"save":{"type":"boolean"},"base_version_id":{"type":"string"},"command_id":{"type":"string"}}}
```

**输出形状**（`harmonize-tool.mjs:48-56`，键序即字面量顺序）：

```js
return {
  saved: !!saved,
  project_id: args.project_id ?? null,
  base_version_id: baseline,
  version_id: saved?.id ?? saved?.current_version_id ?? null,
  ...built,             // { score, analysis }
  validation,           // music_validate_score 的原始返回
  listening_status: "not_evaluated",
};
```

`analysis` 的完整字段见 §4.12。

**错误**：见 §1.6.1。

---

#### 1.3.2 `music_status`

**描述**：检查 Music Composer Ⅱ 主机、真实引擎与独立资料库位置。首次接触主机时调用。
**参数**：无（`{}`）。
**JSON Schema**：`{"type":"object","properties":{}}`
**输出**：主机侧契约（引擎、协议、资料库路径），插件原样转发 `client.call("music_status", {})`。

---

#### 1.3.3 `music_melody_input`

**描述（逐字）**：
> 读取用户在插件「旋律输入」页面弹奏并暂存的旋律草稿：MIDI、拍位、时值、BPM、总拍数，以及每个音符或休止符配套的和弦；用于把它编入作品，没有草稿时明确返回空。action=clear 清除暂存草稿。

| 参数 | 类型 | 必填 | 默认 | 枚举 |
| --- | --- | --- | --- | --- |
| `action` | string | 否 | `read` | `read` \| `clear` |

**JSON Schema**：`{"type":"object","properties":{"action":{"type":"string","enum":["read","clear"]}}}`

**输出三种形态**（`index.mjs:307-319`）：

```js
// action === "clear"
{ ok: true, cleared: true }

// 无草稿
{
  saved: false,
  hint: "用户还没有在插件「旋律输入」页面暂存旋律。请让用户打开该页面录入并点击「旋律已完成」，不要替用户编造这段旋律。"
}

// 有草稿
summarizeMelodyDraft(draft)   // 见 §5.8
```

（MCP 包装层的空草稿提示文案不同，见 §8.6。）

---

#### 1.3.4 `music_guide`

**描述**：按需读取本工作区的制作参考：曲风策略、作曲手册、细分风格、来源与音色建议；不调用模型。普通创作可以跳过，需要知识或建议时再用。

| 参数 | 类型 | 必填 | 默认 | 枚举 |
| --- | --- | --- | --- | --- |
| `brief` | string | 否 | — | — |
| `preferences` | json | 否 | — | `genre` ∈ `auto/edm/hiphop/pop/rock/jazz/orchestral/ambient/folk/latin/game`；`energy` ∈ `auto/gentle/balanced/intense` |
| `include_melody_examples` | boolean | 否 | `false` | — |

**JSON Schema**：`{"type":"object","properties":{"brief":{"type":"string"},"preferences":{},"include_melody_examples":{"type":"boolean"}}}`

**输出**：`guide` 原始对象，若 `guide.handbook.examples` 为数组则做过滤后返回：

```js
{
  ...guide,
  handbook: { ...guide.handbook, examples: 去掉 id === "a_major" 后的数组 },
  example_selection: { include_melody_examples, omitted_ids: ["a_major"] }  // 省略时
}
```

`example_selection.omitted_ids` 在 `include_melody_examples=true` 时为空数组。`handbook.sha256` 保持上游资料库哈希，不因过滤而改变（源码注释明确）。

**错误**：`include_melody_examples` 非布尔 → `TypeError("include_melody_examples 必须为布尔值")`。

---

#### 1.3.5 `music_timbres`

**描述**：查询实际安装的音色与授权信息，返回分页目录。采样音色只能使用返回的 instrument_id。

| 参数 | 类型 | 必填 | 默认 | 范围 |
| --- | --- | --- | --- | --- |
| `query` | string | 否 | 全部 | 名称、ID、乐器或风格关键词 |
| `offset` | integer | 否 | `0` | ≥0 |
| `limit` | integer | 否 | `20` | `1..50` |
| `is_drum` | boolean | 否 | 省略=全部 | 只查询鼓或有音高音色 |

**JSON Schema**：`{"type":"object","properties":{"query":{"type":"string"},"offset":{"type":"integer"},"limit":{"type":"integer"},"is_drum":{"type":"boolean"}}}`

**输出**：主机侧分页目录（`music_timbres` 返回），插件原样转发。

---

#### 1.3.6 `music_score_schema`

**描述**：读取严格 v3 乐谱与音轨 JSON Schema、单位、偏好枚举和资源上限。需要时读取；同一会话已确认的格式不必反复读取。
**参数**：无。
**JSON Schema**：`{"type":"object","properties":{}}`
**输出**：主机侧 JSON Schema 文档；`preferences_schema` 由此返回（插件不含其内容）。

---

#### 1.3.7 `music_validate_score`

**描述**：草稿诊断：检查符号乐谱的音符、时序、音色、复音与时长，不渲染。保存与渲染内部已有必要校验；通过不等于听感验收。

| 参数 | 类型 | 必填 |
| --- | --- | --- |
| `score` | json | **是** |

**JSON Schema**：`{"type":"object","properties":{"score":{}},"required":["score"]}`

**输出**：主机侧校验结果。插件仅在 `music_harmonize` 内部消费其 `valid === false` / `ok === false`。

---

#### 1.3.8 `music_projects`

**描述**：读取独立资料库中的项目；传 project_id 返回当前完整乐谱与版本。整谱读取有成本，非必要不反复调用。

| 参数 | 类型 | 必填 |
| --- | --- | --- |
| `project_id` | string | 否 |

**JSON Schema**：`{"type":"object","properties":{"project_id":{"type":"string"}}}`

**被插件消费的字段**（`harmonize-tool.mjs:15-21`、`collaboration.mjs:275-288`）：

```
project.version.score      // 完整 v3 乐谱
project.score              // 兼容回退
project.current_version_id // 当前版本，用于冲突检测与 base_version_id
```

---

#### 1.3.9 `music_create_project`

**描述**：创建新项目与初始不可变版本，保留已有作品；可带完整 v3 乐谱或创建空项目。

| 参数 | 类型 | 必填 | 约束 |
| --- | --- | --- | --- |
| `title` | string | **是** | `1..200` 字符 |
| `score` | json | 否 | 省略用空白乐谱 |

**JSON Schema**：`{"type":"object","properties":{"title":{"type":"string"},"score":{}},"required":["title"]}`

---

#### 1.3.10 `music_save_score`

**描述**：在指定基线之上保存完整 v3 乐谱为新版本，返回新版本与内容摘要；乐谱是数据，不执行任意代码。

| 参数 | 类型 | 必填 |
| --- | --- | --- |
| `project_id` | string | **是** |
| `base_version_id` | string | **是** |
| `command_id` | string | **是** |
| `score` | json | **是** |

**JSON Schema**：`{"type":"object","properties":{"project_id":{"type":"string"},"base_version_id":{"type":"string"},"command_id":{"type":"string"},"score":{}},"required":["project_id","base_version_id","command_id","score"]}`

**被插件消费的返回字段**：`saved.id` 或 `saved.current_version_id`（`harmonize-tool.mjs:52`、`collaboration.mjs` 的 `commitSummary` 只用 `saved.id`）。

---

#### 1.3.11 `music_put_track`

**描述**：保存单个声部并生成新版本：同 ID 整轨替换，未涉及的声部保持不变。适合分段创作与局部修改；改局部音符需提交该轨完整内容。

| 参数 | 类型 | 必填 |
| --- | --- | --- |
| `project_id` | string | **是** |
| `base_version_id` | string | **是** |
| `command_id` | string | **是** |
| `track` | json | **是** |

**JSON Schema**：`{"type":"object","properties":{"project_id":{"type":"string"},"base_version_id":{"type":"string"},"command_id":{"type":"string"},"track":{}},"required":["project_id","base_version_id","command_id","track"]}`

---

#### 1.3.12 `music_render`

**描述**：提交已保存版本进行传统 DSP 离线 MP3 渲染，立即返回真实排队状态。刚保存且未改动的版本可直接渲染；用 music_job 查结果，不自动播放。

| 参数 | 类型 | 必填 | 约束 |
| --- | --- | --- | --- |
| `project_id` | string | **是** | — |
| `version_id` | string | **是** | 已保存版本 ID；无需先单独校验 |
| `request_id` | string | **是** | `1..100` 字符；同版本同请求重发沿用 |

**JSON Schema**：`{"type":"object","properties":{"project_id":{"type":"string"},"version_id":{"type":"string"},"request_id":{"type":"string"}},"required":["project_id","version_id","request_id"]}`

**输出**：任务记录（通常 `status` 为 `queued` 或 `running`），`job_id` 供 `music_job`。

---

#### 1.3.13 `music_job`

**描述**：查询真实任务状态、错误和工程报告。只有 succeeded 才返回经过哈希验证的 MP3 路径；详细分析可展开，试听状态独立记录。

| 参数 | 类型 | 必填 |
| --- | --- | --- |
| `job_id` | string | **是** |

**JSON Schema**：`{"type":"object","properties":{"job_id":{"type":"string"}},"required":["job_id"]}`

**输出字段**（据 `references/delivery.md`）：`status` ∈ `queued/running/succeeded/failed/cancelled/interrupted`；`error`；`result.analysis`；`audio`（仅 succeeded，含 `path`、`sha256`）；`listening` 固定 `{status:"not_evaluated"}`。

---

#### 1.3.14 `music_cancel_job`

**描述**：请求取消渲染任务；再用 music_job 确认终态与临时 WAV 清理。

| 参数 | 类型 | 必填 |
| --- | --- | --- |
| `job_id` | string | **是** |

**JSON Schema**：`{"type":"object","properties":{"job_id":{"type":"string"}},"required":["job_id"]}`

---

#### 1.3.15 `music_export`

**描述**：导出已成功渲染的指定项目/任务，返回核验过的 MP3 和包含乐谱、质量与采样来源的作品 ZIP 路径。

| 参数 | 类型 | 必填 |
| --- | --- | --- |
| `project_id` | string | **是** |
| `job_id` | string | **是** |

**JSON Schema**：`{"type":"object","properties":{"project_id":{"type":"string"},"job_id":{"type":"string"}},"required":["project_id","job_id"]}`

**输出字段**（据 `references/delivery.md`）：`audio{path,sha256}`、`bundle{path,sha256}`（内含乐谱/工程与质量数据/参考谱/采样署名）、`engineering`、`listening`。

---

### 1.4 协作工具集（4 个，仅 `compositionMode=subagent`）

注册位置：`index.mjs:387-395`，在 `ctx.inject(["storageDomain"])` 作用域内注册到 `scoped.tools`。

#### 1.4.1 `music_begin_arrangement`

**描述（逐字）**：
> 冻结一次多轨协作计划并保存不可变 Run，不修改正式乐谱。相同创建者、项目、基线与计划返回同一 run_id；读取分组摘要后用 music_arrangement 读取入口。

| 参数 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `project_id` | string | **是** | 正式项目 ID；新作品先用 music_create_project 创建 |
| `base_version_id` | string | **是** | 当前正式版本 ID；可先读取 music_projects 得到 |
| `plan` | json | **是** | 协作计划：score_header 白名单、sections、shared_material、tracks、groups、preserve |

**JSON Schema**：`{"type":"object","properties":{"project_id":{"type":"string"},"base_version_id":{"type":"string"},"plan":{}},"required":["project_id","base_version_id","plan"]}`

**输出**：

```js
{
  run_id, project_id, base_version_id,
  groups: structuredClone(run.plan.groups),
  read: { tool: "music_arrangement", args: { run_id: run.run_id } }
}
```

#### 1.4.2 `music_arrangement`

**描述（逐字）**：
> 读取协作轮次的有界摘要：默认返回计划共享信息、轨道草稿计数与分页草稿 ID，不返回音符事件；传 draft_id 才返回该条完整 Track，传 group_id 只返回该组。

| 参数 | 类型 | 必填 | 默认 | 约束 |
| --- | --- | --- | --- | --- |
| `run_id` | string | **是** | — | — |
| `group_id` | string | 否 | — | 可选：只读取该分组的轨道与草稿 |
| `track_id` | string | 否 | — | 可选：只读取该计划轨的草稿摘要 |
| `draft_id` | string | 否 | — | 可选：返回该草稿的完整 Track |
| `offset` | integer | 否 | `0` | `z.number().int().min(0)` |
| `limit` | integer | 否 | `20` | `z.number().int().min(1).max(50)` |

**JSON Schema**：`{"type":"object","properties":{"run_id":{"type":"string"},"group_id":{"type":"string"},"track_id":{"type":"string"},"draft_id":{"type":"string"},"offset":{"type":"integer"},"limit":{"type":"integer"}},"required":["run_id"]}`

**输出（两种形态）**：

```js
// draft_id 分支
{ run_id, draft_id, track_id, source_agent_id, track: <完整 Track> }

// 摘要分支
{
  run_id, project_id, base_version_id,
  score_header, sections, shared_material, preserve,
  groups,                       // 可能是过滤后的
  tracks: [{...track, draft_count}],
  draft_ids: [...本页 draft_id],
  drafts: [{draft_id, track_id, source_agent_id, notes}],
  offset, limit, total, omitted: { count: total - page.length }
}
```

#### 1.4.3 `music_stage_track`

**描述（逐字）**：
> 提交一条完整 Track 作为隔离草稿；相同内容重复提交返回同一 draft_id，同一轨的不同内容各自保留。只确认本轮计划轨，不修改正式项目、不展开逐音校验。

| 参数 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `run_id` | string | **是** | 协作轮次 ID |
| `track` | json | **是** | 完整 Track JSON；至少包含 id 与 events 数组 |

**JSON Schema**：`{"type":"object","properties":{"run_id":{"type":"string"},"track":{}},"required":["run_id","track"]}`

**Track 外壳校验**（`trackShellSchema`，`z.looseObject` 允许透传其余 v3 Track 字段）：

```js
z.looseObject({ id: z.string().min(1), events: z.array(z.unknown()) })
```

**输出**：

```js
// 新建
{ run_id, draft_id, track_id, source_agent_id, note_count, created: true }
// 幂等命中
{ run_id, draft_id, track_id, source_agent_id, note_count, created: false }
```

#### 1.4.4 `music_commit_arrangement`

**描述（逐字）**：
> 仅创建者可提交：为每个计划轨各选一条草稿，按冻结基线合并并调用一次 music_save_score。结果未知时用同一 command_id 与选稿恢复原提交，不自动换基线或重试。

| 参数 | 类型 | 必填 | 约束 |
| --- | --- | --- | --- |
| `run_id` | string | **是** | — |
| `draft_ids` | json | **是** | 数组，`1..32` 项；每个计划轨恰好一条 |
| `command_id` | string | **是** | `1..100` 字符 |

**JSON Schema**：`{"type":"object","properties":{"run_id":{"type":"string"},"draft_ids":{},"command_id":{"type":"string"}},"required":["run_id","draft_ids","command_id"]}`

**输出**：

```js
{
  run_id,
  project_id: commit.project_id,
  base_version_id: commit.base_version_id,
  version_id: saved.id,
  draft_ids: [...commit.draft_ids]
}
```

### 1.5 工具 ↔ 执行路径汇总

| 工具 | 执行者 | 需要主机 | 需要文档/算法 |
| --- | --- | --- | --- |
| `music_harmonize` | 插件 `harmonize-tool.mjs` | 是（validate + 可选 save；`project_id` 时读取） | 是（harmony 全套） |
| `music_status` | 主机 | 是 | 否 |
| `music_melody_input` | 插件 `melody-draft.mjs` | 否 | 是（草稿模型） |
| `music_guide` | 插件 `guide-tool.mjs` → 主机 | 是 | 是（示例过滤） |
| `music_timbres` | 主机 | 是 | 否 |
| `music_score_schema` | 主机 | 是 | 否 |
| `music_validate_score` | 主机 | 是 | 否 |
| `music_projects` | 主机 | 是 | 否 |
| `music_create_project` | 主机 | 是 | 否 |
| `music_save_score` | 主机 | 是 | 否 |
| `music_put_track` | 主机 | 是 | 否 |
| `music_render` | 主机 | 是 | 否 |
| `music_job` | 主机 | 是 | 否 |
| `music_cancel_job` | 主机 | 是 | 否 |
| `music_export` | 主机 | 是 | 否 |
| `music_begin_arrangement` | 插件 + storageDomain | 是（读项目） | 否 |
| `music_arrangement` | 插件 + storageDomain | 否 | 否 |
| `music_stage_track` | 插件 + storageDomain | 否 | 否 |
| `music_commit_arrangement` | 插件 + storageDomain | 是（save_score） | 否 |

**统一错误传播**：主机代理类工具（`music_status` … `music_export`）**不定义自己的错误码**，失败只有三种形态：

1. `BridgeClient` 抛出的本地错误（进程/协议/超时/库锁，见 §1.6.4）；
2. 主机响应 `{id, error:{type,message}}` 被包装成 `Error("<type>: <message>")`（§7.4）；
3. `exec.signal` 被取消（`throwIfAborted`），DSH 侧表现为“已取消”而不是业务错误。

`music_harmonize`、`music_guide`、`music_melody_input` 与 4 个协作工具在本地新增的错误见 §1.6.1–§1.6.3。

### 1.6 错误码与错误文本

插件层没有数字错误码：所有失败都是 `throw new Error(...)` / `throw new TypeError(...)`，由 DSH 工具执行器或 MCP 层包装。**唯一的结构化 code** 出现在三处：HTTP 路由的 `error.code`、主机退出诊断的 `error.code = "library_busy"`、主机首帧 `{ready:false, error:{code}}`。

#### 1.6.1 `music_harmonize` / 和声算法

| 触发条件 | 文本（逐字） |
| --- | --- |
| `project_id` 与 `score` 同时给出或同时缺失 | `project_id 与 score 必须二选一` |
| `save=true` 缺三参数 | `保存需要 project_id、base_version_id 与 command_id` |
| 基线不匹配 | `版本冲突：请重新读取项目后提交` |
| 主机校验返回失败 | `和声乐谱未通过 Music Composer II 校验` |
| 源不是 v3 | `需要 v3 乐谱及旋律音轨` |
| 数值越界（`bounded`） | `<label> 必须在 <min>..<max> 范围内`（label 依次为 `bpm/速度`、`每小节拍数`、`和弦周期小节数`、`旋律最低音`） |
| 拍号不在集合 | `每小节拍数支持 2、3、4、6（四分音符拍）` |
| `harmonic_rhythm` 非法 | `和声节奏必须是 bar、half 或 auto` |
| 周期非 0.5 倍数 | `和弦周期必须为0.5小节的整数倍` |
| 伴奏型非法 | `伴奏型必须是 sustain 或 pulse` |
| 锚点与周期同给 | `模型和声锚点计划与固定小节周期必须二选一` |
| 旋律模式非法 | `旋律模式必须是 preserve 或 upper` |
| 时基非法 | `乐谱 timebase 必须是 musical 或 absolute` |
| 旋律轨不存在/空 | `指定旋律轨没有音符` |
| 旋律轨占用保留 ID | `旋律轨不能使用待替换和声的保留ID，请先另存该旋律轨` |
| 非和声轨 > 30 | `新增钢琴和声需要保留两个音轨名额` |
| 音符时间/音高非法 | `旋律音符时间或音高非法` |
| 音符数 > 50000 | `旋律音符超过资源上限` |
| 已有和声轨且未声明替换 | `和声轨已存在；需要明确 replace_harmony=true 才能替换` |
| upper 音区为空 | `指定旋律音区没有音符，请降低 melody_min_pitch` |
| 时长超限 | `乐谱时长超出 600 秒资源上限` |
| 音符越过曲长 | `旋律音符超出乐谱时长` |
| style 非法 | `和声风格必须是 tonal、modal 或 auto` |
| voicing 无解 | `旋律音区过低，无法在其下配置完整钢琴和弦；请选择较高旋律声部` |
| 低音无解 | `低音与旋律音区没有可用间隔` |
| 触发点不在真实起音上 | `伴奏触发必须锚定真实旋律起音` |
| 调性格式错误 | `调性/调式格式示例：Db major、A minor、D dorian、C mixolydian` |
| 锚点数量非法 | `和声计划锚点必须是1..1200个旋律音符ID` |
| 首锚点非首音 | `和声计划必须包含首个旋律起音作为第一个锚点` |
| 锚点重复/乱序/不存在 | `和声计划锚点必须存在、唯一并按真实起音先后排列` |

#### 1.6.2 旋律草稿（`MelodyDraftError`，`name = "MelodyDraftError"`）

| 条件 | 文本 |
| --- | --- |
| `midi` 非 0..127 整数 | `midi 必须是 0..127 的整数` |
| bpm 越界 | `bpm 必须是 30..300 的数字` |
| 拍号非法 | `beatsPerBar 只支持 2、3、4、6` |
| title 非字符串 | `title 必须是字符串` |
| 草稿非对象 | `旋律草稿必须是 JSON 对象` |
| `events` 非数组 | `events 必须是数组` |
| 事件数超限 | `最多 512 个音符或休止符` |
| 事件非对象 | `第 <n> 个事件必须是对象` |
| 时值不在五档 | `第 <n> 个事件的时值只支持 0.25/0.5/1/2/4 拍` |
| midi 非法 | `第 <n> 个事件的 midi 必须是 0..127 的整数` |
| velocity 越界 | `第 <n> 个事件的 velocity 必须在 (0, 1] 内` |
| 总长超限 | `旋律总长不能超过 256 拍` |
| 和弦符号非法 | `和弦符号必须是字符串` / `不支持的和弦：<symbol>` |

#### 1.6.3 协作工具

| 条件 | 文本 |
| --- | --- |
| zod 解析失败 | zod 原始 `ZodError`（含 path 与 message，见 §6.2 的自定义中文消息） |
| run 不存在 | `协作轮次不存在` |
| 基线冲突 | `版本冲突：请重新读取项目后再开始协作` |
| 草稿不存在 | `草稿不存在：<id>` |
| 分组不存在 | `分组不存在：<group_id>` |
| 轨道不在计划 | `轨道不在本轮计划中：<track_id>` |
| 轨道不属于该分组 | `轨道不属于该分组：<track_id>` |
| 非创建者提交 | `只有协作轮次创建者可以提交正式版本` |
| 命令号复用但内容不同 | `相同命令编号不能用于不同提交` |
| 选稿重复 | `选稿重复：每个计划轨只能选择一条草稿` |
| 选稿数量不符 | `选稿必须覆盖每个计划轨且恰好一条` |
| 草稿跨轮次 | `草稿不属于本轮协作` |
| 草稿轨道不在计划 | `草稿轨道不在本轮计划中：<track_id>` |
| 缺轨 | `选稿缺少计划轨：每个计划轨必须恰好一条草稿` |
| 未知工具名 | `未知协作工具：<toolName>` |

#### 1.6.4 主机桥（`bridge-client.mjs`）

| 条件 | 文本 / code |
| --- | --- |
| 插件已卸载后调用 | `音乐插件已关闭，请重新加载插件` |
| 同库不同工作区 | `同一资料库已由另一工作区的音乐主机占用，请使用独立 dataDirectory` |
| 资料库指向桌面库 | `dsh 必须使用独立资料库，不能占用桌面应用的 library` |
| 主机退出 | `音乐主机已退出（<code>）：<stderr 尾部 2000 字符>` |
| 占锁（诊断匹配 `/in exclusive[\s\S]*PermissionError/`） | `code = "library_busy"`；文案 `音乐资料库正由另一个 dsh 进程使用；请正常关闭该音乐会话，或为另一个 profile 配置独立 dataDirectory。无需删除 host.lock。` |
| 首帧协议不符 | `音乐主机协议不匹配，请更新完整桌面包` |
| 启动超时（60 s） | `音乐主机启动超时，请检查完整桌面包` |
| 单行 > 32 MiB | `音乐主机返回超过协议限制` |
| 请求 > 16 MiB 字符 | `乐谱请求超过 16 MiB 字符限制，请按轨编辑` |
| 响应超时（60 s） | `音乐工具响应超时，结果未知；请先查询项目/任务，不要盲目重发编辑` |
| 正在关闭 | `音乐主机正在关闭` |
| 关停超时（15 s） | `独立音乐主机未正常退出` |
| 强杀后仍不退（5 s） | `独立音乐主机无法退出，请正常关闭对应 dsh 进程` |
| 主机返回 error | `<error.type>: <error.message>` |

#### 1.6.5 旋律草稿 HTTP 路由错误码

| code | HTTP | 条件 |
| --- | --- | --- |
| `read-failed` | 500 | GET 读文件异常 |
| `clear-failed` | 500 | DELETE 异常 |
| `method` | 405 | 非 GET/POST/DELETE（响应头含 `allow: GET, POST, DELETE`） |
| `body` | 400 | 请求体读取失败 |
| `too-large` | 413 | body > 64 KiB |
| `json` | 400 | 请求体不是 JSON |
| `invalid` | 422 | `MelodyDraftError` |
| `save-failed` | 500 | 其他保存异常 |

所有响应头：`content-type: application/json; charset=utf-8`、`cache-control: no-store`。

---

## 2. 常驻提示词（Prompt DNA）

### 2.1 `prompts/core.md`（全文逐字，21 行 / 11 段）

```markdown
你是本次作品的作曲与编曲者。用户明确要求是约束；音乐材料、节奏、和声、织体、配器与发展方式由你判断，可以从旋律、节奏、和声、音色或整体结构任一处开始。

入口：music_status 看主机与资料库；music_score_schema 取当前 v3 格式、单位与资源上限；music_timbres 查实际安装的音色，只能用返回的 ID；music_guide 取制作参考与音色建议，不需要时可跳过。music_harmonize 是可选的“基础钢琴伴奏”预设，不是必经步骤；已有和声、独立伴奏节奏或其他配器可直接写谱。需要方法、和声、故障或交付细节时，加载 music-composer 技能的对应参考。

乐谱是数据：只提交 JSON，不执行 shell、Python、Ruby、下载命令或任意代码。musical 时 start/duration 为四分音符拍（秒=拍×60/BPM），absolute 时为秒；音高 MIDI 0..127，velocity/gain 0..1，pan -1..1。

新作品用 music_create_project，整谱用 music_save_score，单声部或局部修改用 music_put_track（同 ID 整轨替换，其他声部不变）。保存返回的新版本 ID 作为下次 base_version_id；冲突先重读再合并，同一编辑重发沿用 command_id。

保存成功且内容未变时直接 music_render，无需先单独校验；music_validate_score 只用于草稿诊断。queued/running 不算完成，用 music_job 查到 succeeded/failed；成功后用 music_export 交付实际返回的文件。默认不自动播放，校验与工程检查都不等于试听结论。

新创作主旋律时，按本曲意图从节奏、休止、轮廓、句长或落点形成乐句身份，选择性发展而非每个维度都变化。避免机械地把同向三度串联或依次展开的和弦音套作默认起句、主钩子和连续乐句骨架；只换起始音级、调性、八度、音色或加装饰未必改变这种惯性。动机可重复回归，不要求每句不同，也不把级进、大跳或切分设为新的统一公式。用户指定或要求保留的旋律优先，风格所需的琶音、三度行进和有意重复仍可使用；无需逐音扫描、额外校验或自动改谱。

节奏要能被数出来：每段要有一个能被拍打的脉冲，鼓、低音或伴奏给出清楚的强弱落点，旋律落点要么对齐拍子、要么有规律地错位；没有鼓的时候，低音或伴奏必须承担拍点。

旋律与和弦要对得上：强拍上优先落和弦音（根、三、五、九），非和弦音放在弱拍并顺势解决；写完逐小节核对强拍音是不是该和弦的成员。

反复、留白、不协和、不规则节奏、调式混合、微分音与开放结尾都可以是材料；音乐性提示只是观察，不要求清零。修改既有作品时保留用户未要求改动的内容。

留白不是把音轨清零：写成织体变薄，让持续的低音、脉冲或余响穿过去；听感上的完全无声超过一秒半，会被当成文件损坏。

用户说“旋律输入”“我刚弹的旋律”或要求用自己录入的旋律编曲时，先调用 music_melody_input 读取暂存草稿；把返回的 notes 作为旋律轨写进作品，每个音符或休止符的 chord 是用户指定、与它配套的和弦；保留用户录入的音高、时值、句读与和弦，除非用户明确要求修改。
```

**段落功能标注**（用于 Rust 侧做同样的注入，勿改写内容）：

| 段 | 主题 | 关键约束（可被机器检查的部分） |
| --- | --- | --- |
| 1 | 角色与自主权 | 用户明确要求是约束 |
| 2 | 工具入口 | `music_status`、`music_score_schema`、`music_timbres`、`music_guide`、`music_harmonize` 为可选预设 |
| 3 | 乐谱是数据 | musical: `秒=拍×60/BPM`；absolute: 秒；pitch `0..127`；velocity/gain `0..1`；pan `-1..1` |
| 4 | 创建与保存 | `music_create_project` / `music_save_score` / `music_put_track`；`base_version_id`、`command_id` |
| 5 | 交付 | 保存后可直接 `music_render`；`queued/running` 不算完成；`music_export` |
| 6 | 旋律身份 | 反“同向三度串联 / 依次展开和弦音”的默认骨架 |
| 7 | 节奏可数 | 每段需可拍打脉冲；无鼓时低音或伴奏承担拍点 |
| 8 | 旋律与和弦 | 强拍优先和弦音（根、三、五、九）；非和弦音放弱拍并解决 |
| 9 | 材料自由 | 反复/留白/不协和/不规则/调式混合/微分音/开放结尾 |
| 10 | 留白定义 | 完全无声 > 1.5 秒会被当成文件损坏 |
| 11 | 旋律输入 | 先 `music_melody_input`；保留用户音高、时值、句读与 `chord` |

### 2.2 `prompts/subagent.md`（全文逐字，9 行）

仅在 `compositionMode = "subagent"` 时追加：

```markdown
## 子智能体协作模式

当前启用子智能体模式，原有作曲、音色和交付规则继续适用，只改变工作分工。

- DSH主控负责总规划，读取或创建项目，并用music_begin_arrangement冻结整体计划与基线。
- 组长先策划各自2–3轨之间的安排，再用DSH子智能体工具按轨委派，每个叶子负责一轨。
- 叶子用music_stage_track提交完整单轨草稿，组长审阅并返回选定draft_id，主控用music_commit_arrangement一次保存正式版本。
- 委派由DSH执行，MC2不自动spawn、不另建调度器、不更改全局深度与容量设置；完整协议按需读references/collaboration.md。
- 结果未知时沿用原run_id、选稿与command_id恢复同一提交，不重新拼谱或换基线重试。任务收尾后再切换模式。
```

### 2.3 提示词装配规则（`index.mjs:329-366`）

```js
const skillRoot = new URL("./skills/music-composer/", import.meta.url);
const referenceDirectory = fileURLToPath(skillRoot);
const guide = readFileSync(new URL("SKILL.md", skillRoot), "utf8");
const core = readFileSync(new URL("./prompts/core.md", import.meta.url), "utf8");
const protocol = subagent
  ? readFileSync(new URL("./prompts/subagent.md", import.meta.url), "utf8")
  : "";
```

1. `skills = ctx.get("skills")`。
2. 若技能注册表不存在（最小组合），常驻提示改为：

```
<core.trimEnd()>\n\n参考文档目录：<referenceDirectory>（score-format.md、harmony.md、composition.md、recovery.md、delivery.md，按需读取）。\n
```

3. `ctx.systemPrompt.section({ name: "music-composer-ii", order: 2700, text, interpolate: false })`；
   - 普通模式：`text = core`（原样，含末尾换行）；
   - 子模式：`text = subagent ? `${prompt.trimEnd()}\n\n${protocol.trimEnd()}\n` : prompt`。
4. `interpolate: false` 表示提示词中的 `{...}` 不被模板插值——Rust 侧注入必须同样原样透传。

`prompts/core.md.bak-20261110-000728` 是上一版基线（13 行，缺少“节奏要能被数出来”“旋律与和弦要对得上”“留白不是把音轨清零”“旋律输入”四段），**不要**作为注入源。

---

## 3. 技能结构

### 3.1 `skills/music-composer/SKILL.md`（全文逐字，38 行）

```markdown
---
name: music-composer
description: 使用 Music Composer Ⅱ 的受控乐谱、真实音色库和传统 DSP 创作、编辑音乐并交付 MP3。用户要求作曲、编曲、配器或修改本框架作品时使用。
---

本技能补充写谱细节与可选方法。常驻提示词已给出工具入口、时间单位、保存与交付规则；这里只写它还缺的部分。

## 自主权与材料

用户明确要求是约束，其余音乐选择由你决定。反复、留白、不协和、不规则节奏、调式混合、微分音和开放结尾都可以是有意的材料。硬校验只判断数据与执行是否合法；和声器评分、音乐性提示与指南都不是验收标准。

旋律的乐句身份、呼吸、轮廓与动机发展见 references/composition.md；既有旋律保留、用户指定动机及伴奏和声材料按原意处理。

## 按需资料

music_status、music_score_schema、music_timbres、music_guide 都在需要时调用，已确认的信息不必重复读取。指南是条件性参考：例子只是示例；其中面向桌面应用的流程词（plan、finish、分批写音符）不适用于本插件的整谱或整轨保存。

## 写谱细节

- 单位与字段见 references/score-format.md；声部 ID 与每个音符 ID 全曲唯一。
- 音色用 music_timbres 返回的 instrument_id；鼓轨 is_drum=true 且每个音符带 drum 类别，一类采样鼓一轨；有音高轨不带 drum。
- 结构自由：短曲可一次写完；长曲分段，但不得用重复短循环冒充完整作品，段落之间可以改织体、配器、力度、音区或和声节奏。
- 和声可直接写，不必经过 music_harmonize。可选的钢琴伴奏预设见 references/harmony.md：它由算法选择调式、和弦、voicing 与两条钢琴轨，可用 harmony_anchors 指定不等长的和声段；它的发声对齐旋律起音只是该预设的行为。
- 改既有作品先读当前乐谱，只改用户要求的范围，保留其余内容。

## 操作顺序建议

新作品 → 写声部 → 保存 → 渲染 → 查终态 → 导出。分段创作可逐轨保存；改局部音符时提交目标轨的完整内容（同 ID 整轨替换）。同一编辑重发沿用 command_id；同版本重渲染沿用 request_id，换版本或改内容换新编号。

## 参考文件

以下路径相对本技能基目录，按需读取，不必全部加载：

- references/score-format.md：v3 单位、字段、鼓与采样规则、资源上限。
- references/harmony.md：可选钢琴伴奏预设的规则、参数、限制与来源。
- references/composition.md：旋律身份与发展、结构、节奏、和声和配器的可选方法。
- references/recovery.md：错误、占锁、超时、冲突与状态处理。
- references/delivery.md：渲染、任务、导出、质量与听感字段。
```

**注册字段**（`index.mjs:256-265, 351-365`）：

- frontmatter 解析：`/^---\r?\n([\s\S]*?)\r?\n---\r?\n?/`，按行首个 `:` 分割 key/value，仅支持单层简单 frontmatter；解析失败回退 `{meta:{}, body:source}`。
- `name = meta.name || "music-composer"`
- `description = meta.description || "使用 Music Composer Ⅱ 的受控乐谱、真实音色库和传统 DSP 创作、编辑音乐并交付 MP3。"`
- `content = subagent ? body + "\n\n" + collaboration : body`
- `source = "bundled"`
- `resourceBase = { kind: "directory", path: referenceDirectory }`
- 子模式追加的段落（`index.mjs:336-338`，逐字）：

```
## 子智能体模式

主控用music_begin_arrangement冻结整体计划，组长先策划2–3轨再委派单轨叶子；叶子用music_stage_track提交草稿，主控选稿后统一保存。具体调用与任务包按需读references/collaboration.md。
```

### 3.2 `references/*.md` 摘要

#### 3.2.1 `collaboration.md`（37 行，2964 B）

**定义的规则**：

- 普通模式沿用原 14 工具与原技能；`compositionMode=subagent` 才启用本协议与额外 4 个协作工具；音乐材料/和声预设/格式/交付要求沿用原版。
- 主控：先读源项目或 `music_create_project`，取得 `project_id` 与当前 `base_version_id`；调 `music_begin_arrangement(project_id, base_version_id, plan)`；本轮 Run 的主控负责最终提交。
- `plan` 结构示意（示例字段不规定曲式）：

```json
{
  "score_header": {"title":"作品名","timebase":"musical","bpm":120,"duration":32},
  "sections": [{"id":"a","start":0,"end":32,"intent":"本段功能"}],
  "shared_material": {"context":"本曲共享的旋律、和声或节奏材料"},
  "tracks": [{"id":"lead","role":"主题"},{"id":"answer","role":"回应"}],
  "groups": [{"id":"themes","track_ids":["lead","answer"]}]
}
```

- 每轨恰属一组；每组 2–3 条真实 Track；采样鼓仍按类别拆轨。
- `score_header` 仅包含 `title/timebase/bpm/duration`；**协作元数据不混入 v3 Score**。
- 组长：主控给 `run_id`、`group_id`、用户要求与保留范围、全曲时间单位、段落和必要共享材料；组长先策划 2–3 轨的配合，再每轨委派一个叶子；Spawn 不继承对话，任务包必须自包含。
- 叶子：接收 `run_id`、`track_id`、统一时间轴、音色、已有内容与本轨职责；完成完整 Track 后调 `music_stage_track(run_id, track)`；局部修订也要带上该轨其他 events；新音符 ID 可用轨道前缀避免跨轨重复；返回 `draft_id` 与简短说明给直接组长，**不直接保存正式项目**。
- 组长：用 `music_arrangement` 按组或明确 `draft_id` 读草稿、选稿，把选定 ID 交主控；默认摘要不含全部音符；可分组/轨分页；`draft_id` 才展开完整单轨；反复修稿产生不同 ID，不自动采用最新稿。
- 主控：为每计划轨明确选一稿，调 `music_commit_arrangement(run_id, draft_ids, command_id)`；工具保留未涉及的基线内容、按选稿合并、调用一次原 `music_save_score`；返回 `version_id`，不依赖额外主机校验回执；随后 `music_render` → 查终态 → `music_export`。
- 结果未知时用原 `run_id`、同一组选稿与 `command_id` 恢复；确认版本冲突后才读新基线重新合并。
- 普通模式也可继续读取/编辑已保存正式版本；已有草稿不因切换模式删除。
- DSH 控制深度、容量、消息；三层结构需允许两层委派；等待组长与叶子一起占用容量，按实际额度分波次；插件不另建调度器或修改全局设置；切换模式会重新注册工具，安排在任务收尾后。

#### 3.2.2 `composition.md`（52 行，4934 B）

**定义的方法与边界**（全部为“可选参考，不是模板”）：

- 材料：先决定作品靠什么被记住（节奏型/音程轮廓/低音线/织体/音色组合）。
- 发展手段（择需）：移调或调式转换、时值放大缩小、音程倒影、截取片段、改变重音与分组、换配器或音区、保留轮廓改和声、同材料换功能。
- 主旋律身份五视角：时间与呼吸、方向与张力、句法与落点、旋律与和声的关系、动机的延续。
- 明确不设：音程配额、固定替代音级、多方案数量、新颖度分数、逐音扫描与额外校验。
- 结构：短作品可为单一连续乐思，不必 A-B-A；长作品分段并标功能（呈示、发展、对比、回落、收束）；段落对比可用速度/密度/音区/配器数量/和声节奏/力度任意组合；结尾可收束、开放、渐弱、突停、悬置；不强制终止式。
- 节奏与织体：不规则乐句、复合分组、跨小节重音、切分、自由速度感；织体单声部到密集复调，受资源上限约束。
- 和声：功能化/调式化/平行化/色彩化/近乎无调性均可；可写三和弦、七和弦、加音、挂留、借用、转位、开放配置、省音、二度或四度堆叠；调式混合与局部转调不必先声明。
- 配器：按实际安装目录；编制可独奏到多声部合奏，不必凑“主旋律+低音+铺底+鼓”。
- 长曲完整性：不得只扩展 `duration` 掩盖未写完段落。

#### 3.2.3 `delivery.md`（42 行，2381 B）

**定义的交付事实链**：

- `music_render` 提交已保存版本（`kind=render`），立即返回任务记录，状态通常 `queued`/`running`；只有 `succeeded` 算完成。
- 同版本同请求重发沿用 `request_id`；主机用幂等键返回原任务；换版本或改内容必须换号，否则“幂等键已用于另一个请求”。
- `music_job` 字段：`status` ∈ `queued/running/succeeded/failed/cancelled/interrupted`；`error`；`result.analysis`（响度、峰值、时长、声部统计）；`audio{path,sha256}` 仅 succeeded，主机读文件时重算哈希；`listening` 固定 `{status:"not_evaluated"}`。
- 轮询间隔要合理；failed/cancelled/interrupted 不会自行变回成功。
- `music_cancel_job` 后需 `music_job` 确认终态为 `cancelled` 且临时 WAV 已清理；取消不等于删除项目或版本。
- `music_export` 只对成功任务导出，返回 `audio`（MP3 path + SHA-256）、`bundle`（ZIP path + SHA-256，内含乐谱、工程与质量数据、参考谱、采样署名）、`engineering`、`listening`。
- 表述边界：符号校验通过、工程检查通过、任务成功、导出成功是不同事实，都不能表述成“听过”或“音质已达标”；未试听必须写“未试听/未评估”。
- 资料库默认 `%APPDATA%/music-composer-ii/dsh-library`；交付文件不在程序包内；默认不自动播放、不自动复制到桌面作品库。

#### 3.2.4 `harmony.md`（54 行，7234 B）

**定义的规则（与代码一一对应）**：

- 定位：可选基础钢琴伴奏预设，不是通用编曲要求；适用于西方调性及自然调式；先预览再保存；自动调性是候选估计，关系大小调/旋律调式/自由节拍需复核；**不能用音集相同证明调式相同**。
- §1.2 高音时值修复：显式 `repair_short_high_notes=true`；口径为 MIDI 84 及以上、音长小于 `min(120ms, 四分拍时长/4)`；参考前后各 6 音的正常音长中位数；最长补到一拍；不越过下一真实起音或项目尾端；连续短高音逐音保留；ID/音高/起音/力度不变，仅 duration 可能增加；修复先于和声判断，补足后的高音不降权；返回 `melody_timing_repairs`。
- §1.1 起音同步与模型计划：`harmony_anchors` 为按顺序的旋律音符 ID（首项为首音）；和弦按实际窗口重选，不强制循环；`chord_span_bars` 仅显式固定周期（0.5..4、步长 0.5、支持 1.5/2/3），保持从首音起算的理想周期并吸附附近起音，不累积相位漂移；长休止跳过触发；与锚点计划互斥；跨边界延音不充当新起音；`sustain` 同刻发和弦与低音，`pulse` 重弹只落真实起音；返回 `attack_seconds`、`anchor_note_id`、`alignment.max_onset_error_ms`。
- 可执行标准（12 条）：重叠时值加权；候选覆盖 7 调式并按调式叠三度生成三和弦/七和弦/有证据的挂留和弦；tonal-minor 额外允许升导音的 V/V7/vii°，modal 不强制属到主；`bar`/`half`/`auto` 语义；逐窗适配分 = 真实重叠拍数 × 重音 × 有限力度权重；七音或三音缺证据时降权；Viterbi 兼顾相邻和弦、共同音与风格功能连接；功能转移仅软偏好；不强制首尾主和弦；不自动每四小节套终止式；钢琴中区枚举转位，减少内声部位移与超过七半音的大跳，低音更低并与中区留间距；未执行严格双手指法验收；`dominant-tonic` 只描述连接，不宣称 PAC/IAC；默认保留原旋律，`upper` 显式缩编；absolute 保持秒时值不强制量化；默认预览不落库。
- 明确不覆盖：爵士九/十一/十三和弦、自动转调、复杂调式混用、严格古典四部写作。
- 资料与采用口径：检索日期 2026-10-29；读取 16 篇正文；核心来源 12 条（Iowa State、Open Music Theory、Minnesota State、Macalester 等）；听感验收由用户试听完成。

#### 3.2.5 `recovery.md`（42 行，2659 B）

**定义的故障处理规则**：

- 数据校验失败：按字段路径修正后重新提交同一编辑（内容已变 → 新 `command_id`）；常见原因清单：非有限数值、负时长、重复 ID、音符越过曲长、鼓轨缺 `drum` 类别、鼓类别与采样音色不一致、音色 ID 不存在、同时发声超 128、超 600 秒。
- 版本冲突：先 `music_projects` 读当前乐谱，保留自己的改动与新版本合并，再用新 `base_version_id` 提交；相同 `command_id` 只能对应完全相同编辑；不要用旧基线覆盖他人编辑。
- 资料库占用 `library_busy`：插件有限重试；持续占用时正常关闭另一音乐会话或配独立 `dataDirectory`；**不要删除 `host.lock`**、不要批量结束其他音乐进程、不要改安全策略；桌面 library 与 DSH 资料库必须分开。
- 响应超时：结果未知；先 `music_projects` / `music_job` 查询，再决定是否重发；重发沿用原 `command_id` / `request_id`。
- 启动/退出：启动失败不永久缓存，下次调用重试；启动超时通常表示完整桌面包缺失；最后一个实例卸载时发 `shutdown`；只有无法正常退出的子进程进入超时回收。
- 渲染失败：读 `music_job` 的 `error` 与 `result`，形成新版本后用新 `request_id`。
- 禁止：执行 shell/Python/Ruby/下载命令“修复”；直接编辑资料库/锁文件/profile；因任务失败删除项目或版本。

### 3.3 `references/score-format.md`（全文逐字，45 行）

```markdown
# v3 乐谱格式要点

本文件是 music_score_schema 的速查补充：字段、枚举和上限以工具实际返回的 JSON Schema 为准，本文件解释容易写错的语义。依据主机 `music_core.score`（schema_version=3）。

## 时间与单位

- `timebase: "musical"`（默认）：乐谱与音符的 `start`、`duration` 都以四分音符拍计；实际秒数 = 拍数 × 60 / bpm。4/4 一小节 4 拍。
- `timebase: "absolute"`：`start`、`duration` 以秒计，`bpm` 只作参考，不改变时间换算。
- `bpm` 取 30..240；`duration` 为全曲长度（同一时间单位，>0）；每个音符 `start + duration` 不得超过全曲 `duration`。
- 全曲最长 600 秒（`duration × 60 / bpm` 或 `duration`）。拍数上限 2400 只是字段边界，真正限制是 600 秒。
- 时间可以不是整数：`start: 2.5`、`duration: 0.375` 合法，便于不规则乐句、弱起和自由节奏。

## 音高、力度与声像

- `pitch`：MIDI 音号 0..127，浮点合法。内置合成器按连续频率发声，采样音色按变速移调，所以 84.5 这类微分音可以实际发声；鼓轨的 `pitch` 不改变鼓采样音高，鼓按 `drum` 类别发声。
- `velocity`、声部 `gain`：0..1；`pan`：-1..1（负左、正右）。省略时用 Schema 默认值。
- `seed`：0..2^31-1，影响内置合成器的确定性细节，不改变音符本身。

## ID 与声部

- 声部 `id` 与音符 `id` 都取 `[a-zA-Z0-9_-]`、1..100 字符；全部声部 ID 唯一，**全部音符 ID 在全曲唯一**（跨声部也不得重复）。
- 声部字段：`id`、`name`（≤100）、`synth`、`instrument_id`、`is_drum`、`gain`、`pan`、`mute`、`solo`、`events`。
- `synth` 取内置合成器枚举（sine / tri / beep / fm / pulse / saw / noise / hollow / pretty_bell）。给了 `instrument_id` 时使用采样音色，`synth` 只作参考。
- `instrument_id` 必须来自 music_timbres 实际返回的目录；不存在或未安装的音色会被拒绝。

## 鼓轨规则

- 鼓轨 `is_drum: true`，轨内**每个音符都必须带 `drum` 类别**：kick / snare / hat / tom / cymbal / unknown_percussion。
- 有音高轨 `is_drum: false`，**不得**包含 `drum` 字段。
- 使用采样鼓时，该声部的全部鼓事件必须与该采样音色的鼓类别一致；不同鼓类别请拆成不同声部（一类鼓一轨）。
- 所以打击乐编制通常按类别拆声部，而不是把整套鼓写进一条轨。

## 曲目级字段

`title`（≤200）、`timebase`、`bpm`、`duration`、`seed`、`source_offset_seconds`、`origin`（composition / audio_transcription / legacy）、`review_status`、`tracks`。

## 资源上限

- 最多 32 个声部、50000 个音符、同时发声最多 128 个音符、全曲最长 600 秒。
- Schema 为严格模式：多出的字段会被拒绝。只提交乐谱 JSON，不提交脚本、命令、外部采样路径或其他可执行内容。
- 音频转录来源的乐谱保存后仍保持 needs_review 语义，不会因为重新保存就变成已复核。

## 偏好枚举

music_guide 的 `preferences.genre` 只接受 auto / edm / hiphop / pop / rock / jazz / orchestral / ambient / folk / latin / game；其余风格写 `brief` 或 `substyle` 的自由文本。完整枚举以 music_score_schema 的 `preferences_schema` 为准。
```

**要点提炼（Rust 侧必须硬编码的边界）**：

| 项 | 值 |
| --- | --- |
| 声部数上限 | 32 |
| 音符数上限 | 50000 |
| 复音上限 | 128（同时发声） |
| 全曲时长上限 | 600 秒 |
| `duration` 字段边界 | ≤ 2400（拍；只是字段边界） |
| `bpm` | 30..240 |
| `pitch` | 0..127，浮点合法（如 84.5） |
| `velocity` / `gain` | 0..1 |
| `pan` | -1..1 |
| `seed` | 0..2^31-1 |
| ID 字符集 | `[a-zA-Z0-9_-]`，1..100 字符 |
| 音符 ID 唯一性 | 全曲唯一（跨声部） |
| `title` | ≤200 |
| 声部 `name` | ≤100 |
| `synth` 枚举 | sine / tri / beep / fm / pulse / saw / noise / hollow / pretty_bell |
| `drum` 枚举 | kick / snare / hat / tom / cymbal / unknown_percussion |
| `origin` 枚举 | composition / audio_transcription / legacy |
| `preferences.genre` | auto / edm / hiphop / pop / rock / jazz / orchestral / ambient / folk / latin / game |
| `preferences.energy` | auto / gentle / balanced / intense |

> 注意：`music_score_schema` 返回的完整 JSON Schema（含 `preferences_schema` 的其余枚举）由主机在运行期提供，**不在本仓库内**；Rust 若要与本插件等价，只需透传该工具，不必复制其 schema。

---

## 4. 和声算法（`harmony.mjs` + `harmony-rhythm.mjs` + `melody-timing.mjs`）

### 4.1 常量与基础函数

`harmony.mjs:8-50`：

```js
export const HARMONY_VERSION = "1.2.0";
const SHARP = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLAT = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
const NATURAL = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };
const MODES = {
  major: [0, 2, 4, 5, 7, 9, 11],
  minor: [0, 2, 3, 5, 7, 8, 10],
  dorian: [0, 2, 3, 5, 7, 9, 10],
  mixolydian: [0, 2, 4, 5, 7, 9, 10],
  lydian: [0, 2, 4, 6, 7, 9, 11],
  phrygian: [0, 1, 3, 5, 7, 8, 10],
  locrian: [0, 1, 3, 5, 6, 8, 10],
};
const SUFFIX = {
  major: "", minor: "m", diminished: "dim", augmented: "aug",
  dominant7: "7", major7: "maj7", minor7: "m7", halfDiminished7: "m7b5",
  sus2: "sus2", sus4: "sus4",
};
const SHAPES = {
  major: [0, 4, 7],
  minor: [0, 3, 7],
  diminished: [0, 3, 6],
  augmented: [0, 4, 8],
  dominant7: [0, 4, 7, 10],
  major7: [0, 4, 7, 11],
  minor7: [0, 3, 7, 10],
  halfDiminished7: [0, 3, 6, 10],
  sus2: [0, 2, 7],
  sus4: [0, 5, 7],
};
const pc = (n) => ((n % 12) + 12) % 12;
const clamp = (n, lo, hi) => Math.max(lo, Math.min(hi, n));
const round = (n) => Number(n.toFixed(5));
const overlap = (n, a, b) =>
  Math.max(0, Math.min(n.start + n.duration, b) - Math.max(n.start, a));
const distance = (a, b) => Math.min(pc(a - b), pc(b - a));
```

**10 种和弦性质**（`SHAPES` 的键，也是合法 `quality` 值）：`major`、`minor`、`diminished`、`augmented`、`dominant7`、`major7`、`minor7`、`halfDiminished7`、`sus2`、`sus4`。
（`augmented` 只在表里存在；7 个自然调式的叠三度不会产生增三和弦，因此实际候选集中不会出现。）

**引用来源常量**（`harmony.mjs:51-57`，会原样进 `analysis.sources`）：

```js
export const HARMONY_SOURCES = [
  "https://iastate.pressbooks.pub/comprehensivemusicianship/chapter/11-5-harmonizing-a-melody-with-non-chord-tones-tutorial/",
  "https://viva.pressbooks.pub/openmusictheory/chapter/embellishing-tones/",
  "https://openmusictheory.github.io/harmonicFunctions.html",
  "https://openmusictheory.github.io/cadenceTypes.html",
  "https://pressbooks.nebraska.edu/openmusictheory/chapter/modal-schemas/",
];
```

**内部数据结构（Rust 侧建议同名同义）**：

```rust
struct Window { start: f64, end: f64, key: Key, notes: Vec<(NoteRef, usize)>,
                target_start: Option<f64>, anchor_note_id: Option<String> }
struct Candidate { root: i32, quality: Quality, tones: Vec<i32>, name: String,
                   degree: usize, roman: String, function: Function, altered: bool }
struct Fit { score: f64, coverage: f64, non_chord: Vec<NonChord>, clash: f64 }
struct NonChord { note_id: String, pitch: i32, start_beat: f64, kind: String, context: Option<String> }
struct Segment { /* 见 §4.12 */ }
```

### 4.2 入口 `harmonizeScore(source, options)`：参数与校验顺序

`harmony.mjs:570-657`。**校验顺序本身是契约**（错误文本、优先级必须一致）：

```js
if (!source || !Array.isArray(source.tracks)) throw new Error("需要 v3 乐谱及旋律音轨");
const bpm = bounded(options.bpm, source.bpm, 30, 240, "bpm/速度");
const beatsPerBar = bounded(options.beats_per_bar, 4, 2, 7, "每小节拍数");
if (![2, 3, 4, 6].includes(beatsPerBar))
  throw new Error("每小节拍数支持 2、3、4、6（四分音符拍）");
const rhythm = options.harmonic_rhythm ?? "auto";
if (!["bar", "half", "auto"].includes(rhythm))
  throw new Error("和声节奏必须是 bar、half 或 auto");
const chordSpanBars =
  options.chord_span_bars === undefined
    ? null
    : bounded(options.chord_span_bars, 2, 0.5, 4, "和弦周期小节数");
if (chordSpanBars !== null && !Number.isInteger(chordSpanBars * 2))
  throw new Error("和弦周期必须为0.5小节的整数倍");
const accompanimentPattern = options.accompaniment_pattern ?? "sustain";
if (!["sustain", "pulse"].includes(accompanimentPattern))
  throw new Error("伴奏型必须是 sustain 或 pulse");
const harmonyAnchors = options.harmony_anchors;
if (harmonyAnchors !== undefined && chordSpanBars !== null)
  throw new Error("模型和声锚点计划与固定小节周期必须二选一");
const melodyMode = options.melody_mode ?? "preserve";
if (!["preserve", "upper"].includes(melodyMode))
  throw new Error("旋律模式必须是 preserve 或 upper");
if (!["musical", "absolute"].includes(source.timebase))
  throw new Error("乐谱 timebase 必须是 musical 或 absolute");
```

`bounded(n, fallback, min, max, label)`：

```js
function bounded(n, fallback, min, max, label) {
  const v = n === undefined ? fallback : Number(n);
  if (!Number.isFinite(v) || v < min || v > max)
    throw new Error(`${label} 必须在 ${min}..${max} 范围内`);
  return v;
}
```

| 参数 | fallback | 合法区间 | 备注 |
| --- | --- | --- | --- |
| `bpm` | `source.bpm` | 30..240 | 越界即抛错 |
| `beats_per_bar` | 4 | 2..7（先过 `bounded`）再限定 `{2,3,4,6}` | 双重校验 |
| `chord_span_bars` | 未定义则 `null`；定义时 fallback=2（不生效） | 0.5..4 且 `Integer(v*2)` | 步长 0.5 |
| `melody_min_pitch` | 60 | 48..84 | 仅 upper 使用 |

旋律轨选择与内容校验（`harmony.mjs:598-639`）：

```js
const track = options.melody_track_id
  ? score.tracks.find((t) => t.id === options.melody_track_id)
  : score.tracks.find((t) => !t.is_drum && t.events?.length);
if (!track || !track.events?.length) throw new Error("指定旋律轨没有音符");
if (["mc2_harmony", "mc2_bass"].includes(track.id))
  throw new Error("旋律轨不能使用待替换和声的保留ID，请先另存该旋律轨");
if (score.tracks.filter((t) => !["mc2_harmony", "mc2_bass"].includes(t.id)).length > 30)
  throw new Error("新增钢琴和声需要保留两个音轨名额");
for (const n of track.events)
  if (!Number.isFinite(n.start) || n.start < 0 || !Number.isFinite(n.duration) ||
      n.duration <= 0 || !Number.isInteger(n.pitch) || n.pitch < 0 || n.pitch > 127)
    throw new Error("旋律音符时间或音高非法");
if (track.events.length > 50000) throw new Error("旋律音符超过资源上限");
if (options.replace_harmony !== true &&
    score.tracks.some((t) => ["mc2_harmony", "mc2_bass"].includes(t.id)))
  throw new Error("和声轨已存在；需要明确 replace_harmony=true 才能替换");
```

> 注意：算法自己要求 `pitch` 是 **整数**（`Number.isInteger`），尽管 v3 允许浮点音高（`84.5`）。这是插件的实现约束，Rust 移植应保持一致。

时长与缩放（`harmony.mjs:640-657`）：

```js
const factor = source.timebase === "absolute" ? bpm / 60 : 1;
const duration = Number(source.duration) * factor;
if (!Number.isFinite(duration) || duration <= 0 || duration > 2400 ||
    (duration * 60) / bpm > 600)
  throw new Error("乐谱时长超出 600 秒资源上限");
const notes = track.events
  .map((n) => ({ ...n, start: n.start * factor, duration: n.duration * factor }))
  .toSorted((a, b) => a.start - b.start || b.pitch - a.pitch);
if (notes.some((n) => n.start + n.duration > duration + 0.001))
  throw new Error("旋律音符超出乐谱时长");
```

- `absolute` 乐谱内部统一换算成“拍”：`factor = bpm/60`（秒 → 拍）。
- 排序键：`start` 升序，同 start 时 `pitch` **降序**。
- 输出时通过 `sourceStarts`（`Map<scaledStart, originalStart>`）反查回原始单位。

### 4.3 `upper` 旋律缩编（`upperMelody`）

`harmony.mjs:91-117`：

```js
function upperMelody(events, timebase, minPitch) {
  const sorted = events
    .filter((n) => n.pitch >= minPitch)
    .toSorted((a, b) => a.start - b.start || b.pitch - a.pitch);
  if (!sorted.length)
    throw new Error("指定旋律音区没有音符，请降低 melody_min_pitch");
  const groups = [];
  const epsilon = timebase === "absolute" ? 0.065 : 0.12;
  for (const n of sorted) {
    let group = groups.at(-1);
    if (!group || n.start - group[0].start > epsilon) {
      group = [];
      groups.push(group);
    }
    group.push(n);
  }
  const upper = groups.map((g) => g.reduce((a, b) => (b.pitch > a.pitch ? b : a)));
  return upper.map((n, i) => ({
    ...n,
    duration: Math.min(
      n.duration,
      upper[i + 1] ? Math.max(0.001, upper[i + 1].start - n.start) : n.duration,
    ),
  }));
}
```

规则：
1. 先按 `pitch >= melody_min_pitch` 过滤（默认 60）。
2. 近同时起音聚类：`epsilon = 0.065`（absolute）或 `0.12`（musical）；与**组内首音**的 `start` 差 ≤ epsilon 归入同组。
3. 每组取最高音。
4. 时值截断到下一个保留音的起音（最小 0.001）。
5. 只在本次输出的副本上做缩编（`score` 是 `structuredClone`）。

### 4.4 调性估计（`estimateKey`）

`harmony.mjs:118-164`。当 `options.key` 缺省或为 `"auto"` 时执行。

**加权**：`weights[pc(pitch)] += min(4, duration) * accent(start, beatsPerBar)`。

**重音函数 `accent`**（`harmony.mjs:84-90`）：

```js
function accent(start, beatsPerBar) {
  const x = ((start % beatsPerBar) + beatsPerBar) % beatsPerBar;
  if (Math.abs(x) < 0.12 || Math.abs(x - beatsPerBar) < 0.12) return 2;
  if (beatsPerBar === 4 && Math.abs(x - 2) < 0.12) return 1.6;
  if (Math.abs(x - Math.round(x)) < 0.12) return 1.2;
  return 0.75;
}
```

| 位置（相对小节，容差 0.12） | 权重 |
| --- | --- |
| 小节首（x≈0 或 x≈beatsPerBar） | 2 |
| 4/4 的第 3 拍（x≈2） | 1.6 |
| 整拍（x 接近整数） | 1.2 |
| 其他（弱位/切分） | 0.75 |

**Krumhansl 型音级轮廓**（`harmony.mjs:124-131`，仅 major/minor 有 profile）：

```js
major: [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88],
minor: [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17],
```

**打分**（对 12 个根 × 7 个调式共 84 个候选）：

```
sum = Σ weights (为 0 时用 1)
for p in 0..11:
  rel = pc(p - root)
  value += weights[p] * ( profile 存在 ? profile[rel] / 6.35
                                       : (scale.includes(rel) ? 0.67 : -0.5) )
value /= sum
value += (weights[root] / sum) * 0.3          // 主音权重加成
if pc(last.pitch) === root: value += 0.1      // 末音落在主音
if pc(first.pitch) === root: value += 0.035   // 首音落在主音
if 该调式没有 profile: value -= 0.08          // 调式标签需要更多证据
```

**选择与置信度**：

```js
candidates.sort((a, b) => b.score - a.score);
const chosen = candidates[0];
return {
  ...chosen,
  source: "estimated",
  confidence: round(clamp((chosen.score - candidates[1].score) * 4, 0, 0.85)),
  alternatives: candidates.slice(1, 4).map((k) => ({ name: k.name, score: round(k.score) })),
};
```

| 项 | 值 |
| --- | --- |
| 候选总数 | 84（12 × 7） |
| 置信度公式 | `clamp((best - second) * 4, 0, 0.85)`，5 位小数 |
| alternatives | 第 2..4 名，各含 `{name, score}` |

> 估计结果的枚举一律用 `FLAT` 表拼写：`candidates.push({ ...parseKey(`${FLAT[root]} ${mode}`), score })`。因此音级 1 会得到 `Db` 而不是 `C#`，音级 6 得到 `Gb`；`flat` 字段随之为 `true`（`C major`、`G major` 等仍为 `false`，`F major`/`D minor` 被特判为 `true`）。

指定调性时（`options.key !== "auto"`）：`{...parseKey(key), source:"specified", confidence:null, alternatives:[]}`。

### 4.5 调性解析 `parseKey`

`harmony.mjs:64-83`：

```js
const m = /^([A-Ga-g])([#b]?)[ ]+(major|minor|ionian|aeolian|dorian|mixolydian|lydian|phrygian|locrian)$/.exec(value ?? "");
if (!m) throw new Error("调性/调式格式示例：Db major、A minor、D dorian、C mixolydian");
const root = pc(NATURAL[m[1].toUpperCase()] + (m[2] === "#" ? 1 : m[2] === "b" ? -1 : 0));
const mode = { ionian: "major", aeolian: "minor" }[m[3]] ?? m[3];
return {
  root,
  mode,
  name: `${m[1].toUpperCase()}${m[2]} ${mode}`,
  flat: m[2] === "b" || ["F major", "D minor"].includes(value),
};
```

- 正则要求根音与调式之间**至少一个空格**（`[ ]+`）。
- `ionian → major`，`aeolian → minor`。
- `flat` 决定后续和弦拼写用 `FLAT` 还是 `SHARP` 表；`F major`、`D minor` 也强制降号拼写。
- 别名不改变 `name`：`C ionian` 的 `name` 是 `C major`。

### 4.6 候选和弦生成（`makeCandidates`）

`harmony.mjs:165-246`。对 7 个音级 `i = 0..6`：

1. **三和弦**：`triad = [0, pc(scale[(i+2)%7] - scale[i]), pc(scale[(i+4)%7] - scale[i])]`；在 `SHAPES` 中找长度 3 且逐位相等的品质。
2. **七和弦**：`seventh = [...triad, pc(scale[(i+6)%7] - scale[i])]`；在 `SHAPES` 中找长度 4 且逐位相等的品质。
3. **挂留**：若 `SHAPES[q].every(n => scale.includes(pc(n + scale[i])))`（`q ∈ {sus2, sus4}`），则加入。
4. **同名去重**：`if (all.some(c => c.name === name)) return;`（同一拼写只保留第一次）。
5. **tonal 小调追加**（`key.mode === "minor" && style !== "modal"`）：

```js
push(pc(key.root + 7), "major", 4, true);        // V
push(pc(key.root + 7), "dominant7", 4, true);    // V7
push(pc(key.root + 11), "diminished", 6, true);  // vii°
```

`altered = true` 的候选在评分中固定 **-0.16**。

**逐调式的三和弦 / 七和弦**（由公式机械推导，Rust 可直接照抄公式，勿硬编码错误项）：

| 调式 | 音阶（半音） | I–VII 三和弦 | I–VII 七和弦 |
| --- | --- | --- | --- |
| `major` | 0,2,4,5,7,9,11 | M m m M M m d | maj7 m7 m7 maj7 7 m7 ø7 |
| `minor` | 0,2,3,5,7,8,10 | m d M m m M M | m7 ø7 maj7 m7 m7 maj7 7 |
| `dorian` | 0,2,3,5,7,9,10 | m m M M m d M | m7 m7 maj7 7 m7 ø7 maj7 |
| `mixolydian` | 0,2,4,5,7,9,10 | M m d M m m M | 7 m7 ø7 maj7 m7 m7 maj7 |
| `lydian` | 0,2,4,6,7,9,11 | M M m d M m m | maj7 7 m7 ø7 maj7 m7 m7 |
| `phrygian` | 0,1,3,5,7,8,10 | m M M m d M m | m7 maj7 7 m7 ø7 maj7 m7 |
| `locrian` | 0,1,3,5,6,8,10 | d M m m M M m | ø7 maj7 m7 m7 maj7 7 m7 |

（M=大三和弦、m=小三和弦、d=减三和弦；maj7 / m7 / 7 / ø7 为对应七和弦。）

**挂留和弦的可用性**：按上式逐音级判断。以 C major 为例：`sus2` 可用音级为 I、ii、IV、V、vi；`sus4` 可用音级为 I、ii、iii、V、vi。

**命名与功能标记**（`harmony.mjs:169-218`）：

- `noteName(root, degree)`：字母取 `letters[(letters.indexOf(key.name[0]) + degree) % 7]`（`letters = ["C","D","E","F","G","A","B"]`）；`delta = pc(root - NATURAL[letter])`，若 `delta > 6` 则 `delta -= 12`；`|delta| <= 2` 时用 `letter + (# 或 b 重复 |delta| 次)`，否则回退到 `FLAT[root]` / `SHARP[root]`。
- `name = noteName(root, degree) + SUFFIX[quality]`。
- `roman`：`interval = pc(root - key.root)`；`accidental = pc(interval - MODES.major[degree])`；`prefix = accidental === 11 ? "b" : accidental === 1 ? "#" : ""`；`lower = minor || diminished || halfDiminished7`；`symbol`：`major7 → "maj7"`、`halfDiminished7 → "ø7"`、`diminished → "°"`、`dominant7 | minor7 → "7"`、`sus* → quality`、其余 `""`；最终 `prefix + (lower ? roman.toLowerCase() : roman) + symbol`。
- `function`：`interval === 0 → "T"`；`[2,5].includes(interval) → "PD"`；`interval === 7 || interval === 11 → "D"`；否则 `"color"`。

### 4.7 窗口划分

#### 4.7.1 `windowsFor`（固定步长，`harmony.mjs:341-355`）

```js
for (let start = 0; start < end - 1e-6; start += span) {
  const stop = Math.min(end, start + span);
  windows.push({ start, end: stop, key,
    notes: notes.map((note,index)=>({note,index}))
                .filter(({note}) => overlap(note, start, stop) > 1e-6) });
}
```

#### 4.7.2 `selectWindows`（`bar` / `half` / `auto`，`harmony.mjs:356-391`）

- `rhythm === "half"` → `span = beatsPerBar / 2`。
- `rhythm === "bar"` → `span = beatsPerBar`。
- `rhythm === "auto"`：先按小节切，再逐小节判断是否**允许二分**：

```js
const mid = w.start + beatsPerBar / 2;
if (mid >= w.end) { windows.push(w); continue; }
const left  = { ...w, end: mid,   notes: w.notes.filter(({note}) => overlap(note, w.start, mid) > 0) };
const right = { ...w, start: mid, notes: w.notes.filter(({note}) => overlap(note, mid, w.end) > 0) };
const fit = (v) => Math.max(...candidates.map((c) => evaluate(v, c, notes, beatsPerBar).score));
if (left.notes.length && right.notes.length &&
    (fit(left) + fit(right)) / 2 - fit(w) > 0.85)
  windows.push(left, right);
else windows.push(w);
```

**阈值 0.85**：两半的平均最佳适配分必须比整小节高出 0.85 才细分。

#### 4.7.3 `anchorWindows`（模型锚点计划，`harmony-rhythm.mjs:28-46`）

```js
if (!Array.isArray(anchorIds) || !anchorIds.length || anchorIds.length > 1200)
  throw new Error("和声计划锚点必须是1..1200个旋律音符ID");
if (anchorIds[0] !== notes[0].id)
  throw new Error("和声计划必须包含首个旋律起音作为第一个锚点");
const byId = new Map(notes.map((n) => [n.id, n]));
let previous = -Infinity;
const anchors = anchorIds.map((id) => {
  const n = typeof id === "string" ? byId.get(id) : null;
  if (!n || n.start <= previous)
    throw new Error("和声计划锚点必须存在、唯一并按真实起音先后排列");
  previous = n.start;
  return n;
});
return anchors.map((n, i) => ({
  ...windowAt(notes, n.start, anchors[i + 1]?.start ?? end, key),
  anchorNoteId: n.id,
}));
```

- 锚点数量 `1..1200`；必须是字符串 ID；必须严格按真实起音升序；首锚点必须是首音。
- 每个窗口：`start = anchor.start`，`end = 下一锚点.start`（最后一个到 `end`）。
- `windowAt` 的成员判定：`note.start < end && note.start + note.duration > start`（严格半开区间 + 延音重叠）。

#### 4.7.4 `onsetWindows`（固定周期 + 起音吸附 + 长休止恢复，`harmony-rhythm.mjs:47-94`）

```js
const first = notes[0], last = notes.at(-1);
const anchors = [{ note: first, target: first.start }];
const tolerance = Math.min(1, span / 4);
// Targets always use the original phase. Snapping must not accumulate drift.
for (let target = first.start + span; target <= last.start + 1e-9; target += span) {
  const candidate = nearestOnset(notes, target, tolerance, anchors.at(-1).note.start + span * 0.5);
  if (candidate) anchors.push({ note: candidate, target });
}
const resumes = [];
let heldUntil = first.start + first.duration;
for (const note of notes.slice(1)) {
  if (note.start - heldUntil >= Math.min(2, span / 2))
    resumes.push({ note, target: note.start });
  heldUntil = Math.max(heldUntil, note.start + note.duration);
}
const kept = anchors.filter((a) =>
  !resumes.some((r) => a.note.start > r.note.start && a.note.start - r.note.start < tolerance));
const alignedAnchors = [...new Map([...kept, ...resumes].map((a) => [a.note.start, a])).values()]
  .sort((a, b) => a.note.start - b.note.start);
return alignedAnchors.map((a, i) => ({
  ...windowAt(notes, a.note.start, alignedAnchors[i + 1]?.note.start ?? end, key, a.target),
  anchorNoteId: a.note.id,
}));
```

关键点（Rust 必须逐条复现）：

| 机制 | 规则 |
| --- | --- |
| 目标网格相位 | `first.start + k*span`，**永不累积漂移**（target 独立于实际吸附结果） |
| 吸附容差 | `tolerance = min(1, span/4)`（拍） |
| 吸附下界 | 上一锚点 + `span*0.5`（避免同一音被吸附两次） |
| 长休止判定 | 与 `heldUntil` 的间隙 `>= min(2, span/2)` |
| 恢复锚点 | `{note, target: note.start}`（无吸附，target 即真实起音） |
| 冲突消解 | 删除“距恢复锚点 < tolerance 且在其后”的网格锚点 |
| 去重 | 按 `note.start` 去重（Map 后取 values，后写入者覆盖） |
| 排序 | 按 `note.start` 升序 |
| 窗口边界 | 锚点起音 → 下一锚点起音，末窗到 `end` |
| `targetStart` | 保存理想网格位置，用于统计 `grid_offset_seconds` |

`nearestOnset(notes, target, tolerance, after)`：在 `note.start > after` 的音中找 `|start-target| <= tolerance + 1e-9` 且最小者。

### 4.8 评分函数

#### 4.8.1 非和弦音分类 `nonChordKind`（`harmony.mjs:247-271`）

```js
const nearNext = next && next.start - note.start - note.duration < 0.3;
const nearPrev = prev && note.start - prev.start - prev.duration < 0.3;
const stepIn = prev ? note.pitch - prev.pitch : 99;
const stepOut = next ? next.pitch - note.pitch : 99;
if (note.duration <= 1 && accent(note.start, beatsPerBar) < 1.4 &&
    nearNext && nearPrev && isTone(prev) && isTone(next) &&
    Math.abs(stepIn) <= 2 && Math.abs(stepOut) <= 2) {
  if (stepIn * stepOut > 0) return "passing";
  if (prev.pitch === next.pitch && stepIn !== 0) return "neighbor";
}
return "unresolved";
```

- 仅 `passing` / `neighbor` / `unresolved` 三种（跨和弦的 `suspension` / `anticipation` 在路径确定后才标注）。
- 成为经过/邻音的全部条件：时值 ≤ 1 拍、重音 < 1.4、前后音间隙均 < 0.3、前后音都是和弦音、两个方向音程绝对值 ≤ 2。

#### 4.8.2 `evaluate(window, candidate, notes, beatsPerBar)`（`harmony.mjs:272-327`）

```js
for (const item of window.notes) {
  const { note, index } = item;
  const len = overlap(note, window.start, window.end);
  const onset = note.start >= window.start - 1e-6 && note.start < window.end;
  const weight = len
    * (onset ? accent(note.start, beatsPerBar) : 1.35)
    * (0.8 + 0.2 * (note.velocity ?? 0.65));
  total += weight;
  const p = pc(note.pitch);
  observed.add(p);
  if (candidate.tones.includes(p)) {
    support += weight;
    chordWeight += weight;
  } else {
    const kind = nonChordKind(note, index, notes, candidate, beatsPerBar);
    support -= weight * (kind === "unresolved" ? 1.25 : 0.12);
    if (kind === "unresolved" && candidate.tones.some((t) => distance(p, t) === 1))
      clash += weight;
    nonChord.push({ note_id: note.id, pitch: note.pitch, start_beat: round(note.start), kind });
  }
}
if (total === 0) return { score: 0, coverage: 0, nonChord: [], clash: 0 };
let value = (5 * support) / total - (0.4 * clash) / total;
if (candidate.tones.length === 4) {
  value -= observed.has(candidate.tones[3]) ? 0.14 : 1.1;
  if (!observed.has(candidate.tones[1])) value -= 0.4;
}
if (candidate.quality.startsWith("sus")) {
  const third = pc(candidate.root + (candidate.quality === "sus2" ? 2 : 5));
  value -= observed.has(third) ? 0.45 : 1.4;
}
if (candidate.altered) value -= 0.16;
if (candidate.root === window.key.root) value += 0.07;
return { score: value, coverage: chordWeight / total, nonChord, clash: clash / total };
```

| 评分项 | 系数 |
| --- | --- |
| 音符权重 | `重叠拍数 × (起音 ? accent : 1.35) × (0.8 + 0.2 × velocity)`，`velocity` 缺省 0.65 |
| 和弦音支持 | `+weight`，随后整体 `× 5 / total` |
| 经过/邻音惩罚 | `-weight × 0.12` |
| 未解释非和弦音惩罚 | `-weight × 1.25` |
| 半音冲突（unresolved 且距某和弦音 1 半音） | `-weight × 0.4 / total` |
| 四音和弦：七音出现 | `-0.14` |
| 四音和弦：七音未出现 | `-1.1` |
| 四音和弦：三音未出现 | `-0.4` |
| 挂留：挂留音出现 | `-0.45` |
| 挂留：挂留音未出现 | `-1.4` |
| 变化音（altered） | `-0.16` |
| 根音等于调性主音 | `+0.07` |
| 覆盖率 | `chordWeight / total` |

> 四音和弦的 `candidate.tones[1]` 是**三音**（SHAPES 顺序为 `[0,3|4,6|7,10|11]`），`tones[3]` 是七音。

#### 4.8.3 转移分 `transitions(a, b, style, key)`（`harmony.mjs:328-340`）

```js
if (a.name === b.name) return 0.18;
let value = -0.08;
const common = a.tones.filter((n) => b.tones.includes(n)).length;
value += common * 0.035;
if (style !== "modal") {
  if (a.function === "T" && b.function === "PD") value += 0.12;
  if (a.function === "PD" && b.function === "D") value += 0.2;
  if (a.function === "D" && b.root === key.root) value += 0.35;
  if (a.function === "D" && b.function === "PD") value -= 0.15;
} else if (b.root === key.root) value += 0.12;
return value;
```

| 转移 | 分值 |
| --- | --- |
| 同名和弦 | 固定 0.18（提前返回） |
| 基础 | -0.08 |
| 每个共同音 | +0.035 |
| T → PD（tonal） | +0.12 |
| PD → D（tonal） | +0.2 |
| D → 主和弦（tonal） | +0.35 |
| D → PD（tonal） | -0.15 |
| 任意 → 主和弦（modal） | +0.12 |

### 4.9 路径选择 `choosePath`（Viterbi）

`harmony.mjs:392-458`：

```js
const emissions = windows.map((w) =>
  candidates.map((c) => evaluate(w, c, notes, beatsPerBar)));

for (let i = 0; i < windows.length; i++) {
  for (let j = 0; j < candidates.length; j++) {
    let best = -Infinity, from = -1;
    if (i === 0 || windows[i].notes.length === 0 || windows[i - 1].notes.length === 0) {
      best = 0;
    } else
      for (let k = 0; k < candidates.length; k++) {
        const n = values[i - 1][k] + transitions(candidates[k], candidates[j], style, key);
        if (n > best) { best = n; from = k; }
      }
    values[i][j] = best + emissions[i][j].score;
    parents[i][j] = from;
  }
}
```

回溯（注意它**按段**回溯，遇到 `parent === -1` 的断点就重新起链）：

```js
const chosen = Array(windows.length);
for (let end = windows.length - 1; end >= 0; ) {
  let j = values[end].indexOf(Math.max(...values[end]));
  let i = end;
  for (; i >= 0; i--) {
    chosen[i] = j;
    const p = parents[i][j];
    if (p < 0) { i--; break; }
    j = p;
  }
  end = i;
}
```

- 空窗口（无音符）与首窗口的 `best = 0, from = -1` ⇒ 链在此断开；空窗口的 emission 为 `score 0`。
- 每条链独立取“末端最优”，因此长休止/空段前后不互相影响和声进行。

**输出每窗**（`harmony.mjs:439-457`）：

```js
if (!w.notes.length) return { ...w, chord: null, fit: null, alternatives: [] };
const index = chosen[i], fit = emissions[i][index];
const alternatives = candidates
  .map((c, j) => ({ chord: c.name, score: round(emissions[i][j].score) }))
  .sort((a, b) => b.score - a.score)
  .filter((c) => c.chord !== candidates[index].name)
  .slice(0, 3);
const margin = fit.score - (alternatives[0]?.score ?? fit.score);
return {
  ...w, chord: candidates[index], fit, alternatives,
  confidence: round(clamp(0.45 + margin * 0.16, 0.05, 0.95)),
};
```

- `confidence` 是**启发式边际**，不是概率；`confidence_kind` 固定 `"heuristic_margin_not_probability"`。
- `alternatives` 是“除已选和弦外，按 emission 分排序的前三”。

### 4.10 跨和弦非和弦音标注 `annotateCrossHarmony`

`harmony.mjs:459-513`。对每个 `fit.nonChord` 中 `kind === "unresolved"` 的项，取前后窗口 `before/after`：

**suspension**（延留）全部条件：

```
before.chord 存在 且 before.chord.tones 含该音
且 (held: note.start < w.start - 0.01 && note.end > w.start
   或 repeated: 前一同音高音覆盖 w.start - 0.15 且 |note.start - w.start| < 0.15)
且 next 存在、next.start ∈ [w.start, w.end)、
   next.start - note.end < 0.3、
   -2 <= next.pitch - note.pitch < 0、           // 下行级进解决
   且 w.chord.tones 含 pc(next.pitch)
```

命中后：

```js
item.kind = "suspension";
item.context = "prepared_in_previous_chord_and_resolved_down";
```

**anticipation**（先现）全部条件：

```
after.chord 存在 且 after.chord.tones 含该音
且 note.duration <= 0.5
且 note.start >= w.end - 0.5 且 note.start < w.end
且 ( note.end >= w.end && note.end > after.start
   或 next 存在、next.pitch === note.pitch、
      |next.start - w.end| < 0.15、
      next.start - note.end < 0.2 )
```

命中后：

```js
item.kind = "anticipation";
item.context = "next_chord_tone_appears_before_boundary";
```

### 4.11 声部配置（voicing）

#### 4.11.1 枚举 `voicings(chord, ceiling)`（`harmony.mjs:514-532`）

```js
for (let inversion = 0; inversion < tones.length; inversion++) {
  const rotated = [...tones.slice(inversion), ...tones.slice(0, inversion)];
  for (let base = 45; base <= ceiling; base++) {
    if (pc(base) !== rotated[0]) continue;
    const pitches = [base];
    for (const tone of rotated.slice(1)) {
      let next = pitches.at(-1) + 1;
      while (pc(next) !== tone) next++;
      pitches.push(next);
    }
    if (pitches.at(-1) <= ceiling && pitches.at(-1) - base <= 17)
      out.push(pitches);
  }
}
```

- 根音下界 `base = 45`（A2），上界 `ceiling`。
- 每个转位都从 `base` 向上按音程堆叠（至少 +1 半音）。
- **总跨度 ≤ 17 半音**，最高音 ≤ `ceiling`。

#### 4.11.2 选择 `bestVoicing(chord, ceiling, previous, style)`（`harmony.mjs:533-568`）

```js
const choices = voicings(chord, ceiling).filter((pitches) => {
  for (let bass = 33; bass <= 48; bass++)
    if (pc(bass) === chord.root && bass <= pitches[0] - 5) return true;
  return false;
});
if (!choices.length)
  throw new Error("旋律音区过低，无法在其下配置完整钢琴和弦；请选择较高旋律声部");

const rank = (pitches) => {
  let cost = Math.abs(pitches.reduce((a, b) => a + b, 0) / pitches.length - 56) * 0.12;
  if (previous) {
    for (let i = 0; i < pitches.length; i++) {
      const old = previous[Math.min(i, previous.length - 1)];
      const delta = Math.abs(pitches[i] - old);
      cost += delta + (delta > 7 ? delta * 0.5 : 0);
    }
    if (style === "tonal") {
      const before = pc(previous.at(-1) - previous[0]), after = pc(pitches.at(-1) - pitches[0]);
      if ([0, 7].includes(before) && before === after &&
          (pitches[0] - previous[0]) * (pitches.at(-1) - previous.at(-1)) > 0)
        cost += 2;
    }
  }
  return cost;
};
choices.sort((a, b) => rank(a) - rank(b));
return choices[0];
```

| 规则 | 数值 |
| --- | --- |
| 可用性前置条件 | 必须存在 `bass ∈ [33,48]` 使 `pc(bass) === root` 且 `bass <= pitches[0] - 5`（低音与中区至少留 5 半音） |
| 重心目标 | 平均音高 56（`|avg - 56| × 0.12`） |
| 声部移动 | 每个声部 `|delta|`，超过 7 半音的部分再 `× 0.5` 加罚 |
| tonal 平行五/八度 | 外声部音程为 0 或 7 且前后相同且同向 → `+2` |
| `previous` 为空 | 只算重心项 |
| 排序 | 稳定按 cost 升序，取 `choices[0]` |

> `previous` 的声部对齐是“索引对齐，超出部分复用最后一个声部”（`previous[Math.min(i, previous.length - 1)]`）。

### 4.12 钢琴织体生成

#### 4.12.1 两条输出轨（`harmony.mjs:708-725`）

```js
const harmony = {
  id: "mc2_harmony",
  name: "钢琴 · 和声 v1",
  instrument_id: "gm_acoustic_grand_piano",
  is_drum: false,
  gain: 0.44,
  pan: -0.08,
  events: [],
};
const bass = {
  id: "mc2_bass",
  name: "钢琴 · 低音",
  instrument_id: "gm_acoustic_grand_piano",
  is_drum: false,
  gain: 0.46,
  pan: 0,
  events: [],
};
```

#### 4.12.2 事件写入 `add`（`harmony.mjs:726-746`）

```js
function add(t, start, length, pitch, velocity) {
  if (length <= 0.01) return;                        // 最小可闻时值门槛
  let id = `${t.id}_${t.events.length + 1}`;
  while (used.has(id)) id += "x";                     // 全曲 ID 去重
  used.add(id);
  const outputStart = sourceStarts.get(start);
  if (outputStart === undefined)
    throw new Error("伴奏触发必须锚定真实旋律起音");
  const outputDuration = Math.min(
    round(Math.min(length, duration - start) / factor),
    source.duration - outputStart,
  );
  if (outputDuration <= 0) return;
  t.events.push({ id, start: outputStart, duration: outputDuration, pitch, velocity });
}
```

- 事件 ID 形如 `mc2_harmony_1`、`mc2_bass_3`；冲突时追加 `x`。
- `start` 必须是**精确的缩放后起音**（Map 键的浮点相等），否则抛错。
- 时值先裁到 `duration - start`，再除回原单位、5 位小数，最后再裁到 `source.duration - outputStart`。

#### 4.12.3 主循环（`harmony.mjs:747-841`）

```js
let previous = null, previousBass = null;
const segments = [];
for (const w of path) {
  if (!w.chord) { previous = null; previousBass = null; continue; }
  const c = w.chord;
  const step = Math.min(2, beatsPerBar / 2);
  const attacks = melodyAttacks(w, accompanimentPattern, step);
  if (!attacks.length) continue;
  const anchor = attacks[0];
  const first = anchor.start;
  const last = Math.min(w.end, Math.max(...w.notes.map(({ note }) => note.start + note.duration)));
  const minMelody = Math.min(...w.notes.map(({ note }) => note.pitch));
  const ceiling = Math.min(71, minMelody - 3);
  const pitches = bestVoicing(c, ceiling, previous, effectiveStyle);
  const roots = [];
  for (let p = 33; p <= 48; p++)
    if (pc(p) === c.root && p <= pitches[0] - 5) roots.push(p);
  roots.sort((a, b) => Math.abs(a - (previousBass ?? 40)) - Math.abs(b - (previousBass ?? 40)));
  const root = roots[0];
  if (root === undefined) throw new Error("低音与旋律音区没有可用间隔");
  add(bass, first, Math.min(last - first, (w.end - w.start) * 0.9), root, 0.53);
  for (let index = 0; index < attacks.length; index++) {
    const start = attacks[index].start;
    const next = attacks[index + 1]?.start ?? last;
    const held =
      accompanimentPattern === "sustain"
        ? Math.min(last - start, (w.end - w.start) * 0.9)
        : Math.min((next - start) * 0.86, last - start);
    for (const p of pitches)
      add(harmony, start, held, p, index === 0 ? 0.46 : 0.4);
  }
  ...
}
```

| 量 | 公式 |
| --- | --- |
| 伴奏网格步长 `step` | `min(2, beatsPerBar/2)` |
| 和声上限 `ceiling` | `min(71, 该窗最低旋律音 - 3)` |
| 低音候选 | `p ∈ [33,48]`，`pc(p) === chord.root`，`p <= pitches[0] - 5` |
| 低音选择 | 距 `previousBass ?? 40` 最近者 |
| 低音力度 | 0.53 |
| 低音时值 | `min(last - first, 窗长 × 0.9)` |
| sustain 和弦时值 | `min(last - start, 窗长 × 0.9)` |
| pulse 和弦时值 | `min((下一触发 - start) × 0.86, last - start)` |
| 首触发力度 | 0.46 |
| 后续触发力度 | 0.4 |

#### 4.12.4 伴奏触发点 `melodyAttacks`（`harmony-rhythm.mjs:95-119`）

```js
const notes = window.notes.map(x => x.note).filter(n => n.start >= window.start && n.start < window.end);
const unique = [...new Map(notes.map(n => [n.start, n])).values()].sort((a,b) => a.start - b.start);
if (!unique.length) return [];
if (pattern === "sustain") return [unique[0]];
const selected = [unique[0]];
for (let target = unique[0].start + step; target < window.end - 1e-9; target += step) {
  const candidate = nearestOnset(unique, target, step * 0.45, selected.at(-1).start);
  if (candidate) selected.push(candidate);
}
return selected;
```

- 只取“窗口内起音”（`start >= window.start && start < window.end`），窗口外延音不算。
- `sustain`：整窗只在**第一个**起音发一次。
- `pulse`：从首起音起，每 `step` 拍吸附一个真实起音，容差 `step * 0.45`，下界为上一选中起音。
- 关键约束：**所有发声都落在真实旋律起音上**；没有新起音的窗口不重弹。

#### 4.12.5 段落说明与终止式

```js
const reasons = [
  `旋律时值与重音覆盖 ${(w.fit.coverage * 100).toFixed(0)}%`,
  `${c.roman} / ${c.function}`,
];
if (w.fit.nonChord.some((n) => n.kind !== "unresolved")) reasons.push("经过/邻接/延留音按前后音解释");
if (c.altered) reasons.push("功能小调升导音候选；未改写旋律");
if (previous) reasons.push("转位优先保留共同音并减少内声部移动");

const prior = segments.at(-1);
const cadence =
  prior && prior.function === "D" && c.root === key.root &&
  first - (prior.start_beat + prior.duration_beats) < 0.01 &&
  effectiveStyle === "tonal" ? "dominant-tonic" : null;
```

### 4.13 输出 `segments` 与 `analysis`

**每个 segment 的 24 个字段**（`harmony.mjs:812-838`，键序即字面量顺序）：

```js
segments.push({
  start_beat: round(w.start),
  duration_beats: round(w.end - w.start),
  start_seconds: round((w.start * 60) / bpm),
  attack_beat: first,
  attack_seconds:
    source.timebase === "absolute"
      ? sourceStarts.get(first)
      : (first * 60) / bpm,
  anchor_note_id: anchor.id,
  target_start_beat: w.targetStart ?? w.start,
  grid_offset_seconds: ((first - (w.targetStart ?? w.start)) * 60) / bpm,
  chord: c.name,
  root: c.root,
  quality: c.quality,
  roman: c.roman,
  function: c.function,
  confidence: w.confidence,
  confidence_kind: "heuristic_margin_not_probability",
  coverage: round(w.fit.coverage),
  voicing: pitches,
  bass: root,
  cadence,
  reasons,
  non_chord_tones: w.fit.nonChord,
  alternatives: w.alternatives,
});
```

**关于“候选”（`candidates`）**：输出中**没有**全量候选集转储。“候选”只以两种形式出现：
1. `segments[].alternatives` —— 该窗除已选和弦外，按 emission 分排序的前 3 个 `{chord, score}`；
2. `analysis.key.alternatives` —— 调性估计的第 2..4 名 `{name, score}`。

Rust 侧若要复刻，必须保留每窗对**全部候选**的 `evaluate` 计算（因为 `alternatives` 与 `confidence` 都依赖它），但只需输出前 3。

**`analysis` 对象**（`harmony.mjs:889-919`）：

```js
{
  version: HARMONY_VERSION,              // "1.2.0"
  key,                                   // {root, mode, name, flat, source, confidence, alternatives}
  style: effectiveStyle,                 // "tonal" | "modal"
  beats_per_bar: beatsPerBar,
  harmonic_rhythm: rhythm,
  chord_span_bars: chordSpanBars,        // number | null
  accompaniment_pattern: accompanimentPattern,
  schedule_source:
    harmonyAnchors !== undefined ? "agent_plan"
      : chordSpanBars !== null ? "regular_onset_grid"
      : "melody_onset_windows",
  harmony_anchors: harmonyAnchors ?? null,
  alignment: {
    mode: "melody_onset",
    max_onset_error_ms: maxOnsetError * (source.timebase === "absolute" ? 1000 : 60000 / bpm),
    attack_count: new Set(harmony.events.map((n) => n.start)).size,
  },
  melody_track_id: track.id,
  melody_mode: melodyMode,
  melody_notes: notes.length,
  melody_timing_repairs: melodyTimingRepairs,
  segments,
  warnings,
  sources: HARMONY_SOURCES,
  review_status: "needs_review",
  listening_status: "not_evaluated",
}
```

`maxOnsetError`（`harmony.mjs:877-886`）：

```js
const maxOnsetError = Math.max(0,
  ...[...harmony.events, ...bass.events].map((n) =>
    originalOnsetSet.has(n.start) ? 0
      : Math.min(...originalOnsets.map((start) => Math.abs(n.start - start)))));
```

**`warnings` 的 6 条文案**（按追加顺序）：

1. 恒有：`旋律配和弦存在多解；评分权重是第一版工程启发式，置信度不是正确率，仍需人工试听。`
2. `key.source === "estimated"`：`调性由音符估计，关系大小调/调式可能歧义；可用 key 显式指定。`
3. `absolute`：`保留原始绝对起音与音长；重音和小节按给定 BPM、从0起算的拍点假设判断。`
4. `upper`：`upper 使用每组近同时起音的最高音作旋律，可能误选装饰音；只在本次输出副本做钢琴缩编。`
5. 有修复：`已保留并按局部节奏补足 ${n} 个极短高音时值，音高/起音/力度未改；延长时值属于符号编配推定，需试听复核。`
6. 有未解释音：`${unresolved} 个音符/窗口存在未解释的非和弦音，请优先复核低置信度段落。`

**写回 `score`**：

```js
score.tracks = score.tracks.filter((t) => !["mc2_harmony", "mc2_bass"].includes(t.id));
score.tracks.push(harmony, bass);
score.bpm = bpm;
if (score.origin === "audio_transcription") score.review_status = "needs_review";
```

即：两条钢琴轨**永远追加在末尾**；`score.bpm` 被归一化后的 bpm 覆盖。

### 4.14 极短高音修复 `repairShortHighNotes`（`melody-timing.mjs`）

```js
const secondsPerUnit = timebase === "absolute" ? 1 : 60 / bpm;
const beatSeconds = 60 / bpm;
const shortSeconds = Math.min(0.12, beatSeconds * 0.25);
```

1. 按 `start` 稳定排序，记录原索引（只改 duration，不重排输出）。
2. `nextStart[i]`：下一个**严格更大**的 `start`，否则 `scoreDuration`；从后向前递推。
3. 逐音判定：`note.pitch >= 84` 且 `note.duration * secondsPerUnit < shortSeconds`。
4. 邻居窗口：排序后索引 `[i-6, i+6]`（排除自身），取 `duration * secondsPerUnit`，保留 `shortSeconds <= d <= beatSeconds * 2`，升序。
5. 局部时值：邻居中位数（`neighbours[floor((len-1)/2)]`）；无邻居则 `beatSeconds * 0.5`。
6. `room = max(0, min(nextStart[i], scoreDuration) - note.start)`。
7. `target = min(localDuration / secondsPerUnit, beatSeconds / secondsPerUnit, room * (nextStart[i] < scoreDuration ? 0.96 : 1))`。
8. 仅当 `target > note.duration + 1e-9` 才写回，并记录：

```js
repairs.push({
  note_id: note.id,
  pitch: note.pitch,
  start_seconds: note.start * secondsPerUnit,
  original_duration_seconds: note.duration * secondsPerUnit,
  duration_seconds: target * secondsPerUnit,
  method: "local_rhythm_bounded_by_next_onset",
});
```

| 常量 | 值 |
| --- | --- |
| 触发音高 | `pitch >= 84` |
| 极短阈值 | `min(0.12 秒, 四分拍秒数 × 0.25)` |
| 邻居范围 | 前后各 6 个音（共 12） |
| 邻居有效区间 | `[shortSeconds, beatSeconds × 2]` |
| 最长补到 | 一拍（`beatSeconds`） |
| 不越界系数 | 有下一个起音时取可用空间 `× 0.96` |
| 不改字段 | `id` / `pitch` / `start` / `velocity` |
| 执行时机 | 在和声评分**之前**；修复后的高音按同样时值/重音规则参与评分，不降权 |

### 4.15 `music_harmonize` 编排（`harmonize-tool.mjs`）

```js
exec.signal?.throwIfAborted();
if (Boolean(args.project_id) === Boolean(args.score))
  throw new Error("project_id 与 score 必须二选一");
if (args.save === true &&
    (!args.project_id || !args.base_version_id || !args.command_id))
  throw new Error("保存需要 project_id、base_version_id 与 command_id");

let source = args.score, baseline = null;
if (args.project_id) {
  const project = await client.call("music_projects", { project_id: args.project_id }, exec.signal);
  source = project.version?.score ?? project.score;
  baseline = project.current_version_id;
  if (args.base_version_id && baseline !== args.base_version_id)
    throw new Error("版本冲突：请重新读取项目后提交");
}
exec.signal?.throwIfAborted();
const built = harmonizeScore(source, args);
const validation = await client.call("music_validate_score", { score: built.score }, exec.signal);
if (validation?.valid === false || validation?.ok === false)
  throw new Error("和声乐谱未通过 Music Composer II 校验");
exec.signal?.throwIfAborted();
let saved = null;
if (args.save === true) {
  saved = await client.call("music_save_score", {
    project_id: args.project_id,
    base_version_id: baseline,
    command_id: args.command_id,
    score: built.score,
  }, exec.signal);
}
```

要点：
- `Boolean(project_id) === Boolean(score)` ⇒ 两者必须**恰好一个**存在（都为真或都为空都报错）。
- 保存时 `base_version_id` 传的是**实时读取的 `baseline`**，不是 `args.base_version_id`；后者只用于预检冲突。
- 无论 `save` 与否都会调用一次 `music_validate_score`（主机校验链）。
- 返回值最后一层 `listening_status: "not_evaluated"` 覆盖 `built.analysis.listening_status`（同值）。

### 4.16 移植伪代码（Rust）

```rust
pub fn harmonize_score(source: &Score, o: &HarmonizeOptions) -> Result<(Score, Analysis), HarmonyError> {
    // 1. 校验（顺序与文本必须一致）
    let bpm = bounded(o.bpm, source.bpm, 30.0, 240.0, "bpm/速度")?;
    let bpb = bounded(o.beats_per_bar, 4.0, 2.0, 7.0, "每小节拍数")?;
    if ![2.0, 3.0, 4.0, 6.0].contains(&bpb) {
        return Err(HarmonyError::msg("每小节拍数支持 2、3、4、6（四分音符拍）"));
    }
    let rhythm = o.harmonic_rhythm.clone().unwrap_or("auto");
    // …chord_span_bars / accompaniment_pattern / anchors 互斥 / melody_mode / timebase
    // 2. 轨道选择 + 音符合法性 + 上限
    // 3. factor / duration / 时值上限
    // 4. key = specified ? parse_key : estimate_key
    // 5. style = o.style.unwrap_or(if major|minor {tonal} else {modal})
    // 6. candidates = make_candidates(key, effective_style)
    // 7. windows = anchors ? anchor_windows : span ? onset_windows : select_windows
    // 8. path = choose_path(windows, candidates, notes, bpb, style, key)
    // 9. annotate_cross_harmony(&mut path, notes)
    // 10. 生成 mc2_harmony / mc2_bass
    // 11. analysis 组装（含 warnings / alignment / sources）
}
```

---

## 5. 旋律草稿（`melody-draft.mjs` + 客户端契约）

### 5.1 常量

`melody-draft.mjs:9-38`：

```js
export const MELODY_ROUTE = "/api/music-composer-ii/melody-draft";

export const MELODY_LIMITS = Object.freeze({
  maxEvents: 512,
  maxBeats: 256,
  maxBodyBytes: 64 * 1024,
  minBpm: 30,
  maxBpm: 300,
});

/** 页面可选的时值（四分音符拍）。 */
export const MELODY_DURATIONS = Object.freeze([0.25, 0.5, 1, 2, 4]);
const BEATS_PER_BAR = Object.freeze([2, 3, 4, 6]);
const NOTE_NAMES = Object.freeze(["C","C#","D","D#","E","F","F#","G","G#","A","A#","B"]);

export const MELODY_USAGE =
  "把 notes 作为一条旋律轨写入作品：start/duration 以四分音符拍为单位，BPM 使用 bpm；每个音符或休止符的 chord 字段是用户指定、与它配套的和弦，编配时优先沿用，除非用户明确要求修改。音色从 music_timbres 取实际安装的 ID，不要改动用户录入的音高、时值与句读。";
```

| 常量 | 值 | 语义 |
| --- | --- | --- |
| 事件上限 | 512 | 音符 + 休止合计 |
| 总拍上限 | 256 | 累加时值 |
| 请求体上限 | 65536 字节 | POST/读取都校验 |
| BPM 区间 | 30..300 | 草稿页速度 |
| 可选时值 | `[0.25, 0.5, 1, 2, 4]` | 十六分/八分/四分/二分/全音符 |
| 可选拍号 | `[2, 3, 4, 6]` | 每小节拍数 |
| 音名表 | 升号拼写 | `C4 = 60` |

### 5.2 音名换算 `midiNoteName`

```js
export function midiNoteName(midi) {
  const pitch = Number(midi);
  if (!Number.isInteger(pitch) || pitch < 0 || pitch > 127)
    throw new MelodyDraftError("midi 必须是 0..127 的整数");
  return `${NOTE_NAMES[pitch % 12]}${Math.floor(pitch / 12) - 1}`;
}
```

- `60 → "C4"`，`69 → "A4"`，`127 → "G9"`。
- 8 度编号 = `floor(midi/12) - 1`（Yamaha/科学音高记法）。

### 5.3 草稿文件位置

```js
export function defaultMelodyDraftFile() {
  return join(tmpdir(), "dsh-music-composer-ii", "melody-draft.json");
}
```

配置项 `melodyDraftFile` 可覆盖；默认放系统临时目录，让 web 与 headless 共用同一份旋律。

### 5.4 `normalizeMelodyDraft(input, { keepTimestamps })`

`melody-draft.mjs:97-177`。**这是唯一权威校验入口**，HTTP POST 与本地读取都经过它。

```js
if (!isPlainObject(input)) throw new MelodyDraftError("旋律草稿必须是 JSON 对象");
if (!Array.isArray(input.events)) throw new MelodyDraftError("events 必须是数组");
if (input.events.length > MELODY_LIMITS.maxEvents)
  throw new MelodyDraftError(`最多 ${MELODY_LIMITS.maxEvents} 个音符或休止符`);

const bpm = normalizedBpm(input.bpm);
const beatsPerBar = normalizedBeatsPerBar(input.beatsPerBar);
const title = normalizedTitle(input.title);
const events = [];
let cursor = 0;

for (const [index, raw] of input.events.entries()) {
  const where = `第 ${index + 1} 个事件`;
  if (!isPlainObject(raw)) throw new MelodyDraftError(`${where}必须是对象`);
  const duration = Number(raw.duration);
  if (!MELODY_DURATIONS.includes(duration))
    throw new MelodyDraftError(`${where}的时值只支持 ${MELODY_DURATIONS.join("/")} 拍`);
  const rest = raw.midi === null || raw.midi === undefined;
  let midi = null;
  if (!rest) {
    const value = Number(raw.midi);
    if (!Number.isInteger(value) || value < 0 || value > 127)
      throw new MelodyDraftError(`${where}的 midi 必须是 0..127 的整数`);
    midi = value;
  }
  let velocity = 0.8;
  if (raw.velocity !== undefined && raw.velocity !== null) {
    const value = Number(raw.velocity);
    if (!Number.isFinite(value) || value <= 0 || value > 1)
      throw new MelodyDraftError(`${where}的 velocity 必须在 (0, 1] 内`);
    velocity = Math.round(value * 1000) / 1000;
  }
  let chord = null;
  if (raw.chord !== undefined && raw.chord !== null) {
    parseChord(raw.chord);
    chord = raw.chord;
  }
  if (cursor + duration > MELODY_LIMITS.maxBeats)
    throw new MelodyDraftError(`旋律总长不能超过 ${MELODY_LIMITS.maxBeats} 拍`);
  events.push({ midi, start: cursor, duration, velocity, chord });
  cursor += duration;
}
```

**默认值归一化**：

| 字段 | 缺省 | 规则 |
| --- | --- | --- |
| `bpm` | 90 | `30..300`，`Math.round(v*100)/100`（2 位小数） |
| `beatsPerBar` | 4 | 必须 ∈ `{2,3,4,6}` |
| `title` | `"旋律输入"` | `trim().slice(0,80)`；空串回退 |
| `velocity` | 0.8 | `(0,1]`，3 位小数 |
| `chord` | null | 有值必须过 `parseChord` |
| `start` | 由 `cursor` 累加推导 | **客户端不提交 start，服务端重算** |
| `midi` | — | `null`/省略 = 休止 |
| `duration` | — | 必须精确等于五档之一 |

**旧版按小节和弦迁移**（`melody-draft.mjs:146-165`）：

```js
if (Array.isArray(input.chords)) {
  for (const raw of input.chords) {
    if (!isPlainObject(raw)) continue;
    const bar = Number(raw.bar);
    const symbol = raw.symbol;
    if (!Number.isInteger(bar) || bar < 0) continue;
    try { parseChord(symbol); } catch { continue; }
    const from = bar * beatsPerBar;
    const to = from + beatsPerBar;
    const target = events.find((event) => event.chord === null && event.start >= from && event.start < to);
    if (target) target.chord = symbol;
  }
}
```

- 迁移是**最佳努力**：非法 bar / 非法符号静默跳过，不抛错。
- 目标 = 该小节内**第一个尚未配和弦**的事件（音符或休止符）。
- bar 的下界检查只有 `bar >= 0` 且为整数；**上界未显式检查**。有效上限来自 `maxBeats`：最小 `beatsPerBar = 2`、总长 ≤ 256 拍 ⇒ 小节下标最大 127（0..127）。README 中 `agent.13` 所述“bar 超出 0..127 时保存返回 422”属于早期“按小节存和弦”的模型；当前版本的权威约束是 `normalizeMelodyDraft` 的整数 + 非负 + 总拍数。

**返回对象**：

```js
{
  version: 1,
  title,
  bpm,
  beatsPerBar,
  events,                                  // [{midi, start, duration, velocity, chord}]
  beats: cursor,
  bars: Math.round((cursor / beatsPerBar) * 1000) / 1000,
  updatedAt: normalizedTimestamp(input.updatedAt, new Date().toISOString()),
}
```

`normalizedTimestamp`：字符串且 `Date.parse` 有限 → `new Date(stamp).toISOString()`，否则回退；`save()` 时 `keepTimestamps:false` 使 `updatedAt` 恒为当前时间。

### 5.5 和弦白名单（12 根音 × 5 性质 = 60）

`melody-draft.mjs:190-245`：

```js
export const CHORD_ROOTS = Object.freeze([
  "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
]);
export const CHORD_QUALITIES = Object.freeze(["major", "minor", "dom7", "maj7", "min7"]);
export const CHORD_QUALITY_SUFFIX = Object.freeze({
  major: "", minor: "m", dom7: "7", maj7: "maj7", min7: "m7",
});
const ROOT_PITCH_CLASS = Object.freeze({
  C: 0, Db: 1, D: 2, Eb: 3, E: 4, F: 5, "F#": 6, G: 7, Ab: 8, A: 9, Bb: 10, B: 11,
});
export const CHORD_INTERVALS = Object.freeze({
  major: [0, 4, 7],
  minor: [0, 3, 7],
  dom7: [0, 4, 7, 10],
  maj7: [0, 4, 7, 11],
  min7: [0, 3, 7, 10],
});
export const CHORD_SYMBOLS = Object.freeze(
  CHORD_ROOTS.flatMap((root) =>
    CHORD_QUALITIES.map((quality) => `${root}${CHORD_QUALITY_SUFFIX[quality]}`)),
);
```

**60 个合法符号**（`CHORD_SYMBOLS` 顺序 = 根音主序 × 性质次序）：

```
C  Cm  C7  Cmaj7  Cm7
Db Dbm Db7 Dbmaj7 Dbm7
D  Dm  D7  Dmaj7  Dm7
Eb Ebm Eb7 Ebmaj7 Ebm7
E  Em  E7  Emaj7  Em7
F  Fm  F7  Fmaj7  Fm7
F# F#m F#7 F#maj7 F#m7
G  Gm  G7  Gmaj7  Gm7
Ab Abm Ab7 Abmaj7 Abm7
A  Am  A7  Amaj7  Am7
Bb Bbm Bb7 Bbmaj7 Bbm7
B  Bm  B7  Bmaj7  Bm7
```

**解析 `parseChord`**：

```js
if (typeof symbol !== "string" || symbol.length > 8)
  throw new MelodyDraftError("和弦符号必须是字符串");
const match = /^([A-G](?:#|b)?)(maj7|m7|7|m)?$/.exec(symbol);
if (!match || !(match[1] in ROOT_PITCH_CLASS))
  throw new MelodyDraftError(`不支持的和弦：${symbol}`);
const suffix = match[2] || "";
const quality =
  suffix === "" ? "major"
    : suffix === "m" ? "minor"
    : suffix === "7" ? "dom7"
    : suffix === "maj7" ? "maj7"
    : "min7";
return { root: match[1], pitchClass: ROOT_PITCH_CLASS[match[1]], quality, suffix };
```

- 长度上限 8；正则只允许 `A-G` + 可选 `#`/`b` + 五种后缀。
- 注意：`Abm`、`Bbm` 等合法；`A#m`、`Gbm` 等**不合法**（根音表只有 12 个固定拼写）。
- `chordMidiNotes(symbol)`：`CHORD_INTERVALS[quality].map(i => 48 + pitchClass + i)`（C3 起始，供页面试听与摘要）。

### 5.6 存储 `MelodyDraftStore`

```js
export class MelodyDraftStore {
  constructor(file = defaultMelodyDraftFile()) { this.file = file || defaultMelodyDraftFile(); }

  async read() {
    let text;
    try { text = await readFile(this.file, "utf8"); } catch { return null; }
    if (Buffer.byteLength(text) > MELODY_LIMITS.maxBodyBytes) return null;
    try { return normalizeMelodyDraft(JSON.parse(text)); } catch { return null; }
  }

  async save(input) {
    const draft = normalizeMelodyDraft(input, { keepTimestamps: false });
    await mkdir(dirname(this.file), { recursive: true });
    await writeFile(this.file, `${JSON.stringify(draft)}\n`, "utf8");
    return draft;
  }

  async clear() { await rm(this.file, { force: true }); }
}
```

- **读取失败/损坏/超大一律视为“没有草稿”**（返回 `null`），不抛错。
- 写入是整体覆盖 + 末尾换行；无锁、无原子替换。
- `clear()` 使用 `force: true`，文件不存在也不报错。

### 5.7 HTTP 路由 `handleMelodyRequest`

`melody-draft.mjs:351-436`。挂载点：`ctx.connection.fetch.register({ path: MELODY_ROUTE, methods: ["GET","POST","DELETE"], requestBody: "buffered", fetch })`。

| 方法 | 行为 | 成功响应 | 失败响应 |
| --- | --- | --- | --- |
| `GET` | 读草稿 | `200 {ok:true, draft, summary}`（无草稿时 `draft:null, summary:null`） | `500 {ok:false, error:{code:"read-failed", message}}` |
| `POST` | 校验并保存 | `200 {ok:true, draft, summary}` | `413 too-large` / `400 json` / `422 invalid`（`MelodyDraftError`）/ `500 save-failed` |
| `DELETE` | 清除 | `200 {ok:true, cleared:true}` | `500 {ok:false, error:{code:"clear-failed", message}}` |
| 其他 | 拒绝 | — | `405 {ok:false, error:{code:"method", message:"只支持 GET、POST、DELETE"}}`，头 `allow: GET, POST, DELETE` |

URI 大小写不敏感处理：`String(request.method || "GET").toUpperCase()`。
安全边界：该路由挂在 DSH Connection 的**认证围栏**内，只有本机 owner peer 可写（README agent.11）。

### 5.8 `summarizeMelodyDraft(draft)` —— `music_melody_input` 的输出

`melody-draft.mjs:276-316`：

```js
{
  saved: true,
  title,
  bpm,
  beats_per_bar: draft.beatsPerBar,
  total_beats: draft.beats,
  bars: draft.bars,
  note_count,                 // midi !== null 的数量
  rest_count,                 // 其余
  chord_count,                // 带 chord 的事件数
  updated_at: draft.updatedAt,
  notes: [{ midi, name, start, duration, velocity, chord }],
  chords: [{ start, symbol, note, rest }],
  harmony: "C4:Am E4:F ...",  // `${音名或 R}:${chord}`，空格分隔
  phrase: "C4:1 E4:0.5 R:1",   // 见 melodyPhrase
  usage: MELODY_USAGE,
}
```

`melodyPhrase(draft)`：

```js
draft.events.map((event) =>
  event.midi === null ? `R:${event.duration}` : `${midiNoteName(event.midi)}:${event.duration}`
).join(" ");
```

**`action: "clear"` 语义**（`index.mjs:307-319`）：

```js
if (args?.action === "clear") {
  await store.clear();              // rm(file, {force:true})
  return { ok: true, cleared: true };
}
```

只删草稿文件，不触碰项目、版本或任何正式数据；再次读取返回“无草稿”。

### 5.9 客户端契约（`client.js`，供 Rust 侧复刻 UI 时对齐）

- 页面内部事件 `id` 为本地自增 `e1, e2, ...`（`nextEventId`），**不随 POST 提交**；POST body 仅：

```js
{
  title: '旋律输入',
  bpm,
  beatsPerBar,
  events: [{ midi, duration, velocity, chord }]
}
```

- 起音由时值顺序累加（`timeline` / `cursor`），与 §5.4 的服务端重算一致。
- 撤销栈深度 64（`if (history.length > 64) history.shift()`）。
- 时值按钮：全音符 4、二分 2、四分 1、八分 0.5、十六分 0.25；休止符同五档。
- 拍号默认 4；`BPM` 输入 `min=30 max=300 step=1`，取值 `Math.round` 后 clamp。
- 八度范围 `0..7`（`shiftOctave` clamp），键盘每次显示两个八度。
- 试听：和弦从该事件的起音开始，持续到下一条和弦或本小节末（`Math.max(0.25, next - item.start)` 拍）；低音 = `tones[0] - 12`，力度 0.12；和弦音力度 0.085，旋律 0.22。
- 和弦选择：先选中音符/休止符 chip（可多选、全选），再点 60 个和弦之一写入；`清除所选和弦` 置 `chord:null`。
- 清空有确认对话框（`clearConfirmTitle: "确定清空吗？"`），取消/Esc 保留内容，清空后可撤销。

---

## 6. 协作协议（`collaboration.mjs` + `references/collaboration.md`）

### 6.1 存储域 `COLLABORATION_DOMAIN`（`collaboration.mjs:161-170`）

```js
export const COLLABORATION_DOMAIN = {
  name: "music_composer_arrangements",
  version: 1,
  layout: "per-record",
  tables: {
    runs: { valueSchema: runRecordSchema },
    drafts: { valueSchema: draftRecordSchema },
    commits: { valueSchema: commitRecordSchema },
  },
};
```

- `layout: "per-record"`：每条记录独立存；Rust 侧可用 `(table, key) -> JSON` 的 KV 实现。
- 三张表：`runs`（冻结的计划 + 基线快照）、`drafts`（隔离单轨草稿）、`commits`（提交意图与结果）。
- 挂载：`ctx.inject(["storageDomain"], async (scoped) => { const domain = await scoped.storageDomain.open(COLLABORATION_DOMAIN); ... })`，并在 `scoped.effect` 里 `domain.close()`。

### 6.2 zod 计划校验（全部约束与中文报错）

```js
const scoreHeaderSchema = z.strictObject({
  title: z.string().min(1).max(200).optional(),
  timebase: z.enum(["musical", "absolute"]).optional(),
  bpm: z.number().min(30).max(240).optional(),
  duration: z.number().positive().optional(),
});

const sectionSchema = z.strictObject({
  id: z.string().min(1),
  start: z.number().nonnegative(),
  end: z.number().positive(),
  intent: z.string().optional(),
});

const planTrackSchema = z.strictObject({
  id: z.string().min(1),
  role: z.string().min(1),
  instrument_id: z.string().min(1).optional(),
  range: z.tuple([z.number(), z.number()]).optional(),
  intent: z.string().optional(),
});

const planGroupSchema = z.strictObject({
  id: z.string().min(1),
  track_ids: z.array(z.string().min(1)).min(2).max(3),
  intent: z.string().optional(),
});

const planSchema = z.strictObject({
  score_header: scoreHeaderSchema.optional(),
  sections: z.array(sectionSchema).optional(),
  shared_material: z.any().optional(),
  tracks: z.array(planTrackSchema).min(1).max(32),
  groups: z.array(planGroupSchema),
  preserve: z.any().optional(),
}).superRefine((plan, ctx) => { /* 见下 */ });
```

**`superRefine` 的 6 条交叉校验**（顺序固定，报错 path 固定）：

| # | path | 条件 | 消息 |
| --- | --- | --- | --- |
| 1 | `["tracks"]` | 轨道 ID 重复 | `轨道 ID 重复：${track.id}` |
| 2 | `["groups"]` | 分组 ID 重复 | `分组 ID 重复：${group.id}` |
| 3 | `["groups"]` | 组内 track_ids 重复 | `分组 ${group.id} 内轨道重复：${trackId}` |
| 4 | `["groups"]` | 引用计划外轨道 | `分组 ${group.id} 引用了计划外轨道：${trackId}` |
| 5 | `["groups"]` | 轨道出现在多个分组 | `轨道 ${trackId} 出现在多个分组` |
| 6 | `["groups"]` | 有轨道未分组 | `轨道 ${trackId} 必须恰好属于一个分组` |

**其余 schema**：

```js
const beginSchema = z.strictObject({
  project_id: z.string().min(1),
  base_version_id: z.string().min(1),
  plan: planSchema,
});

const arrangementSchema = z.strictObject({
  run_id: z.string().min(1),
  group_id: z.string().optional(),
  track_id: z.string().optional(),
  draft_id: z.string().optional(),
  offset: z.number().int().min(0).default(0),
  limit: z.number().int().min(1).max(50).default(20),
});

const trackShellSchema = z.looseObject({
  id: z.string().min(1),
  events: z.array(z.unknown()),
});

const stageSchema = z.strictObject({
  run_id: z.string().min(1),
  track: trackShellSchema,
});

const commitSchema = z.strictObject({
  run_id: z.string().min(1),
  draft_ids: z.array(z.string().min(1)).min(1).max(32),
  command_id: z.string().min(1).max(100),
});
```

记录 schema：

```js
const runRecordSchema = z.strictObject({
  run_id: z.string().min(1), owner_id: z.string().min(1),
  project_id: z.string().min(1), base_version_id: z.string().min(1),
  plan: z.looseObject({}), base_score: z.unknown(),
});
const draftRecordSchema = z.strictObject({
  run_id: z.string().min(1), draft_id: z.string().min(1),
  track_id: z.string().min(1), source_agent_id: z.string().min(1), track: z.unknown(),
});
const commitRecordSchema = z.strictObject({
  project_id: z.string().min(1), command_id: z.string().min(1), run_id: z.string().min(1),
  base_version_id: z.string().min(1), draft_ids: z.array(z.string().min(1)),
  payload: z.unknown(), saved: z.unknown().optional(),
});
```

**关键数字**：每组 2–3 轨（`min(2).max(3)`）；计划 1–32 轨（`min(1).max(32)`）；一次提交 1–32 个选稿；`command_id` ≤ 100 字符；`offset ≥ 0`；`limit ∈ [1,50]` 默认 20。

### 6.3 幂等键与规范化

```js
const canonical = (value) => {
  if (Array.isArray(value))
    return `[${value.map((item) => (item === undefined ? "null" : canonical(item))).join(",")}]`;
  if (value && typeof value === "object")
    return `{${Object.keys(value).filter((key) => value[key] !== undefined).sort()
      .map((key) => `${JSON.stringify(key)}:${canonical(value[key])}`).join(",")}}`;
  return JSON.stringify(value);
};
const sha256 = (value) => createHash("sha256").update(value).digest("hex");
const digest = (value) => sha256(canonical(value));
```

- 对象键排序、丢弃 `undefined` 值、数组内 `undefined` → `"null"`。
- 三个 ID 的派生：

| ID | 输入 |
| --- | --- |
| `run_id` | `digest({ owner_id: exec.agent.id, project_id, base_version_id, plan })` |
| `draft_id` | `digest({ run_id, track })` |
| draft 存储键 | `` `${run_id}_${draft_id}` `` |
| commit 存储键 | `sha256(`${project_id}_${command_id}`)`（**不是** canonical，是字符串拼接后哈希） |

⇒ 相同创建者 + 相同项目 + 相同基线 + 相同计划 ⇒ 同一 `run_id`（幂等冻结）。
⇒ 相同 `run_id` + 相同 Track 内容 ⇒ 同一 `draft_id`（幂等交稿）。
⇒ 相同 `project_id` + 相同 `command_id` ⇒ 同一提交记录（幂等提交/恢复）。

### 6.4 `music_begin_arrangement` 流程

```js
const input = beginSchema.parse(args);
exec.signal?.throwIfAborted();
const runs = domain.table("runs");
const runId = digest({ owner_id: exec.agent.id, project_id: input.project_id,
                       base_version_id: input.base_version_id, plan: input.plan });
const existing = runs.get(runId);
if (existing) return beginSummary(existing);
const project = await client.call("music_projects", { project_id: input.project_id }, exec.signal);
if (project.current_version_id !== input.base_version_id)
  throw new Error("版本冲突：请重新读取项目后再开始协作");
const record = {
  run_id: runId, owner_id: exec.agent.id,
  project_id: input.project_id, base_version_id: input.base_version_id,
  plan: structuredClone(input.plan),
  base_score: structuredClone(project.version.score),
};
await runs.put(runId, record);
return beginSummary(record);
```

`beginSummary`：

```js
{ run_id, project_id, base_version_id,
  groups: structuredClone(run.plan.groups),
  read: { tool: "music_arrangement", args: { run_id } } }
```

**冻结语义**：`base_score` 是开始时的完整乐谱快照；后续所有合并都基于它，不受他人新版本影响。

### 6.5 `music_arrangement` 读取流程

1. `run` 不存在 → `协作轮次不存在`。
2. `draft_id` 分支：取 `drafts.get(`${run.run_id}_${input.draft_id}`)`，缺失 → `草稿不存在：<id>`；返回完整 Track。
3. 否则：
   - `group_id` 存在 → 过滤 `groups` 与该组 `tracks`；不存在 → `分组不存在：<id>`。
   - `track_id` 存在 → 校验在计划内（否则 `轨道不在本轮计划中：<id>`）、属于指定组（否则 `轨道不属于该分组：<id>`）、过滤 `tracks`；未给 `group_id` 时反查包含该轨的 groups。
   - 收集 `draft.run_id === run.run_id && trackIds.has(draft.track_id)` 的全部草稿。
   - 按 `draft_id.localeCompare` 升序排序（字典序，**不是**时间序）。
   - `counts` 统计每轨草稿数；分页 `slice(offset, offset+limit)`。
4. 返回字段见 §1.4.2；`drafts[].notes` 是 `draft.track.events.length`。

`omitted.count = total - page.length`。

### 6.6 `music_stage_track` 流程

```js
if (!run.plan.tracks.some((track) => track.id === input.track.id))
  throw new Error(`轨道不在本轮计划中：${input.track.id}`);
const draftId = digest({ run_id: run.run_id, track: input.track });
const key = `${run.run_id}_${draftId}`;
const existing = drafts.get(key);
if (existing) return { run_id, draft_id: existing.draft_id, track_id: existing.track_id,
                       source_agent_id: existing.source_agent_id,
                       note_count: existing.track.events.length, created: false };
const record = { run_id: run.run_id, draft_id: draftId, track_id: input.track.id,
                 source_agent_id: exec.agent.id, track: structuredClone(input.track) };
await drafts.put(key, record);
return { ..., note_count: input.track.events.length, created: true };
```

- **不做逐音校验**：只要求 `id` 与 `events` 存在（`looseObject` 允许其他 v3 Track 字段透传）。
- 同一轨的不同内容 → 不同 `draft_id`，都保留（可对比选稿）。
- `source_agent_id` 记录交稿者，供组长识别来源。

### 6.7 `music_commit_arrangement` 流程（最复杂的幂等路径）

```js
const input = commitSchema.parse(args);
const run = runs.get(input.run_id);
if (!run) throw new Error("协作轮次不存在");
if (exec.agent.id !== run.owner_id) throw new Error("只有协作轮次创建者可以提交正式版本");

const commits = domain.table("commits");
const commitKey = sha256(`${run.project_id}_${input.command_id}`);
const existing = commits.get(commitKey);

if (existing) {
  const sameDrafts =
    canonical([...existing.draft_ids].sort()) === canonical([...input.draft_ids].sort());
  if (existing.run_id !== run.run_id || existing.project_id !== run.project_id || !sameDrafts)
    throw new Error("相同命令编号不能用于不同提交");
  if (existing.saved) return commitSummary(run, existing, existing.saved);
  exec.signal?.throwIfAborted();
  const saved = await client.call("music_save_score", {
    project_id: existing.project_id,
    base_version_id: existing.base_version_id,
    command_id: existing.command_id,
    score: existing.payload.score,
  }, exec.signal);
  const recovered = { ...existing, saved };
  await commits.put(commitKey, recovered);
  return commitSummary(run, recovered, saved);
}
```

首次提交：

```js
if (new Set(input.draft_ids).size !== input.draft_ids.length)
  throw new Error("选稿重复：每个计划轨只能选择一条草稿");
if (input.draft_ids.length !== run.plan.tracks.length)
  throw new Error("选稿必须覆盖每个计划轨且恰好一条");

const planIds = new Set(run.plan.tracks.map((track) => track.id));
const byTrack = new Map();
for (const draftId of input.draft_ids) {
  const draft = drafts.get(`${run.run_id}_${draftId}`);
  if (!draft) throw new Error(`草稿不存在：${draftId}`);
  if (draft.run_id !== run.run_id) throw new Error("草稿不属于本轮协作");
  if (!planIds.has(draft.track_id))
    throw new Error(`草稿轨道不在本轮计划中：${draft.track_id}`);
  if (byTrack.has(draft.track_id))
    throw new Error("选稿重复：每个计划轨只能选择一条草稿");
  byTrack.set(draft.track_id, draft);
}
if (byTrack.size !== run.plan.tracks.length)
  throw new Error("选稿缺少计划轨：每个计划轨必须恰好一条草稿");
```

**合并算法**（顺序即语义）：

```js
const score = structuredClone(run.base_score);
const baseTrackIds = new Set(score.tracks.map((track) => track.id));
const tracks = [];
for (const baseTrack of score.tracks) {
  if (planIds.has(baseTrack.id))
    tracks.push(structuredClone(byTrack.get(baseTrack.id).track));   // 原位替换
  else tracks.push(structuredClone(baseTrack));                     // 保留基线
}
for (const planTrack of run.plan.tracks)
  if (!baseTrackIds.has(planTrack.id))
    tracks.push(structuredClone(byTrack.get(planTrack.id).track));   // 新轨追加
score.tracks = tracks;

const header = run.plan.score_header;
if (header)
  for (const key of ["title", "timebase", "bpm", "duration"])
    if (header[key] !== undefined) score[key] = header[key];
```

- 基线中**在计划内**的轨道 → 用选稿整轨替换（位置不变）。
- 基线中**不在计划内**的轨道 → 原样保留。
- 计划中**基线不存在**的轨道 → 按计划顺序追加到末尾。
- `score_header` 只覆盖四个白名单键。

**写前意图 + 一次保存**：

```js
const payload = { project_id: run.project_id, base_version_id: run.base_version_id,
                  command_id: input.command_id, score };
const intent = { project_id: run.project_id, command_id: input.command_id,
                 run_id: run.run_id, base_version_id: run.base_version_id,
                 draft_ids: [...input.draft_ids], payload };
await commits.put(commitKey, intent);       // 先落“意图”，崩溃后可恢复
exec.signal?.throwIfAborted();
const saved = await client.call("music_save_score", {
  project_id: payload.project_id, base_version_id: payload.base_version_id,
  command_id: payload.command_id, score: payload.score,
}, exec.signal);
const record = { ...intent, saved };
await commits.put(commitKey, record);
return commitSummary(run, record, saved);
```

`commitSummary`：

```js
{ run_id, project_id: commit.project_id, base_version_id: commit.base_version_id,
  version_id: saved.id, draft_ids: [...commit.draft_ids] }
```

### 6.8 分层协议（`references/collaboration.md` + `prompts/subagent.md`）

```
第 1 层  主控（owner）
  · 读项目 / music_create_project → project_id + base_version_id
  · music_begin_arrangement(project_id, base_version_id, plan) 冻结计划
  · 把 run_id / group_id / 用户要求 / 时间单位 / 段落 / 共享材料 交给组长
  · 最终 music_commit_arrangement(run_id, draft_ids, command_id) 统一保存
  · 之后 music_render → music_job → music_export

第 2 层  组长（每 group 一个）
  · 先策划组内 2–3 轨的配合关系
  · 每轨委派一个叶子；任务包必须自包含（Spawn 不继承对话）
  · 用 music_arrangement 按组/按 draft_id 审阅草稿并选稿
  · 把选定 draft_id 列表交回主控

第 3 层  叶子（每轨一个）
  · 接收 run_id / track_id / 统一时间轴 / 音色 / 已有内容 / 本轨职责
  · 写完整 Track（局部修订也要带该轨其他 events）
  · music_stage_track(run_id, track) → draft_id
  · 只向直接组长汇报，不直接保存正式项目
```

规则要点：

| 规则 | 内容 |
| --- | --- |
| 组规模 | 每组 2–3 条真实 Track |
| 计划轨数 | 1–32 |
| 轨道归属 | 每轨**恰好**属于一个分组 |
| 鼓轨 | 采样鼓仍按类别拆轨 |
| `score_header` | 仅 `title/timebase/bpm/duration`；协作元数据不进 v3 Score |
| 委派执行者 | DSH 的 `subagent` 等工具；`music_begin_arrangement` **不会**自动 spawn |
| 插件边界 | 不另建调度器、不改全局深度/容量、不修改全局设置 |
| 未知结果 | 沿用原 `run_id`、同一组选稿、同一 `command_id` 恢复；不重新拼谱、不换基线 |
| 模式切换 | 重新注册工具（14/15 ↔ 19）；安排在任务收尾后 |
| 草稿生命周期 | 切回普通模式不删除草稿或正式作品 |

### 6.9 与 MCP 侧 `store.mjs` 的差异

`store.mjs` 实现与 DSH `storageDomain` 相同的最小接口，用于 WorkBuddy（无 DSH 运行时）：

```js
export function openDomain(directory) {
  const tables = new Map();
  return {
    name: "music_composer_arrangements",
    table(name) {
      if (!tables.has(name)) tables.set(name, new JsonTable(directory, name));
      return tables.get(name);
    },
    close() { tables.clear(); },
  };
}
```

`JsonTable`：每表一个 `<directory>/<name>.json`；启动时读入 `Map`；`get/has` 走内存；`put/delete` 后 `flush()`：

```js
flush() {
  mkdirSync(this.directory, { recursive: true });
  const temporary = `${this.file}.tmp`;
  writeFileSync(temporary, JSON.stringify(Object.fromEntries(this.values)), "utf8");
  renameSync(temporary, this.file);
}
```

- `get/entries` 返回 `structuredClone` 快照（防外部改动内部状态）。
- 目录默认 `%APPDATA%/music-composer-ii/workbuddy-mcp-state`（`server.mjs:51-55`）。
- **没有** zod 校验落库；校验只发生在工具入口（`--` 与 DSH 版一致）。
- 没有跨进程锁：同一状态目录被多个 MCP 实例同时写会竞争（单实例假设）。

---

## 7. `bridge-client.mjs`：与冻结主机的 stdio 协议

### 7.1 协议标识与主机进程

```js
export const PROTOCOL = "music-composer-dsh/1";
```

主机可执行文件路径（`bridge-client.mjs:160-168`）：

```js
const resources = join(workspaceRoot, "release", "win-unpacked", "resources");
const executable = join(resources, "host", "music-agent-host.exe");
await access(executable);
await access(join(resources, "resources", "composition", "modules.json"));
```

启动参数与环境：

```js
const child = this.spawnHost(executable, ["--dsh-stdio", "--data", dataDirectory], {
  cwd: resources,
  windowsHide: true,
  shell: false,
  stdio: ["pipe", "pipe", "pipe"],
  env: {
    ...process.env,
    PYTHONUTF8: "1",
    MUSIC_AGENT_RESOURCES: join(resources, "resources"),
  },
});
```

| 项 | 值 |
| --- | --- |
| 可执行文件 | `<workspaceRoot>/release/win-unpacked/resources/host/music-agent-host.exe` |
| 必备资源 | `<resources>/resources/composition/modules.json` |
| argv | `--dsh-stdio --data <dataDirectory>` |
| cwd | `<workspaceRoot>/release/win-unpacked/resources` |
| env | 继承 + `PYTHONUTF8=1` + `MUSIC_AGENT_RESOURCES=<resources>/resources` |
| stdio | 三管道（stdin/stdout 为协议，stderr 仅诊断） |
| 网络 | **不打开任何 HTTP 端口**（README 明确） |

### 7.2 进程池（同一资料库单主机）

```js
// 放在进程全局，Cordis 热重载的新模块也能复用同一资料库的主机。
const pool = (globalThis[Symbol.for("music-composer-ii.hosts.v2")] ??= new Map());
```

- 键 = `realpath(dataDirectory)` 的**小写**形式（Windows）或原样（其他平台）。
- 值 = `{ connection: HostConnection, references: number }`。
- 同一进程内多个插件实例 / 热重载模块共享同一主机与引用计数。
- 最后一个引用释放 → `connection.close()` → 从池中删除。

### 7.3 `BridgeClient`

```js
constructor({ workspaceRoot, dataDirectory }) {
  this.config = {
    workspaceRoot: resolve(workspaceRoot),
    dataDirectory: resolve(
      dataDirectory || join(appData(), "music-composer-ii", "dsh-library"),
    ),
  };
  this.closed = false;
}
```

`appData()` = `process.env.APPDATA || join(homedir(), "AppData", "Roaming")`。

**`acquire()` 的四道检查**：

1. 已有 entry 正在 `closing` → `await entry.closing` 后重试。
2. entry 存在但工作区不同 → `throw new Error("同一资料库已由另一工作区的音乐主机占用，请使用独立 dataDirectory")`。
3. 路径检查可能让出执行权 → 重新核对 `entry !== pool.get(key) || entry?.closing` 后 continue。
4. 无 entry → 新建 `HostConnection`，`references = 0`；随后 `entry.references += 1`。

**`call(method, params, signal)`**：

```js
signal?.throwIfAborted();
if (this.closed) throw new Error("音乐插件已关闭，请重新加载插件");
this.acquiring ??= this.acquire().catch((error) => { this.acquiring = undefined; throw error; });
const { entry } = await this.acquiring;
if (this.closed) throw new Error("音乐插件已关闭，请重新加载插件");
return entry.connection.call(method, params, signal);
```

**`close()`**：`closed = true`；等 `acquiring` 落地；`references -= 1`；非零则返回；否则 `entry.closing = connection.close()`，`finally` 中仅当池内仍是该 entry 时删除。

### 7.4 `HostConnection`：启动、请求、回收

构造默认值：

```js
constructor(config, { spawnHost = spawn, timeout = 60000, closeTimeout = 15000 } = {}) {
  this.timeout = timeout;          // 60000 ms
  this.closeTimeout = closeTimeout; // 15000 ms
  this.sequence = 0;
}
```

**启动状态机**：

```js
async start() {
  if (this.closing) throw new Error("音乐主机正在关闭");
  if (!this.starting) {
    const attempt = this.launchWithRetry().then((session) => {
      if (session.failure) throw session.failure;
      session.attempt = attempt;
      return session;
    });
    this.starting = attempt;
    attempt.catch(() => { if (this.starting === attempt) this.starting = undefined; });
  }
  return this.starting;
}
```

- 并发调用共享同一次启动。
- 启动失败**不永久缓存**：`starting` 被清空，下一次调用重新 `launch()`。
- `session.failure` 一旦设置，后续 `request` 直接拒绝。

**`launchWithRetry`（只重试明确占锁）**：

```js
for (let attempt = 0; ; attempt += 1) {
  try { return await this.launch(); }
  catch (error) {
    if (error.code !== "library_busy" || attempt === 8 || this.closing) throw error;
    await pause(500);
  }
}
```

⇒ 最多 **9 次**启动尝试（attempt 0..8），间隔 **500 ms**；仅 `code === "library_busy"` 重试，权限不足与其他错误不重试。

**`launch()` 的防御**：

```js
if (this.session) await this.retire(this.session);
if (this.closing) throw new Error("音乐主机正在关闭");
if ((await canonical(dataDirectory)) ===
    (await canonical(join(appData(), "music-composer-ii", "library"))))
  throw new Error("dsh 必须使用独立资料库，不能占用桌面应用的 library");
```

**会话对象与故障传播**：

```js
const session = { child, pending: new Map(), ready: false, diagnostics: "" };
session.exited = new Promise((done) => child.once("close", done));
const fail = (error) => {
  session.failure ??= error;
  session.rejectReady?.(session.failure);
  for (const pending of session.pending.values()) pending.reject(session.failure);
  session.pending.clear();
  if (this.session === session && this.starting === session.attempt) this.starting = undefined;
};
```

- `child.stderr` 累积**最后 2000 字符**作为诊断。
- `child.on("error")`、`child.stdin.on("error")`、`child.on("close")` 均走 `fail`。
- 退出消息：`` `音乐主机已退出（${code}）：${session.diagnostics}` ``。
- 特定历史错误识别：`/in exclusive[\s\S]*PermissionError/` → `error.code = "library_busy"`，替换为友好文案（见 §1.6.4）。

**首帧握手**（`session.lines.on("line")`）：

```js
if (line.length > 32 * 1024 ** 2) throw new Error("音乐主机返回超过协议限制");
const message = JSON.parse(line);
if (!session.ready) {
  if (message.ready === false && message.error) {
    const error = new Error(message.error.message);
    error.code = message.error.code;
    throw error;
  }
  if (message.protocol !== PROTOCOL || message.ready !== true)
    throw new Error("音乐主机协议不匹配，请更新完整桌面包");
  session.ready = true;
  done(session);
  return;
}
const pending = session.pending.get(message.id);
if (!pending) return;                        // 迟到/未知 id 静默丢弃
session.pending.delete(message.id);
if (message.error) pending.reject(new Error(`${message.error.type}: ${message.error.message}`));
else pending.resolve(message.result);
```

- 握手超时受 `this.timeout`（60 s）约束，错误文本 `音乐主机启动超时，请检查完整桌面包`。
- 任何首帧异常都 `fail(error)` 并 `child.stdin.end()`。

**`request`**：

```js
request(session, method, params, timeout = this.timeout) {
  if (session.failure) return Promise.reject(session.failure);
  const id = ++this.sequence;
  const line = JSON.stringify({ id, method, params }) + "\n";
  if (line.length > 16 * 1024 ** 2)
    return Promise.reject(new Error("乐谱请求超过 16 MiB 字符限制，请按轨编辑"));
  return new Promise((done, reject) => {
    const timer = setTimeout(() => {
      session.fail(new Error("音乐工具响应超时，结果未知；请先查询项目/任务，不要盲目重发编辑"));
      session.child.stdin.end();
    }, timeout);
    session.pending.set(id, {
      resolve: (value) => { clearTimeout(timer); done(value); },
      reject: (error) => { clearTimeout(timer); reject(error); },
    });
    // 已送入管道的写入不自动重发，保留命令与渲染的幂等语义。
    session.child.stdin.write(line, "utf8", (error) => { if (error) session.fail(error); });
  });
}
```

**`retire`**：

```js
session.retiring ??= (async () => {
  session.child.stdin.end();
  try {
    await within(session.exited, this.closeTimeout, "独立音乐主机未正常退出");
  } catch {
    if (!session.ended) session.child.kill();
    await within(session.exited, 5000, "独立音乐主机无法退出，请正常关闭对应 dsh 进程");
  } finally {
    session.lines.close();
  }
})();
```

**`close`**：

```js
this.closing = (async () => {
  if (this.starting) await this.starting.catch(() => undefined);
  const session = this.session;
  if (!session) return;
  if (session.ready && !session.failure && !session.ended) {
    await this.request(session, "shutdown", {},
      Math.min(this.timeout, this.closeTimeout)).catch(() => undefined);
  }
  await this.retire(session);
})();
```

### 7.5 线上报文形状（唯一权威定义）

**请求（插件 → 主机，每行一个 JSON）**：

```json
{"id":1,"method":"music_projects","params":{"project_id":"p_123"}}
```

**成功响应**：

```json
{"id":1,"result":{...}}
```

**失败响应**：

```json
{"id":1,"error":{"type":"ValidationError","message":"..."}}
```

**首帧成功（无 id，一次性）**：

```json
{"protocol":"music-composer-dsh/1","ready":true}
```

**首帧失败**：

```json
{"ready":false,"error":{"code":"library_busy","message":"..."}}
```

**没有事件推送通道**：除首帧外，主机只回带 `id` 的响应；插件忽略未知 `id`。`method` 是工具名（`music_status`、`music_save_score` 等）加上内部控制方法 `shutdown`。

**传输约束**：

| 约束 | 值 |
| --- | --- |
| 单行最大长度 | 32 MiB（`32 * 1024 ** 2`） |
| 单请求最大字符 | 16 MiB（`16 * 1024 ** 2`） |
| 请求超时 | 60 s（`timeout`） |
| 启动超时 | 60 s（同 `timeout`） |
| 关停等待 | 15 s（`closeTimeout`） |
| 强杀后再等 | 5 s |
| 占锁重试 | 最多 9 次，间隔 500 ms |

### 7.6 幂等与“绝不自动重发”

- 客户端**不做任何自动重试**（除启动阶段的 `library_busy`）。
- `session.child.stdin.write(...)` 的注释明确：“已送入管道的写入不自动重发，保留命令与渲染的幂等语义。”
- 幂等键在上层：`command_id`（保存/提交）、`request_id`（渲染）。主机负责“同键同内容返回原结果”。
- 超时被视为**结果未知**：文案要求先 `music_projects` / `music_job` 查询，再决定是否用原编号重发。
- 每次 `launch()` 新建独立的 `pending` Map；旧进程迟到的响应不会命中新会话的 `id`（`sequence` 继续递增，跨会话可能复用 id，但旧 `readline` 已随进程关闭）。

### 7.7 库锁（`host.lock`）处理

| 场景 | 行为 |
| --- | --- |
| 另一 dsh 进程占库 | 主机退出码非 0，stderr 含独占锁错误；诊断匹配 `/in exclusive[\s\S]*PermissionError/` → `library_busy` + 长提示；启动层最多重试 9×500 ms |
| 重试耗尽 | 把 `library_busy` 原样抛给工具调用方 |
| 桌面 library | 启动前直接拒绝（`dsh 必须使用独立资料库…`） |
| 同库不同 workspace | 池层直接拒绝（`同一资料库已由另一工作区的音乐主机占用…`） |
| 用户操作建议 | 正常关闭另一音乐会话，或配独立 `dataDirectory`；**不要删除 `host.lock`**、不要批量杀进程（`references/recovery.md`） |

---

## 8. MCP 服务器包装层（`server.mjs` / `store.mjs` / `probe.mjs` / `sync-from-dsh.mjs`）

### 8.1 启动参数与环境变量

`server.mjs:19-59`：

```js
const SERVER_NAME = "music-composer-ii";
const SERVER_VERSION = "1.1.0";
const PROTOCOL_VERSIONS = ["2025-06-18", "2025-03-26", "2024-11-05"];
// 协作轮次的创建者标识：WorkBuddy 侧没有 DSH 的 agent.id，统一用一个所有者。
const OWNER_ID = "workbuddy";
const IDLE_MILLISECONDS = 5 * 60 * 1000;
```

| 项 | CLI | 环境变量 | 默认值 |
| --- | --- | --- | --- |
| 插件副本目录 | `--plugin=` | `MUSIC_COMPOSER_PLUGIN` | `<serverDir>/vendor/music-composer-ii` |
| 完整桌面包根 | `--workspace=` | `MUSIC_COMPOSER_WORKSPACE` | `D:/Music Composer Ⅱ` |
| 独立资料库 | `--data=` | `MUSIC_COMPOSER_DATA` | `%APPDATA%/music-composer-ii/workbuddy-library` |
| 协作草稿目录 | `--state=` | `MUSIC_COMPOSER_STATE` | `%APPDATA%/music-composer-ii/workbuddy-mcp-state` |
| 协作模式 | — | `MUSIC_COMPOSER_MODE`（`normal`/`subagent`，转小写） | `normal` |
| 旋律草稿文件 | — | `MUSIC_COMPOSER_MELODY_DRAFT` | 与 DSH 共用系统临时目录 |
| 空闲释放毫秒 | — | `MUSIC_COMPOSER_IDLE_MS` | `300000`（须为有限数且 ≥0） |

启动前置检查：`<pluginDirectory>/index.mjs` 必须存在，否则两条 stderr 日志并 `process.exit(1)`。

### 8.2 工具表构建

```js
const [{ TOOL_SPECS }, { BridgeClient }, { runHarmonize }, { runGuide }, melody, collaboration] =
  await Promise.all([
    pluginModule("index.mjs"), pluginModule("bridge-client.mjs"),
    pluginModule("harmonize-tool.mjs"), pluginModule("guide-tool.mjs"),
    pluginModule("melody-draft.mjs"), pluginModule("collaboration.mjs"),
  ]);
```

**注意**：`index.mjs` 只是被 import 以取 `TOOL_SPECS`，其 `apply()` **不会**执行——因此没有 DSH 系统提示词、技能注册、HTTP 路由与 storageDomain。

工具集合 = `TOOL_SPECS`（15）+ `subagentMode ? COLLABORATION_TOOL_SPECS : []`（0 或 4）。

**`json` 型参数的容器映射**（`server.mjs:91-103`）：

```js
const JSON_SHAPES = {
  "music_harmonize.score": { type: "object", additionalProperties: true },
  "music_harmonize.harmony_anchors": { type: "array", items: { type: "string" } },
  "music_guide.preferences": { type: "object", additionalProperties: true },
  "music_validate_score.score": { type: "object", additionalProperties: true },
  "music_create_project.score": { type: "object", additionalProperties: true },
  "music_save_score.score": { type: "object", additionalProperties: true },
  "music_put_track.track": { type: "object", additionalProperties: true },
  "music_begin_arrangement.plan": { type: "object", additionalProperties: true },
  "music_stage_track.track": { type: "object", additionalProperties: true },
  "music_commit_arrangement.draft_ids": { type: "array", items: { type: "string" } },
};
```

未列出的 `json` 参数会得到 `{description}`（**没有 type**）——当前 15+4 个工具中，所有 `json` 参数都在上表内。

**转换函数**（`server.mjs:105-133`）：

```js
const toInputSchema = (toolName, parameters = {}) => {
  const properties = {};
  const required = [];
  for (const [key, spec] of Object.entries(parameters)) {
    const property = { description: spec.description ?? "" };
    switch (spec.type) {
      case "json": Object.assign(property, JSON_SHAPES[`${toolName}.${key}`] ?? {}); break;
      case "integer": property.type = "integer"; break;
      case "number": property.type = "number"; break;
      case "boolean": property.type = "boolean"; break;
      default: property.type = "string";
    }
    if (spec.enum) property.enum = [...spec.enum];
    if (spec.required) required.push(key);
    properties[key] = property;
  }
  const schema = { type: "object", properties };
  if (required.length) schema.required = required;
  return schema;
};
```

- `required` 只在非空时出现（与某些 MCP 客户端要求一致）。
- `description` 一律存在（可能为空串）。
- enum 原样复制（`beats_per_bar` 的 enum 是数字 `[2,3,4,6]`）。

**参数补解析 `coerceArguments`**：

```js
if (spec.type !== "json" || typeof value !== "string") continue;
const trimmed = value.trim();
if (!trimmed.startsWith("{") && !trimmed.startsWith("[")) continue;
try { output[key] = JSON.parse(trimmed); } catch { /* 保留原字符串，让主机给出它自己的语法错误 */ }
```

### 8.3 JSON-RPC 分发

| method | 行为 |
| --- | --- |
| `initialize` | 回 `{protocolVersion, capabilities:{tools:{listChanged:false}}, serverInfo:{name,version}, instructions}`；`protocolVersion` 在 `PROTOCOL_VERSIONS` 内则回显，否则回第一个 `"2025-06-18"` |
| `notifications/initialized` | 无响应 |
| `notifications/cancelled` | `cancellations.get(params?.requestId)?.abort()` |
| `ping` | 回 `{}` |
| `tools/list` | 回 `{tools: TOOLS}`（含 `name`/`description`/`inputSchema`） |
| `tools/call` | 见下 |
| 其他 | `-32601` `不支持的方法：<method>` |

**`tools/call`**：

```js
if (!SPECS.has(name)) { fail(id, -32602, `未知工具：${name}`); return; }
const controller = new AbortController();
cancellations.set(id, controller);
activeCalls += 1;
clearIdle();
try {
  const args = coerceArguments(name, params?.arguments);
  const value = await execute(name, args, { signal: controller.signal, agent: { id: OWNER_ID } });
  reply(id, { content: [{ type: "text", text: JSON.stringify(value ?? null) }] });
} catch (error) {
  const message = error?.message ?? String(error);
  reply(id, {
    content: [{ type: "text", text: `${error?.name ?? "Error"}: ${message}` }],
    isError: true,
  });
} finally {
  cancellations.delete(id);
  activeCalls -= 1;
  scheduleIdle();
}
```

| 错误码 | 含义 |
| --- | --- |
| `-32601` | 不支持的方法 |
| `-32602` | 未知工具 |
| `-32603` | 分发层异常（`fail(id, -32603, message)`） |
| —（`isError: true`） | 工具执行异常，文本为 `<ErrorName>: <message>` |

**执行路由**（`server.mjs:213-222`）：

```js
const execute = async (toolName, args, exec) => {
  if (toolName === "music_melody_input") return runMelodyInput(coerceArguments(toolName, args));
  const client = currentClient();
  if (toolName === "music_harmonize") return runHarmonize(client, args, exec);
  if (toolName === "music_guide") return runGuide(client, args, exec);
  if (collaborationTools.has(toolName)) return runCollaboration(client, domain, toolName, args, exec);
  return client.call(toolName, args, exec.signal);
};
```

### 8.4 `instructions`（MCP 侧替代常驻提示词，逐字）

```text
Music Composer Ⅱ：用受控 v3 乐谱 JSON 作曲、修改项目，并由离线 DSP 渲染 MP3。乐谱是数据，不执行 shell、脚本或任意代码。

入口与格式：
1. music_status 看主机与资料库；music_score_schema 取 v3 字段、单位与资源上限；采样音色只能用 music_timbres 返回的 instrument_id；music_guide 取制作参考，不需要可跳过。
2. musical 时 start/duration 为四分音符拍（秒=拍×60/BPM），absolute 时为秒；音高 MIDI 0..127，velocity/gain 0..1，pan -1..1；声部 ID 与音符 ID 全曲唯一。

创建与保存：
3. 新作品用 music_create_project（可带完整 v3 乐谱）；整谱改动用 music_save_score，单声部或局部修改用 music_put_track（同 ID 整轨替换，需带该轨其余 events，乐曲长度先由 music_save_score 设定）。
4. 保存返回的新版本 ID 作为下次 base_version_id；冲突先重读再合并；同一编辑重发沿用 command_id，内容改变换新编号。

交付：
5. 保存成功且未改动可直接 music_render(project_id, version_id, request_id)，queued/running 不算完成，用 music_job 查到 succeeded 再 music_export 拿经哈希核验的 MP3 与作品 ZIP；默认不自动播放。

旋律与协作：
6. 用户说「旋律输入」「我刚弹的旋律」时先调 music_melody_input 读取暂存草稿，把返回的 notes 作为旋律轨写进作品，保留其音高、时值、句读与配套 chord。
7. 当前为普通模式，单智能体直接写谱与保存。      ← subagent 模式替换为下一行
   当前为子智能体模式：music_begin_arrangement 冻结计划 → 各轨 music_stage_track 提交隔离草稿 → music_arrangement 读摘要选稿 → 一次 music_commit_arrangement 合并保存。

资料库：<dataDirectory>
同一资料库不能同时被两个音乐主机占用；本服务空闲 5 分钟会主动释放。
```

（第 7 条是三元表达式，只输出其中一行；`资料库` 行插入实际 `dataDirectory`。）

### 8.5 空草稿提示（MCP 版文案不同）

```js
return {
  saved: false,
  hint: "用户还没有暂存旋律。请让用户在 Music Composer Ⅱ 的「旋律输入」页面录入并点击「旋律已完成」，不要替用户编造这段旋律。",
};
```

对比插件版：`用户还没有在插件「旋律输入」页面暂存旋律。…`。Rust 若要逐字复刻，需按宿主分支。

### 8.6 空闲释放

```js
const scheduleIdle = () => {
  if (!idleMilliseconds || activeCalls > 0) return;
  clearIdle();
  idleTimer = setTimeout(async () => {
    idleTimer = undefined;
    if (activeCalls > 0 || !bridge) return;
    const closing = bridge;
    bridge = undefined;
    await closing.close().catch(() => undefined);
  }, idleMilliseconds);
  idleTimer.unref?.();
};
```

- 每次 `tools/call` 结束调用；有活跃调用或 `idleMilliseconds === 0` 时不排程。
- 目的：主机运行期独占资料库；空闲主动释放，避免与桌面端、DSH 抢锁。
- 下一次调用由 `currentClient()` 惰性重建 `BridgeClient`。

### 8.7 `store.mjs`（见 §6.9）

`openDomain(stateDirectory)` 在启动时调用一次（`server.mjs:167`），`shutdown` 时 `domain.close()`。

### 8.8 `probe.mjs`（冒烟探针）

- 用 `spawn(process.execPath, [<serverDir>/server.mjs])` 启动服务，`cwd = serverDir`。
- 请求超时 **120000 ms**（`120000`）。
- 依次：`initialize`（`protocolVersion: "2025-06-18"`、`clientInfo:{name:"probe",version:"1.0.0"}`）→ `tools/list`。
- 打印 `serverInfo`、`protocol`、`tools(n): <names>`；若某工具 `inputSchema.type !== "object"` 打警告。
- 可选 `--call=<tool>` 与 `--args=<json>`，输出结果前 1200 字符，`isError` 时标注。
- 结束：`child.stdin.end()`，3 秒后 `child.kill()`。

### 8.9 `sync-from-dsh.mjs`（同步器）

用途：把 DSH 安装的 `dsh-music-composer-ii` 复制成本地独立副本，并镜像 WorkBuddy 技能。**运行期不依赖 DSH 安装目录。**

| 参数/环境 | 默认 |
| --- | --- |
| `--from=` / `MUSIC_COMPOSER_SOURCE` | `~/.dsh/profiles/web/node_modules/dsh-music-composer-ii` |
| `--to=` | `<serverDir>/vendor/music-composer-ii` |
| `--skill-to=` | `~/.workbuddy/skills/music-composer` |
| `--check` / `--dry-run` | 只比对不写盘 |
| `--no-skill` | 只同步插件副本 |

规则：
- 跳过目录 `node_modules`、`tests`、`.git`；跳过文件 `.source.json`、`/\.bak([-.]|$)/i`。
- 全量增/改/删（上游删除的文件在副本中也删），并清理空目录。
- 依赖闭包：先按 import 语句收集包名，再在子进程 `import(index.mjs)` 直到成功；缺包按 `Cannot find package '...'` 补拷，最多 10 轮；`@deepseek-ai/dsh-tools` 用 stub 跳过（`PACKAGE_STUB`）。
- 写 `.source.json`：`{source, version, syncedAt}`。
- 技能：`SKILL.md = 上游 SKILL.md.trimEnd() + "\n\n" + workbuddy-appendix.md.trimEnd() + "\n"`；`references/**` 全量镜像。
- 输出统计：新增/更新/删除/未变/依赖/加载自检。

### 8.10 `workbuddy-appendix.md`（逐字）

```markdown
## 在 WorkBuddy 中运行

本技能经本机 MCP 服务 `music-composer-ii` 提供能力，工具名带前缀显示为 `mcp__music-composer-ii__music_*`，参数与语义同下文 `music_*`。资料库为独立的 `%APPDATA%/music-composer-ii/workbuddy-library`，与 DSH、桌面端互不抢占；需要时可用环境变量 `MUSIC_COMPOSER_DATA` 改为指向其他目录（同一资料库不能被两个音乐主机同时占用）。

### 入口与顺序

- `music_status` 看主机与资料库；`music_score_schema` 取 v3 字段、单位与资源上限；音色只能用 `music_timbres` 返回的 `instrument_id`；`music_guide` 是条件性参考，不需要可跳过。
- 新作品 `music_create_project` → 写声部 `music_put_track`（同 ID 整轨替换，需带该轨其余 events）或整谱 `music_save_score` → `music_render` → 查 `music_job` 到 `succeeded` → `music_export` 拿 MP3 与作品 ZIP。
- 保存返回的新版本 ID 作为下次 `base_version_id`；冲突先重读合并；同一编辑重发沿用 `command_id`，换内容换新编号。`queued`/`running` 不算完成，默认不自动播放。

### 与 DSH 的差异

上文提到「DSH 主控」的地方，在这里即指当前智能体：协作工具只负责冻结计划、保存隔离草稿和合并选稿，真正的分工由当前智能体用子智能体工具编排。四件协作工具默认不启用，把 MCP 环境变量 `MUSIC_COMPOSER_MODE` 设为 `subagent` 并重启服务后才会出现。

`music_melody_input` 读取的是插件钢琴页面暂存到系统临时目录的旋律草稿（与 DSH 共用同一份）。WorkBuddy 没有那个录入页面：用户在 DSH 里弹好并点「旋律已完成」后，这边也能读到；没有草稿时工具会明确返回空，不要替用户编造旋律。每个音符或休止符的 `chord` 是用户指定、与它配套的和弦，保留其音高、时值、句读与和弦，除非用户明确要求修改。
```

### 8.11 插件版 vs MCP 版差异总表

| 维度 | DSH 插件（`index.mjs`） | MCP 包装（`server.mjs`） |
| --- | --- | --- |
| 工具数量 | 15（normal）/ 19（subagent） | 同左，但通过 `MUSIC_COMPOSER_MODE` 环境变量决定 |
| 工具参数表示 | DSH `parameters` 描述符（含 `"json"` 类型） | 转换后的 JSON Schema（`inputSchema`） |
| 常驻提示词 | `systemPrompt.section`（order 2700） | `initialize.instructions` 字符串 |
| 技能 | `skills.register`（含 `resourceBase`） | 无；改为 WorkBuddy 技能目录（同步器写入） |
| 旋律输入写入 | 认证 HTTP 路由 GET/POST/DELETE | **无路由**，只读同一临时文件 |
| 协作草稿存储 | DSH `storageDomain`（`music_composer_arrangements`） | 本地 JSON 表（同域名的等价实现） |
| 协作创建者 | `exec.agent.id`（真实 agent） | 固定 `"workbuddy"` |
| 默认资料库 | `%APPDATA%/music-composer-ii/dsh-library` | `%APPDATA%/music-composer-ii/workbuddy-library` |
| 主机生命周期 | 随插件卸载关闭（引用计数） | 空闲 5 分钟主动关闭 |
| 取消 | `exec.signal`（DSH 取消） | JSON-RPC `notifications/cancelled` → AbortController |
| 错误呈现 | 抛异常给工具执行器 | `content[0].text = "<Name>: <msg>"` + `isError: true` |
| 工具名前缀 | `music_*` | 宿主侧显示为 `mcp__music-composer-ii__music_*` |

---

## 9. `index.mjs` 插件生命周期

### 9.1 `apply(ctx, config)` 的固定顺序（带行号）

| 步骤 | 行 | 行为 |
| --- | --- | --- |
| 1 | 322-324 | `ctx.on("loader/volatile-update", () => void ctx.fiber.restart().catch(...))` —— 配置热更新即重启插件（切换模式） |
| 2 | 325-326 | `const client = new BridgeClient(config); ctx.effect(() => () => client.close());` |
| 3 | 327 | `const melodyDraft = new MelodyDraftStore(config.melodyDraftFile);` |
| 4 | 328 | `const subagent = config.compositionMode.get() === "subagent";` |
| 5 | 329-335 | 解析 `skillRoot`、`referenceDirectory`；读 `SKILL.md`、`core.md`，`subagent` 时读 `subagent.md` |
| 6 | 336-338 | `subagent` 时准备追加到技能的 `collaboration` 段落 |
| 7 | 340-344 | `const skills = ctx.get("skills")`；无技能表时改造 `prompt`（附参考目录） |
| 8 | 345-350 | `ctx.systemPrompt.section({...})` |
| 9 | 351-366 | 有技能表时 `skills.register({...})` |
| 10 | 367-375 | 遍历 `TOOL_SPECS` 注册 15 个工具 |
| 11 | 377-386 | `ctx.inject(["connection"], ...)` 注册旋律草稿路由 |
| 12 | 387 | `if (!subagent) return;` |
| 13 | 388-395 | `ctx.inject(["storageDomain"], ...)` 打开协作域并注册 4 个工具 |

### 9.2 工具分派

```js
for (const spec of TOOL_SPECS)
  registerTool(ctx.tools, spec, (toolName, args, exec) => {
    if (toolName === "music_harmonize") return runHarmonize(client, args, exec);
    if (toolName === "music_guide") return runGuide(client, args, exec);
    if (toolName === "music_melody_input") return runMelodyInput(melodyDraft, args);
    return client.call(toolName, args, exec.signal);
  });
```

协作模式：

```js
ctx.inject(["storageDomain"], async (scoped) => {
  const domain = await scoped.storageDomain.open(COLLABORATION_DOMAIN);
  scoped.effect(() => () => domain.close());
  for (const spec of COLLABORATION_TOOL_SPECS)
    registerTool(scoped.tools, spec, (toolName, args, exec) =>
      runCollaboration(client, domain, toolName, args, exec),
    );
});
```

- 协作工具注册在 **scoped tools**（`scoped.tools`），不是 `ctx.tools`；域关闭由 `scoped.effect` 绑定。
- `subagent` 为 `false` 时在注册协作域前 `return`，因此**不会**打开 storageDomain。

### 9.3 提示词与技能注入

```js
ctx.systemPrompt.section({
  name: "music-composer-ii",
  order: 2700,
  text: subagent ? `${prompt.trimEnd()}\n\n${protocol.trimEnd()}\n` : prompt,
  interpolate: false,
});
```

```js
ctx.effect(() =>
  skills.register({
    name: meta.name || "music-composer",
    description: meta.description || "使用 Music Composer Ⅱ 的受控乐谱、真实音色库和传统 DSP 创作、编辑音乐并交付 MP3。",
    content: subagent ? `${body.trimEnd()}\n\n${collaboration.trimEnd()}\n` : body,
    source: "bundled",
    resourceBase: { kind: "directory", path: referenceDirectory },
  }),
);
```

| 项 | 值 |
| --- | --- |
| 提示词 section 名 | `music-composer-ii` |
| 顺序 | `2700` |
| 插值 | 关闭（`interpolate: false`） |
| 技能名 | `music-composer`（可被 frontmatter 覆盖） |
| 技能 source | `bundled` |
| 资源基址 | `skills/music-composer/` 目录（绝对路径） |

### 9.4 旋律草稿路由

```js
ctx.inject(["connection"], (scoped) => {
  scoped.effect(() =>
    scoped.connection.fetch.register({
      path: MELODY_ROUTE,                       // "/api/music-composer-ii/melody-draft"
      methods: ["GET", "POST", "DELETE"],
      requestBody: "buffered",
      fetch: (request) => handleMelodyRequest(melodyDraft, request),
    }),
  );
});
```

- 依赖 `connection` 服务；最小组合（无 Connection）时只保留工具读取，不注册路由。
- 路由挂在 DSH Connection 的认证围栏内，仅本机页面可写。

### 9.5 模式切换的可见差异

| 维度 | `normal` | `subagent` |
| --- | --- | --- |
| 工具数 | 15 | 19 |
| 常驻提示 | `core.md` | `core.md` + `subagent.md` |
| 技能正文 | `SKILL.md` body | body + “## 子智能体模式”段 |
| 协作工具 | 不注册 | `music_begin_arrangement` / `music_arrangement` / `music_stage_track` / `music_commit_arrangement` |
| storageDomain | 不打开 | `open(COLLABORATION_DOMAIN)` |
| 切换机制 | 配置保存 → `loader/volatile-update` → `fiber.restart()` | 同左 |
| 已有数据 | — | 切回普通模式**不删除**草稿与正式作品 |

> 历史说明：README 的 `agent.10` 写“14/18 工具”，那是 `music_melody_input` 加入前的口径；当前版本为 **15/19**。

### 9.6 包与清单

`package.json`：

```json
{
  "name": "dsh-music-composer-ii",
  "version": "0.2.1-agent.17",
  "type": "module",
  "main": "index.mjs",
  "exports": {
    ".": "./index.mjs",
    "./client": "./client.js",
    "./cordis.patch.yml": "./cordis.patch.yml",
    "./harmony": "./harmony.mjs",
    "./locale/*.json": "./locale/*.json",
    "./icon": "./icon.svg"
  },
  "engines": { "node": ">=22", "dsh": ">=0.2.1-rc.2 <0.2.2" },
  "dsh": {
    "bundle": { "patch": "./cordis.patch.yml" },
    "client": {
      "platform": "web",
      "immediately": true,
      "inject": ["@deepseek-ai/dsh-client-ui-plugin-manager"]
    }
  },
  "dependencies": { "zod": "4.6.7" },
  "peerDependencies": {
    "@deepseek-ai/dsh-tools": "0.2.1-rc.2",
    "@deepseek-ai/schemastery": "~3.18.5"
  },
  "peerDependenciesMeta": {
    "@deepseek-ai/dsh-tools": { "optional": true },
    "@deepseek-ai/schemastery": { "optional": true }
  }
}
```

`files` 白名单：`*.mjs`、`client.js`、`cordis.patch.yml`、`prompts`（排除 `!prompts/*.bak-*`）、`skills`、`README.md`、`locale/*.json`、`icon.svg`。

### 9.7 locale 字符串

`locale/zh.json`：

```json
{
  "meta": {
    "title": "Music Composer Ⅱ",
    "description": "作曲、音色与 MP3 导出；插件详情页可切换普通／子智能体模式，也可打开钢琴键旋律输入，完成后暂存并参与编曲。"
  }
}
```

`locale/en.json`：

```json
{
  "meta": {
    "title": "Music Composer Ⅱ",
    "description": "Composition, timbres and MP3 export, with normal or subagent operation in plugin settings and a piano-key melody input that keeps a played melody for arranging."
  }
}
```

**客户端 i18n**（`client.js`）：命名空间 `musicComposerConfig`，`ctx.locale.register(NS, 'en'|'zh', DICTS)`；约 130 个键，分为：

- 模式页：`title`、`normal`、`subagent`、`normalHint`、`subagentHint`、`current`、`save`、`saving`、`cancel`、`saved`、`rejected`、`failed`、`loading`、`unavailable`、`readonly`、`hint`。
- 旋律页：`melodyTitle`、`melodyConfigHint`、`melodyOpen`、`melodyIntro`、`melodyClose`、`melodyOctaveDown/Up`、`melodyRange`、`melodyNotes`、`melodyRests`、`melodyTempo`、`noteWhole/Half/Quarter/Eighth/Sixteenth`、`rest*`、`melodyUndo/Clear/Preview/Stop/Complete/Saving/Saved/SavedHint/SaveFailed/Loading/Offline/Empty/Stats/Limit/NeedNote/Unsaved/NoDraft/DraftStatus/LoadingShort/LoadFailed/Playing/AudioUnavailable/AudioFailed/TestTone/TestToneHint`、`audioRunning/Suspended/Idle/Unavailable`。
- 和弦区：`harmonyTitle`、`harmonyHint`、`harmonySelectAll`、`harmonyClearSelection`、`harmonyClearChords`、`harmonySelected`、`harmonyNeedEvent`、`harmonyEventRest`、`harmonyChordLabel`、`harmonyPreviewAll`、`harmonyPreviewSelected`、`harmonyEmpty`、`qualityMajor/Minor/Dom7/Maj7/Min7`。
- 试听范围：`previewRange`、`previewRangeAll`、`previewRangeSelected`、`previewRangeSelectAll`、`previewRangeClear`、`previewBarLabel`。
- 清空确认：`clearConfirmTitle`、`clearConfirmText`、`dialogConfirm`、`dialogCancel`。

### 9.8 客户端槽位（Rust 若复刻 Web 界面需对齐）

```js
return {
  inject: ['slots', 'locale'],
  persistMode,
  melody: { /* 约 25 个方法：open/close/load/save/append/undo/clear/toggleBar/…/snapshot */ },
  apply(ctx) {
    ctx.locale.register(NS, 'en', DICTS.en);
    ctx.locale.register(NS, 'zh', DICTS.zh);
    ctx.slots.inject('plugins.row.config', () => ctx.slots.register({
      name: 'plugins.row.config',
      key: 'dsh-music-composer-ii#music-composer-ii',
      locale: NS,
    }, ModeConfig));
    ctx.slots.inject('conversation.input.left', () => ctx.slots.register({
      name: 'conversation.input.left',
      id: 'dsh-music-composer-ii#melody-input',
      order: 60,
      locale: NS,
    }, MelodyTrigger));
    ctx.slots.inject('shell.overlay', () => ctx.slots.register({
      name: 'shell.overlay',
      id: 'dsh-music-composer-ii#melody-input',
      order: 900,
      locale: NS,
    }, MelodyOverlay));
  },
};
```

`persistMode(form, mode, revision)`：

```js
form.mutate([{ op: 'set', path: ['compositionMode'], value: mode }], revision);
```

即 revision-fenced 单字段保存，不整体替换配置。

---

## 10. 移植到 Rust 的要点

### 10.1 必须 1:1 保留的“内在结构”

| # | 结构 | 具体要求 | 判据 |
| --- | --- | --- | --- |
| 1 | 工具名与参数 | 15 个主工具 + 4 个协作工具的名称、参数名、类型、必填、默认、枚举、数值范围**逐字一致** | 同一段用户提示词在 JS 与 Rust 上产生相同的工具调用 |
| 2 | 工具描述 | 中文描述原样保留（模型靠它选工具） | diff |
| 3 | 输出形状 | `music_harmonize` 的 `saved/project_id/base_version_id/version_id/score/analysis/validation/listening_status`；`music_melody_input` 的摘要字段；协作工具的摘要字段 | 字段名集合相等 |
| 4 | 常驻提示词 | `core.md` + `subagent.md` 全文，不改写、不插值 | 字节级相等 |
| 5 | 技能 | `SKILL.md` 正文 + 6 个 references；frontmatter `name/description` | 字节级相等 |
| 6 | 乐谱边界 | 600 s / 32 轨 / 50000 音符 / 128 复音 / 2400 拍 / pitch 0..127 浮点 / 鼓类别 / ID 规则 | 与 `score-format.md` 一致 |
| 7 | 和声常量 | 7 调式音阶、10 种 SHAPES、10 个 SUFFIX、全部评分系数、阈值 0.85/0.12/0.3/1.4/1.25/0.14/1.1/0.4/0.45/1.4/0.16/0.07、转移分 0.18/-0.08/0.035/0.12/0.2/0.35/-0.15、voicing 45/33..48/17/56/0.12/2、ceiling `min(71, minMelody-3)`、力度 0.53/0.46/0.4、时值系数 0.9/0.86 | 黄金用例数值相等 |
| 8 | 和声错误文本 | §1.6.1 全部 30 条（含 `harmonize-tool.mjs` 4 条） | 字符串相等 |
| 9 | 旋律草稿模型 | 512/256/64 KiB/30..300/五档时值/`(0,1]` velocity/2 位 bpm/3 位 velocity/80 字标题 | 校验结果一致 |
| 10 | 和弦白名单 | 12 根音 × 5 性质 = 60 符号；解析正则与 8 字符上限；`48 + pc + interval` | `CHORD_SYMBOLS` 集合相等 |
| 11 | 协作协议 | plan 的 6 条交叉校验与消息、2–3/1–32 限制、sha256 canonical 幂等键、合并顺序、写前意图 | run_id / draft_id / commitKey 一致 |
| 12 | 交付语义 | `queued/running` 不算完成；`listening = not_evaluated`；`review_status = needs_review`；不自动播放 | 字段与文案 |

### 10.2 可以丢弃的 DSH 专用胶水

| DSH 构造 | 位置 | Rust 替代 |
| --- | --- | --- |
| `z.object` / `.volatile()`（Schemastery） | `index.mjs:22-35` | `clap` + `serde` 配置结构；`composition_mode` 变更时重建注册表 |
| `defineTool` / `ctx.tools.register` | `index.mjs:267-304` | 自己的 `ToolSpec` 结构 + `serde_json::Value` 入参；MCP/CLI 前端各自适配 |
| `ctx.systemPrompt.section({order:2700})` | `index.mjs:345-350` | 直接把 `core.md` 拼到系统提示；`order` 只对 DSH 有意义 |
| `ctx.get("skills")` / `skills.register` / `resourceBase` | `index.mjs:340-365` | 技能即“按需读取的 md 文件”，用文件路径表实现 |
| `ctx.inject(["connection"])` + `connection.fetch.register` | `index.mjs:377-386` | 本地 HTTP（axum）或 Tauri command；`MELODY_ROUTE` 可保留为兼容路径 |
| `ctx.inject(["storageDomain"])` + `domain.table()` | `index.mjs:388-395` | `sled` / `rusqlite` / 目录 JSON（与 `store.mjs` 同构） |
| `loader/volatile-update` + `ctx.fiber.restart()` | `index.mjs:322-324` | 配置热更新时重建 `AppState`（工具集与提示词一起换） |
| `exec.agent.id`（协作 owner） | `collaboration.mjs:268,393,413` | 传入 `owner_id: String`；单机模式可用固定值 `"local"` |
| `exec.signal`（取消） | 全部工具 | `tokio_util::sync::CancellationToken` |
| `client.js`（React 槽位 / i18n / WebAudio） | `client.js` | 独立前端工程；只有 `MELODY_ROUTE` 契约与 60 和弦表需要保留 |
| `package.json` 的 `dsh.bundle` / `dsh.client` | `package.json` | 删除；改为普通二进制或 cdylib |
| `locale/*.json` 的 `meta` | `locale/` | 仅插件市场卡片用；Rust 侧可丢弃 |
| `sync-from-dsh.mjs` / `probe.mjs` | 包装层 | 删除（或改成 `mc2-selftest` 子命令） |
| MCP 的 `instructions` 字符串 | `server.mjs:232-254` | 若 Rust 直接暴露 MCP，则保留；若内嵌为库，用 `core.md` 即可 |

### 10.3 建议的 crate 划分

```text
mc2-core/        Score / Track / Note 数据模型（serde），资源上限常量，ID 规则，时间换算
mc2-harmony/     harmony.rs（候选/评分/DP/voicing/织体）
                 rhythm.rs（anchorWindows / onsetWindows / melodyAttacks）
                 repair.rs（repairShortHighNotes）
mc2-melody/      draft.rs（normalize / summarize / MIDI 名）
                 chords.rs（60 和弦白名单 / parseChord / chordMidiNotes）
mc2-collab/      plan.rs（计划 schema + 交叉校验）
                 digest.rs（JS 兼容 canonical + sha256 幂等键）
                 merge.rs（选稿合并、header 白名单）
                 store.rs（runs/drafts/commits 表）
mc2-host/        bridge.rs（子进程 + 行协议 + 超时 + 库锁重试）
mc2-prompt/      include_str!("../prompts/core.md") 等（编译期嵌入，保证逐字）
mc2-tools/       19 个 ToolSpec + 参数结构 + 统一错误
mc2-mcp/         （可选）rmcp 或手写 JSON-RPC
mc2-desktop/     （可选）Tauri/axum 暴露 melody 路由
```

### 10.4 JS → Rust 映射表

| JS | Rust | 注意 |
| --- | --- | --- |
| `Map` / `Set` 插入序 | `IndexMap` / `Vec` | 顺序影响 `used` ID、`sourceStarts`、草稿排序 |
| `Array.prototype.toSorted` | `sort_by`（stable） | JS `toSorted` 稳定；排序键 `start` 升序 + `pitch` 降序 |
| `Number(n.toFixed(5))` | 自定义 `round5` | `toFixed` 是“二进制近似 + 十进制舍入”，与 `(x*1e5).round()/1e5` 在边界值上可能差 1 ulp |
| `Math.round(v*1000)/1000` | `(v*1000.0).round()/1000.0` | JS `Math.round(-0.5) = -0`（向 +∞ 舍入），Rust `round()` 远离 0；本域值均 > 0，风险低 |
| `JSON.stringify` | `serde_json` | 浮点：JS 对整数值输出 `120`，`serde_json` 对 `f64` 输出 `120.0`；见 §10.5 |
| `String.prototype.localeCompare` | `str::cmp` | 仅用于 sha256 十六进制 `draft_id` 排序，ASCII 下等价 |
| `Boolean(x)` 存在性判断 | `Option::is_some()` | `music_harmonize` 的 XOR 校验 |
| `??` | `unwrap_or` / `or` | `previousBass ?? 40`、`velocity ?? 0.65` |
| `structuredClone` | `Clone` | 深拷贝；Rust 的 `#[derive(Clone)]` 要确保无 `Rc` 共享 |
| `createHash("sha256")` | `sha2` | 十六进制小写 |
| `realpath` + 小写 | `dunce::canonicalize` + `to_lowercase` | Windows 盘符/大小写 |
| `spawn` + `readline` | `tokio::process` + `BufReader::lines` | 行缓冲、UTF-8 严格解码 |

### 10.5 JSON 序列化兼容（影响幂等键）

`canonical()` 用 `JSON.stringify` 序列化每个值，`digest()` 再 sha256。若 Rust 需要**读取 JS 版本已写入的 `runs`/`drafts`/`commits`**（跨版本续作），必须复刻 JS 的数字格式化：

| 值 | JS `JSON.stringify` | `serde_json`（f64） |
| --- | --- | --- |
| `120` | `120` | `120.0` |
| `0.5` | `0.5` | `0.5` |
| `1e21` | `1e+21` | `1e21` |

建议：反序列化计划时把整数值存为 `i64`（`serde_json::Value::Number` 的 `as_i64` 优先），或实现一个“整数值输出不带 `.0`”的序列化器。若 Rust 从零开始、不要求与旧库互通，可忽略此项（内部自洽即可）。

### 10.6 浮点与“精确起音”约束

- `sourceStarts` 是 `Map<number, number>`：**浮点键的精确相等**。Rust 用 `Vec<(f64,f64)>` + 线性查找（约 5 万条上限，O(n²) 不可接受）时，建议用 `HashMap<u64, f64>`（`f64::to_bits`）或按 `(start*1e6).round() as i64` 建索引，但**必须保证**写入与查找使用同一变换。
- `add()` 找不到精确起音即抛 `伴奏触发必须锚定真实旋律起音`；这是算法正确性的断言，不是可忽略的边界。
- 建议在 Rust 侧维护 `BTreeMap<OrderedF64, f64>`（`start` → 原始 `start`），并用 `-0.0` 归一化。

### 10.7 黄金用例与逐步验证

建议按以下顺序做等价性验证（每步都与 Node 版逐字段对比）：

1. **纯函数层**：`estimateKey`、`makeCandidates`、`accent`、`evaluate`、`transitions`、`voicings`、`bestVoicing` —— 用固定输入直接比对数值（容差 `1e-9`）。
2. **窗口层**：`anchorWindows` / `onsetWindows` / `selectWindows` / `melodyAttacks` —— 比对窗口边界、`anchorNoteId`、`targetStart`。
3. **整曲**：3–5 个 fixture（4/4 大调、3/4 小调、dorian、absolute 时基、带长休止、带极短高音），比对 `score.tracks` 全部事件与 `analysis`（除 `sources` 外逐字段）。
4. **草稿**：`normalizeMelodyDraft` 的 12 条错误路径 + 正常路径 + 旧 `chords` 迁移。
5. **协作**：同一 plan 两次 → 同 `run_id`；同一 track 两次 → 同 `draft_id`；同 `command_id` 重放 → 恢复；不同选稿同 `command_id` → 报错。
6. **协议**：伪造一个按行响应的 mock 主机，验证超时、`library_busy` 重试、首帧协议错误、32 MiB/16 MiB 限制。

### 10.8 已知陷阱清单

1. `bounded(beats_per_bar, 4, 2, 7)` 先于 `{2,3,4,6}` 集合校验——`5` 会先通过范围再被集合拒绝，错误文本是后者。
2. `chord_span_bars` 的 fallback 是 `2`，但只在“已定义”分支使用；`undefined` 时是 `null`，**不是** 2。
3. `evaluate` 的 velocity 缺省是 **0.65**（不是草稿里的 0.8）。
4. `selectWindows` 的 `fit()` 对**所有候选**取最大分，不是取当前最优路径分。
5. `choosePath` 的回溯是“分段”的：`parent === -1` 处断链并重新从该位置取 argmax；不要写成标准全局回溯。
6. `confidence` 的 margin 可能为负（DP 选中的和弦可能不是该窗 emission 最高分），最终被 clamp 到 `0.05`。
7. 四音和弦的 `tones[1]` 是三音、`tones[3]` 是七音；`sus2` 的“third”是 `root+2`，`sus4` 是 `root+5`。
8. `bestVoicing` 的声部对齐用 `previous[min(i, len-1)]`，声部数变化时会重复对齐最后一个声部。
9. `add()` 的时值先 `min(length, duration-start)` 再 `/factor` 再 `round(5)`，最后再 `min(source.duration - outputStart)`；顺序不可交换。
10. 事件 ID 冲突时追加 `"x"`（可能多个），不是数字自增。
11. `score.tracks` 里旧的 `mc2_harmony`/`mc2_bass` 被**过滤后追加**，位置总在末尾；其他轨顺序不变。
12. `score.bpm` 被归一化 bpm 覆盖；`origin === "audio_transcription"` 时强制 `review_status = "needs_review"`。
13. `upper` 与 `repair` 都改 `track.events`，因此返回的 `score` 里旋律轨可能已被缩编/延长——这是设计行为（“只在本次输出副本”）。
14. 和声算法要求 `pitch` 为**整数**，与 v3 允许浮点不冲突但更严；不要放宽。
15. `canonical()` 丢弃 `undefined` 值、数组内 `undefined` → `"null"`、对象键排序；与 `serde_json::to_string` 默认行为不同。
16. `commitKey = sha256(`${project_id}_${command_id}`)` 是**字符串拼接**，不是 canonical 对象。
17. 草稿 `read()` 对损坏文件返回 `null`（视为无草稿），不抛错；`save()` 才抛 `MelodyDraftError`。
18. 旋律草稿的 `start` **永远由服务端按 duration 累加**；客户端传的 `start` 会被忽略。
19. MCP 版与插件版的空草稿提示文案不同（§8.5）。
20. 主机协议没有事件推送；除首帧外只认带 `id` 的响应，未知 id 静默丢弃。
21. 启动阶段的 `library_busy` 重试上限是 **9 次尝试 / 8 次等待**，其他错误一律不重试。
22. 请求超时会主动 `stdin.end()` 并让整个会话失败——不是单请求失败。

### 10.9 建议实施顺序

| 阶段 | 内容 | 验收 |
| --- | --- | --- |
| P0 | `mc2-core` + `mc2-prompt`（提示词/技能嵌入）+ `mc2-melody` | 草稿校验与摘要 100% 对齐；提示词字节相等 |
| P1 | `mc2-harmony`（含 rhythm/repair） | 3 个 fixture 的 `analysis` 逐字段相等 |
| P2 | `mc2-host`（bridge + 超时 + 库锁） | mock 主机协议测试通过；真实主机可跑通 status/schema/render |
| P3 | `mc2-tools`（19 个工具）+ `mc2-collab` | 工具 schema diff 为空；协作幂等用例通过 |
| P4 | `mc2-mcp` 或桌面前端 | 端到端：写谱 → 保存 → 渲染 → 导出 |

---

## 附录 A：数值常量总表

| 常量 | 值 | 出处 |
| --- | --- | --- |
| 和声算法版本 | `1.2.0` | `harmony.mjs:8` |
| 调式数 | 7 | `MODES` |
| 和弦性质数 | 10（实际候选 9 种） | `SHAPES` |
| 估计调性候选 | 84 | 12 × 7 |
| 调性置信度 | `clamp((best-second)*4, 0, 0.85)` | `estimateKey` |
| 重音阈值 | 0.12 | `accent` |
| 重音权重 | 2 / 1.6 / 1.2 / 0.75 | `accent` |
| 持续音权重 | 1.35 | `evaluate` |
| 力度权重 | `0.8 + 0.2*v`，缺省 v=0.65 | `evaluate` |
| 支持分系数 | 5 | `evaluate` |
| 冲突分系数 | 0.4 | `evaluate` |
| 经过/邻音惩罚 | 0.12 | `evaluate` |
| 未解释惩罚 | 1.25 | `evaluate` |
| 七音缺失惩罚 | 1.1；存在 0.14 | `evaluate` |
| 三音缺失惩罚 | 0.4 | `evaluate` |
| 挂留音缺失惩罚 | 1.4；存在 0.45 | `evaluate` |
| 变化音惩罚 | 0.16 | `evaluate` |
| 主音根音加成 | 0.07 | `evaluate` |
| 转移基础分 | -0.08 | `transitions` |
| 同名和弦 | 0.18 | `transitions` |
| 共同音 | 0.035 / 个 | `transitions` |
| T→PD | 0.12 | `transitions` |
| PD→D | 0.2 | `transitions` |
| D→主 | 0.35 | `transitions` |
| D→PD | -0.15 | `transitions` |
| modal→主 | 0.12 | `transitions` |
| auto 细分阈值 | 0.85 | `selectWindows` |
| 近邻阈值 | 0.3 | `nonChordKind` |
| 经过/邻音最大音程 | 2 半音 | `nonChordKind` |
| 经过/邻音最大时值 | 1 拍 | `nonChordKind` |
| 经过/邻音最大重音 | `< 1.4` | `nonChordKind` |
| 置信度 | `clamp(0.45 + margin*0.16, 0.05, 0.95)` | `choosePath` |
| 候选替代数 | 3 | `choosePath` |
| voicing 根音下界 | 45 | `voicings` |
| voicing 最大跨度 | 17 半音 | `voicings` |
| 低音区间 | 33..48 | `bestVoicing` |
| 低音与中区间隔 | ≥ 5 半音 | `bestVoicing` |
| voicing 重心 | 56 | `bestVoicing` |
| 重心系数 | 0.12 | `bestVoicing` |
| 大跳阈值/惩罚 | > 7 半音，额外 × 0.5 | `bestVoicing` |
| 平行五八惩罚 | 2 | `bestVoicing` |
| 和声上限 | `min(71, 最低旋律音 - 3)` | 主循环 |
| 伴奏步长 | `min(2, bpb/2)` | 主循环 |
| 低音力度 | 0.53 | 主循环 |
| 和弦首/后续力度 | 0.46 / 0.4 | 主循环 |
| sustain 时值系数 | 0.9 | 主循环 |
| pulse 时值系数 | 0.86 | 主循环 |
| 和声轨参数 | `gain 0.44`、`pan -0.08` | 轨道模板 |
| 低音轨参数 | `gain 0.46`、`pan 0` | 轨道模板 |
| 钢琴音色 | `gm_acoustic_grand_piano` | 轨道模板 |
| 锚点上限 | 1200 | `anchorWindows` |
| 吸附容差 | `min(1, span/4)` | `onsetWindows` |
| 长休止阈值 | `min(2, span/2)` | `onsetWindows` |
| pulse 吸附容差 | `step*0.45` | `melodyAttacks` |
| 极短高音阈值 | `min(0.12s, 四分拍s*0.25)` | `repairShortHighNotes` |
| 极短高音音高 | ≥ 84 | `repairShortHighNotes` |
| 邻居半径 | 6 | `repairShortHighNotes` |
| 邻居时长上限 | `beatSeconds*2` | `repairShortHighNotes` |
| 尾端保护系数 | 0.96 | `repairShortHighNotes` |
| 草稿事件上限 | 512 | `MELODY_LIMITS` |
| 草稿总拍上限 | 256 | `MELODY_LIMITS` |
| 草稿 body 上限 | 65536 B | `MELODY_LIMITS` |
| 草稿 BPM | 30..300，默认 90 | `melody-draft.mjs` |
| 草稿拍号 | 2/3/4/6，默认 4 | `melody-draft.mjs` |
| 草稿标题 | ≤ 80 字，默认「旋律输入」 | `melody-draft.mjs` |
| 草稿时值 | 0.25 / 0.5 / 1 / 2 / 4 | `MELODY_DURATIONS` |
| 草稿默认力度 | 0.8 | `normalizeMelodyDraft` |
| 和弦符号长度 | ≤ 8 | `parseChord` |
| 和弦数 | 60（12×5） | `CHORD_SYMBOLS` |
| 和弦试听基音 | 48（C3） | `chordMidiNotes` |
| 协作每组轨数 | 2..3 | `planGroupSchema` |
| 协作计划轨数 | 1..32 | `planSchema` |
| 协作选稿数 | 1..32 | `commitSchema` |
| command_id 上限 | 100 | `commitSchema` |
| 分页 limit | 1..50，默认 20 | `arrangementSchema` |
| 主机超时 | 60 s / 关停 15 s / 强杀 5 s | `HostConnection` |
| 占锁重试 | 9 次尝试，500 ms 间隔 | `launchWithRetry` |
| 行/请求上限 | 32 MiB / 16 MiB | `HostConnection` |
| MCP 空闲释放 | 300000 ms | `server.mjs` |
| MCP 探针超时 | 120000 ms | `probe.mjs` |
| 乐谱上限 | 600 s / 32 轨 / 50000 音符 / 128 复音 / 2400 拍 | `score-format.md` |

## 附录 B：错误文本索引（按模块）

| 模块 | 条数 | 位置 |
| --- | --- | --- |
| `harmony.mjs` | 26 | §1.6.1 |
| `melody-draft.mjs` | 13 行 / 14 条（含和弦 2 条） | §1.6.2 |
| `collaboration.mjs` | 14 条工具 + 6 条 zod 交叉校验 | §1.6.3 |
| `bridge-client.mjs` | 14 | §1.6.4 |
| `melody-draft.mjs` HTTP | 8 个 code | §1.6.5 |
| `harmonize-tool.mjs` | 4 | §1.6.1（前 4 条） |
| `guide-tool.mjs` | 1（TypeError） | §1.3.4 |
| `index.mjs` | 1（空草稿 hint，非错误） | §1.3.3 |
| `server.mjs` | 2（`未知工具`、`不支持的方法`）+ JSON-RPC 码 | §8.3 |

---

## 结语

本规格覆盖了插件的**全部可执行语义**：19 个工具的契约、2 份提示词全文、1 份技能正文 + 6 份参考、1 套确定性配和声算法（含全部权重与阈值）、旋律草稿模型与 60 和弦白名单、4 个协作工具的数据形状与幂等键、主机 stdio 协议与故障语义，以及 MCP 包装层的差异。

Rust 重实现时，**只要保证 §10.1 的 12 项结构不变**，即可在内部自由选择数据结构、并发模型与存储后端；§10.2 列出的 DSH 构造全部属于宿主胶水，可以安全丢弃或替换。






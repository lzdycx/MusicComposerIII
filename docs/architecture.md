# Music Composer III 架构

## 1. 总览

```
┌──────────────────────────── 浏览器（纯静态，file:// 或主机托管）────────────────────────────┐
│ 人工编曲：pianoroll / arrange / mixer / panels / commands  ── MC.store（tick, PPQ 480）       │
│ 编曲 Agent：js/agent.js  ── MC.agent  ── fetch /api/*（回环，CORS 允许 null/file://）         │
└───────────────────────────────────────┬─────────────────────────────────────────────────────┘
                                        │ JSON（工程快照 PUT、任务轮询、变更集预览 / 接受 / 拒绝）
┌───────────────────────────────────────▼─────────────────────────────────────────────────────┐
│ mc-host（axum，127.0.0.1:4317）                                                           │
│  静态界面  /api/*  /v1/tools（Bearer 令牌，外部 Agent）  mcp 子命令（JSON-RPC stdio）         │
└──┬───────────────┬───────────────┬────────────────┬───────────────┬───────────────┬─────────┘
   │               │               │                │               │               │
mc-agent        mc-store       mc-compose        mc-core        mc-render       mc-midi
19 个 music_*   项目 / 不可变   和声移植 / 调色板   乐理 / 模型 /   WAV 合成        SMF 导入导出
工具分派、任务   版本、设置、锁 / 节奏 / 旋律 /     校验 / 互转 /
大模型路由、     审计日志        润色 / 音轨编辑    变更集 / ZIP
提示词与技能
```

外部 Agent（DSH 插件、MCP 客户端、curl）与浏览器面板走**同一组工具**：面板用 `/api/agent/run` 启动任务，工具侧等价于 `music_agent_run`。

## 2. 从 Music Composer Ⅱ 继承的「内在结构」

1. **工具契约**：13 个 `music_*` 工具名、参数语义（`project_id` / `base_version_id` / `command_id` / `request_id`）、只读标记、OpenAI 风格 Schema 全部保留；新增 `music_compose` / `music_polish` / `music_edit_track` / `music_agent_run` / `music_agent_jobs`。
2. **提示词 DNA**：`prompts/core.md`（职责、工具入口、单位、版本规则、旋律身份、节奏可数、留白、最终说明）与 `prompts/subagent.md`（主控 → 组长 → 叶子 → 主控统一保存）。编译期 `include_str!` 进 `mc-agent::prompts`，同时被 DSH 插件读取。
3. **技能与指南**：`skills/music-composer/SKILL.md` + 6 份 references；`resources/composition/*.json`（10 风格 × 8 条规则、模块、细分、示例）由 `music_guide` 按需求挑选并附上引擎能力清单。
4. **乐谱 v3**：`musical` / `absolute` 时间、浮点音高、ID 规则、600 s / 32 轨 / 50000 音 / 128 复音、严格 Schema（`deny_unknown_fields`）。差异：鼓组是完整套鼓，`pitch` 可直接指定 GM 键位。
5. **版本模型**：每次保存产生不可变版本；`base_version_id` 不等于当前版本即 `VERSION_CONFLICT`；`command_id` 幂等；渲染 `request_id` 幂等。
6. **和声算法 1.2.0**：`mc-compose::harmony` 逐常量移植（accent 权重、Krumhansl 轮廓、84 个调性候选、10 种和弦性质、`evaluate` 系数、`transitions` 分值、Viterbi 分段回溯、anchor / onset 窗口、voicing 45..ceiling / 跨度 ≤ 17、sustain / pulse 织体、极短高音修复）。
7. **两种路由**：`bypass`（外部 Agent 直接调工具，或本地引擎）与 `llm`（内置路由器调用 OpenAI 兼容接口做工具循环）。

## 3. 数据契约

### 3.1 工程格式（浏览器 ⇄ 主机，`mc_core::model::Project`）

与 `MC.store` 完全一致：`{ name, bpm, timeSig:[n,d], key, scale, master, loop:{on,start,end}, tracks:[{ id, name, inst, color, vol, pan, rev, dly, mute, solo, clips:[{ id, name, start, len, notes:[{ id, p, s, l, v, m? }] }] }] }`。
主机 `normalize_project` 只夹取越界值、回退未知乐器、补全缺失字段；ID 有效则保留（前端是数字，主机以字符串保存）。

### 3.2 乐谱 v3（工具侧，`mc_core::model::Score`）

`{ schema_version:3, title, timebase, bpm, duration, seed, source_offset_seconds, origin, review_status, tracks:[{ id, name, synth?, instrument_id?, is_drum, gain, pan, mute, solo, events:[{ id, start, duration, pitch, velocity, pan?, drum? }] }] }`。
`project_to_score` / `score_to_project` / `score_track_to_track` 负责互转；鼓事件 `pitch` 为 35..81 且与 `drum` 类别一致时作为 GM 键位。

### 3.3 变更集（`mc_core::convert::ProjectChanges`）

```
{ meta?: {name?, bpm?, time_sig?, key?, scale?, loop?},
  remove_track_ids: [id], replace_tracks: [Track], add_tracks: [Track],
  update_track_meta: [Track] }
```
应用顺序：删除 → 替换（保留颜色）→ 元信息 → 新增（ID 冲突换号、颜色 / 名称去重）→ 工程元信息。Rust 的 `apply` 与浏览器 `MC.agent.applyChanges` 语义一致；`diff_projects(before, after)` 生成最小变更集。

### 3.4 任务（`mc_agent::jobs::Job`）

`{ job_id, kind: "agent" | "render", status: queued|running|succeeded|failed|cancelled, progress:[{time, level, message, step?}], result, error, meta }`。Agent 结果：`{ mode, summary, project_id, base_version_id, version_id, changes, project, project_name, note_count, track_count, report, llm_steps, llm_used, log }`。
接受 = `set_current(version_id)`；拒绝 = `set_current(base_version_id)`；版本历史完整保留。

## 4. 请求流程

**浏览器作曲（本地引擎）**
`面板 → POST /api/agent/run {mode:"compose", brief, options:{spec}, project_id, project:快照, use_llm:false}`
`→ resolve_baseline：把快照存为「编辑器快照」版本 → parse_brief 补齐 spec → compose → 整体替换变更集 → 保存「Agent 作曲」提案版本 → 任务结果`
`→ 面板预览变更 → 接受：applyChanges + S.commit('Agent 作曲') + POST .../accept → PUT /api/project 同步`

**大模型路由**
`Router::run：system prompt = core.md + 模式约束 → 循环 chat(/chat/completions, tools, tool_choice:auto) → tool_calls → 守卫 → dispatch → 压缩结果回填 → 直到无 tool_calls`。
守卫：`edit_track` 只允许 `music_put_track(id=目标)` / `music_polish(track_ids⊆目标)`，并拒绝会新增轨道的操作；越界保存后回滚到基线。

**渲染 / 导出**
`music_render` 在任务线程里 `mc_render::render_project` → 44.1 kHz 16 位 WAV；`music_export` 打包 ZIP（`mc_core::zip` 纯存储实现）。

## 4.4 音色与采样

`mc-core::timbres::Bank` 读本机安装的 `timbres/catalog.json`（375 个音色 / 1780 个 32 kHz MP3 采样），并叠加资料库 `timbres/catalog-user.json` 里的用户音色：

* 选样：`Timbre::select_sample(pitch)` 取最近音高（鼓固定按 60 就近、等距取低、跳过近静音采样）；
* 路径：`sample_path` 只允许音色库目录内，越界 / 缺失直接报错；`user/…` 前缀落在用户音色目录的 `user/` 子目录；
* 热加载：目录快照 `Loaded` 放在 `RwLock<Arc<Loaded>>` 里，`catalog()` 返回快照、`get()` 返回 `Arc<Timbre>`；导入 / 删除后 `reload_user()` 整体替换，旧快照保持一致；
* 全局注册：主机启动时 `timbres::install(bank)`，乐谱校验、工程⇄乐谱互转据此识别采样音色 ID；未安装时退回 15 个内置合成音色。

**音高覆盖图谱**（`mc-core::pitchmap`）：每个音色算出 128 个键位的实际发声方式——`one_shot`（打击单件，所有琴键同一声音）、`single`（只有一个根音采样，其它键位移调）、`sparse`（采样只覆盖部分音域，如 phonk 每八度 3 个）、`full`（全程覆盖）、`kit`（鼓组：不同琴键 = 不同鼓件）。目录 / 详情 / `music_timbres` 都带 `pitch_map { kind, label, note, keys[128], coverage, suggested, root }`；界面据此给琴键着色并显示提示，`music_put_track` 对超出建议范围的音符返回 `warnings`。

**导入音色**：`POST /api/timbres/import` → `mc-render::import::scan`（MP3 走 symphonia，WAV 走自带 RIFF 解析器；YIN CMNDF 估计根音；文件名带音名 `C4` / `A#2` / `p60` 的文件 ≥ 2 个时合成一个多采样音色，检测不到音高的按打击乐）→ 复制到 `<资料库>/timbres/user/` → 写 `catalog-user.json` → 热加载。`DELETE /api/timbres/{id}` 只删用户音色。

发声有两条路径，规则一致：

| | 界面（js/sampler.js） | 离线渲染（mc-render/sampler.rs） |
| --- | --- | --- |
| 解码 | Web Audio `decodeAudioData` | symphonia 0.5（`mp3` feature） |
| 变速 | `playbackRate = 2^((pitch − zone.pitch)/12)` | 线性插值重采样，ratio = 采样率/44100 × 2^(…) |
| sustain | `loopStart/loopEnd` = 25%–75% | 同区间 25 ms 交叉淡化循环 |
| 力度 | 增益包络 | 增益包络 |

主机把音色库同时暴露为 `/api/timbres`（分页 / 搜索 / 分库）、`/api/timbres/{id}`（采样明细与 URL）、`/timbres/<file>`（静态采样，限定目录内）与 `/api/timbres/import`（导入）。

## 4.5 桌面窗口与安装

* `music-composer-iii-app.exe`（`#![windows_subsystem = "windows"]`）：主线程 tao 事件循环 + wry/WebView2 打开 `http://127.0.0.1:<port>/`，后台线程跑 axum；关窗即退出。
* `music-composer-iii.exe`：同一套代码的控制台入口，`serve` 时不弹窗，适合脚本 / MCP / 远程调试。
* `mc-setup`：`--pack` 把程序目录（exe + web/ + timbres/）打成自定义容器追加到自身副本末尾（24 字节页脚：魔数 + 偏移 + 长度）；运行时解压到 `%LOCALAPPDATA%\Programs\MusicComposerIII`、建开始菜单 / 桌面快捷方式、写 `HKCU\…\Uninstall\MusicComposerIII`，默认启动窗口版；`--uninstall` 反向清理（保留作品资料库）。

## 4.6 大模型：目录、档案与协议

模型目录来自 DSH 同一份 pi-ai 数据（`scripts/build-models.mjs` → `resources/models/catalog.json`，
40 个 provider / 1500+ 对话模型），运行期再叠加 `~/.dsh/profiles/*/cordis.patch.yml` 里的自定义
provider（baseURL / api / apiKeyEnv / 模型清单）。目录只负责「能连什么」，**配置归 MC3 自己**：

* 档案 `llm.profiles[]`：`{id, name, provider, api, endpoint, model, api_key}`，存资料库 `settings.json`；
* 首次启动：为「已有 Key 的 provider」各建一条档案（每 provider 取第一个可用模型），
  默认选中 DSH 的 `agent-default-model`；已有手填配置则原样存为「当前配置」档案；
* 切换：`POST /api/llm/active`（或面板上的模型按钮 / `models use`），把档案字段复制成当前选择；
* Key 解析：档案里的 Key → provider 鉴权环境变量 → DSH `.credentials.yaml` 的 `refs`。

协议适配在 `mc-agent/src/llm/wire.rs`，循环内部统一 OpenAI 消息形状，四套翻译：

| 接口 | 端点 | 工具调用形态 | 备注 |
| --- | --- | --- | --- |
| `openai-completions` | `{base}/chat/completions` | `tool_calls[].function` | 默认；DeepSeek / 大多数网关 |
| `openai-responses` | `{base}/responses` | `output[].type=function_call` | OpenAI 新接口、AIA |
| `anthropic-messages` | `{base}/v1/messages` | `content[].type=tool_use` | `x-api-key` + `anthropic-version`，tool_result 合进 user 消息 |
| `google-generative-ai` | `{base}/models/{m}:generateContent` | `parts[].functionCall` | functionResponse 需要函数名（按 call id 反查） |

额外身份头：`User-Agent: MusicComposerIII/<ver>`；OpenCode 网关注入 `x-opencode-session` /
`x-opencode-client`；NVIDIA NIM 注入 `X-BILLING-INVOKE-ORIGIN`。bedrock / vertex / mistral / codex
只展示不调用（选中会明确报「该接口暂不支持」）。

## 5. 安全与边界

- 主机只绑定 127.0.0.1；`/api/*`、`/v1/*`、`/health` 校验 `Host` 为回环，浏览器 `Origin` 只允许 null / 127.0.0.1 / localhost；`/v1/*` 必须 `Authorization: Bearer <gateway_token>`（令牌在 `settings.json`，`status` 子命令与面板设置对话框可见）。
- 工具只接受 JSON 数据；没有 shell / 脚本 / 任意路径类工具；渲染与导出不自动播放。
- 资料库单主机锁（`host.lock`，`File::try_lock`）；第二个主机启动报 `Locked`，`status` 子命令改为只读。

## 6. 可扩展点

- 新风格：`mc-compose/src/palette.rs::STYLES` 一条 `StyleProfile`（进行、鼓模板、织体、编制、结构、BPM、能量）。
- 新鼓模板 / 织体：`rhythm.rs` 的 DSL（`K:0,8,10 S:4,12 H:0-15/2!0.9`）与 `COMPING_STYLES` / `BASS_STYLES`。
- 新润色操作：`polish.rs::POLISH_OPS` + `apply_op` 一个分支；`edit.rs::parse_instruction` 加关键词即可被「指定音轨编辑」识别。
- 新工具：`mc-agent/src/tools.rs` 加规格 + `registry.rs::dispatch` 一个分支；HTTP `/api/tools/{name}`、`/v1/tools/{name}`、MCP、DSH 插件自动获得。

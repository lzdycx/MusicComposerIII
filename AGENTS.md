# Music Composer III — 本机安装的编曲工作站（Rust 主机 + WebView2 窗口）

成品是安装包：`scripts\package.ps1` 产出 `output\MusicComposerIII-Setup-<版本>.exe`；安装后从开始菜单启动
`music-composer-iii-app.exe`（WebView2 窗口，无控制台），主机在同一进程的后台线程里跑回环 HTTP。
`music-composer-iii.exe` 是带控制台的同源程序（`serve` / `status` / `mcp` / `demo`），给脚本与调试用。
界面仍是纯静态 HTML + CSS + 原生 JS（无构建步骤）；直接开 `index.html` 只能人工编曲，Agent 面板需要主机。

## 结构

```
index.html        页面骨架（菜单栏 / 走带栏 / 工作区[素材库 | 编排+编辑器 | 属性 | 编曲 Agent] / 状态栏）
css/base.css      主题变量（深色/浅色）、基础控件、滚动条
css/layout.css    整体布局网格、走带栏 LCD、编排区/钢琴卷帘网格
css/components.css 轨道头、素材库、混音通道、菜单、对话框、编曲 Agent 面板
js/icons.js       内联 SVG 图标（#i-xxx 精灵）
js/core.js        工具函数、事件总线 MC.bus、乐理、主题色表
js/instruments.js 15 个内置合成音色（无采样也能出声的兜底）+ MC.createVoice / MC.instInfo
js/timbres.js     MC.timbres：从主机加载采样音色库并注册进 MC.INST / MC.INST_CATS
js/sampler.js     MC.sampler：Web Audio 采样播放（MP3 解码缓存、变速移调、sustain 循环、包络）
js/store.js       数据模型（工程→轨道→片段→音符）、撤销/重做、自动保存
js/audio.js       音频引擎、走带调度器、录音、WAV 导出
js/demo.js        演示工程「雨后城市」
js/midi.js        标准 MIDI 文件导入/导出（浏览器侧）
js/widgets.js     toast/tooltip/菜单/对话框/滚动条/旋钮/推子/画布助手
js/pianoroll.js   钢琴卷帘（核心编辑器）
js/arrange.js     编排时间线
js/mixer.js       混音台
js/panels.js      素材库（乐器/和弦/节奏）+ 属性面板
js/commands.js    命令注册表、菜单内容、快捷键、键盘演奏
js/agent.js       MC.agent：编曲 Agent 面板 + 本地 Rust 主机连接层（工程同步、任务轮询、变更集应用、设置）
js/app.js         启动装配、走带栏、状态栏

crates/           Rust 工作区（主机与引擎，详见下）
resources/timbres/    音色库：catalog.json（375 个音色）+ 1780 个 32 kHz MP3 采样（均为 CC0 / CC BY 3.0 可再分发；不可再分发的语料不入库）（随安装包部署；用户导入的音色另存资料库 timbres/）
resources/models/     模型目录：catalog.json（40 个 provider / 1500+ 模型，scripts/build-models.mjs 生成）
resources/composition/ 风格规则、模块手册、细分风格与示例（music_guide 读取）
prompts/core.md       Agent 常驻提示词（编译期嵌入 mc-agent，也被 DSH 插件读取）
prompts/subagent.md   分层子智能体协作协议
skills/music-composer/ 技能 SKILL.md + references（score-format / harmony / composition / recovery / delivery / collaboration）
plugin/dsh-music-composer-iii/  DeepSeek Harness 插件（工具转发到主机 /v1 网关 + 提示词 + 技能）
assets/           应用图标：icon.ico（7 个尺寸）+ icon-64.rgba（窗口图标），由 scripts/make-icon.ps1 生成
scripts/          build / package / run / verify / verify-install / make-icon 系列
docs/             analysis/（对 Ⅱ 的技术规格）、architecture.md、screenshots/
```

### Rust 工作区（`crates/`）

| crate | 职责 |
| --- | --- |
| `mc-core` | 乐理表、工程格式（与 `MC.store` 一致）与乐谱 v3、校验 / 归一化、互转、变更集、ZIP、音色库目录（`timbres`，支持用户目录热加载）、音高覆盖图谱（`pitchmap`）、Markdown 渲染器（`markdown`）、模型目录与 DSH 导入（`models`） |
| `mc-agent` | 20 个 `music_*` 工具分派、任务、大模型路由（四种线上协议：openai-completions / openai-responses / anthropic-messages / google-generative-ai；工具循环 + 模式守卫） |
| `mc-store` | 资料库：项目 / 不可变版本（`base_version_id` 冲突、`command_id` 幂等）、设置、主机锁、审计日志 |
| `mc-compose` | 作曲引擎：Ⅱ 和声算法 1.2.0 移植、27 风格、节奏库、旋律 / 低音 / 伴奏 / 铺底 / 琶音、需求解析、润色 32 操作、音轨编辑指令解析 |
| `mc-render` | WAV 渲染：内置合成 + **采样器**（symphonia 解 MP3、自带 RIFF 解析器读 WAV，与界面同一套选样 / 变速 / 循环规则）；`import.rs` 导入音色的分析（探测时长 / 峰值、YIN 根音检测、文件名音名解析） |
| `mc-midi` | SMF 导入 / 导出（format 1，PPQ 480，鼓通道 9） |
| `mc-host` | axum：静态界面 / `/api/*` / `/v1/tools`（Bearer）/ `/timbres/*` 采样（`user/` 前缀落在用户目录）/ 渲染 / MIDI / 导出；`mcp` stdio；`window`（wry + tao + WebView2）；`about.rs` 维护「关于」正文（Markdown，`GET /api/about`）；`timbres.rs` 导入音色落盘。两个 bin：`music-composer-iii`（控制台）、`music-composer-iii-app`（无控制台窗口） |
| `mc-setup` | 自解压安装程序：`--pack` 打包、默认安装（解压 + 快捷方式 + 卸载登记 + 启动）、`--uninstall` |

## 构建与安装

```powershell
cargo build --release                 # 或 scripts\build.ps1（同时把界面复制到 target\release\web）
.\scripts\package.ps1                 # 产出自解压安装包 output\MusicComposerIII-Setup-0.1.14.exe
.\output\MusicComposerIII-Setup-0.1.14.exe --silent             # 静默安装到 %LOCALAPPDATA%\Programs\MusicComposerIII
.\output\MusicComposerIII-Setup-0.1.14.exe --uninstall --silent # 卸载
```

安装后的程序：

```powershell
$mc = "$env:LOCALAPPDATA\Programs\MusicComposerIII\music-composer-iii.exe"
& $mc serve        # 只跑主机（默认 http://127.0.0.1:4317），不弹窗口
& $mc status       # 主机 / 资料库 / 音色库 / 网关令牌（资料库被占用时给只读信息）
& $mc mcp          # MCP stdio（DSH / 其它 Agent）
& $mc demo --brief "一首爵士钢琴曲"
```

大模型：模型目录与 DSH 同源（`resources/models/catalog.json`，由 `scripts/build-models.mjs` 生成），
启动时叠加 `~/.dsh/profiles/*/cordis.patch.yml`；但**配置是 MC3 自己的**——模型档案存在资料库
`settings.json` 的 `llm.profiles`，首次启动自动为「已有 Key 的 provider」建档案并选中 DSH 默认模型。
Key 解析顺序：档案里的 Key → provider 的鉴权环境变量 → `~/.dsh/.credentials.yaml` 的 `refs`。
切换：面板右上角模型按钮，或 `models use` / `POST /api/llm/active`。未配置时三种模式全部由本地引擎完成。

资料库默认 `%APPDATA%\music-composer-iii\library`（`--library` 可改）；同一资料库同时只能有一个主机。
音色库默认取程序旁的 `timbres/`（安装包会放好），开发时退回仓库 `resources/timbres`，`--timbres` 可覆盖。

## 关键约定

- 启动是空状态：`S.bootBlank()` 给各模块一个合法空工程，`app.setProjectOpen(true)` 之后才显示编排区与钢琴卷帘；不要在启动时自动 `S.loadSaved()` / `MC.loadDemo()`。
- 工程的 id 必须稳定：`MC.store.normalize()` 只在 id 缺失时生成（`keepId`），`S.load` / `S.preview` 不再重排 track/clip/note id；实时预览（`project` 事件带 `live:true`）不回写主机，否则会生成「编辑器快照」把 Agent 刚写入的版本盖掉。
- 钢琴卷帘的琴键永远画完整黑白键（`drawKeys`）；鼓组轨道只在行尾补 GM 名称，采样打击音色（单件）所有键位都是同一个采样、同一个频率。`drawKeys` 还按音色的 `pitchMap.keys` 给键位着色（明显移调压暗、打击单件灰调、单采样标根音），工具栏旁 `#prPitchHint` 显示一句话提示。
- 编曲助手（`#agent`）：统一助手，面板只有模型行、工作区、会话记录和一个输入框（不再分作曲 / 润色 / 音轨三区，`mode=assistant`，模型自己选 `music_compose` / `music_polish` / `music_edit_track` 等工具）。会话记录只在贴着底部时自动跟随；「重置上下文」清空对话并调用 `POST /api/agent/reset`。
- 新建工程走 `MC.app.newProjectDialog()`：必须手动选择工作区（`POST /api/dialog/folder` 原生文件夹选择框 + `POST /api/workspace/prepare` 创建 / 规范化），工作区按 `mc3.workspace.<project_id>` 记忆，之后每次 Agent 请求都带 `workspace`。
- 工程存储：工程文件（`project.json` + 不可变版本）写在 `<工作区>/.mc3/projects/<id>/`，资料库 `%APPDATA%` 只留 `projects.index.json` 索引、设置、锁和审计；渲染 / 导出跟工程走 `<工作区>/.mc3/{renders,exports}`，资料库根目录的同名目录只服务旧工程并在启动时清理超过 1 小时的残留。Agent 的默认工作区优先取工程记录里的工作区，其次设置，最后 `<资料库>/workspace`。
- 打开 / 导出：`file.open` 接受 `.json`（工程直接载入；乐谱 v3 走 `POST /api/import/score`）与 `.mid/.midi`（`MC.midi.parseBytes`）；`MC.app.exportDialog()` 选文件夹后写 WAV（`/api/export/audio`，主机渲染）、MIDI（`/api/export/midi`）、MP3（`lamejs` 前端编码 + `/api/files/save`），都不写 AppData。
- 全局命名空间 `window.MC`，各模块以 IIFE 挂载（`MC.store`、`MC.ui`、`MC.transport`、`MC.timbres`、`MC.sampler`、`MC.agent` 等）。
- 音色 ID：内置合成音色用 15 个短 id（`piano` / `drums` …）；采样音色用音色库 id（`gm_acoustic_grand_piano`、`fnk_kick_tight` …）。查音色一律用 `MC.instInfo(id)`，不要直接 `MC.INST[id].xxx`（音色库未加载时会 undefined）。
- 采样音色：鼓件是单个乐器（`drums: true`），有音高音色按 `range` 演奏；`MC.createVoice` 自动分派到 `MC.sampler`。走带调度器创建 voice 后会立刻 `release(t1)`——解码未完成时不能取消（只记 `releasedAt`，解码完成后收尾），否则换音色后第一次播放整段没声；换音色时 `MC.sampler.warm()` 预解码。
- 音高覆盖图谱（`mc_core::pitchmap`，界面 `inst.pitchMap`）：每个音色 128 键的 `keys`（0 原生 / 1 轻微移调 / 2 明显移调 / 3 所有键同一声音 / 4 鼓组键位）+ `kind`（one_shot / single / sparse / full / kit / synth）+ 中文 `note`。目录、详情、`music_timbres` 都带 `pitch_map`；素材库角标用 `MC.timbres.pitchBadge()`，属性面板用 `.insp-hint`；`music_put_track` 越界返回 `warnings`（只提醒不报错）。改规则只改 Rust，前端只负责显示。
- 导入音色：`POST /api/timbres/import {path, is_drum?, root?, name?}` → `mc_render::import::scan`（文件名带音名且 ≥2 个 → 多采样；否则一文件一音色，检测不到根音按打击乐）→ 复制到 `<资料库>/timbres/user/` → `catalog-user.json` → `Bank::reload_user()` 热加载；`DELETE /api/timbres/{id}` 只能删用户音色。`Bank` 的目录快照在 `RwLock` 里，`catalog()` 返回 `Arc<Loaded>`，`get()` 返回 `Arc<Timbre>`；`INSTALLED` 存 `&'static Bank`，不要 clone。前端 `MC.timbres.reload()` 会先摘掉旧采样音色再按新目录重建。
- 时间单位：tick，`MC.PPQ = 480`。音符位置相对片段起点，片段位置为绝对 tick。乐谱 v3 用四分音符拍。
- 模块间通信用事件总线：`project`（拖动中传 `{transient:true}`）、`selection`、`ui`、`transport`、`seek`、`history`、`saved`、`theme`、`live`、`timbres`。
- 撤销模型：先改数据再 `S.commit(label)`；Agent 结果以变更集一次应用 = 一步撤销。
- 前端轨道 / 片段 / 音符 id 是会话内数字，主机返回字符串：比较 id 一律 `String(a) === String(b)`。
- 主机工具参数用 snake_case；前端工程 JSON 仍是 `timeSig` / `loop` 等 camelCase。
- 画布颜色集中在 `core.js` 的 `THEMES`；DOM 颜色在 CSS 变量。新面板样式追加在 `components.css` 末尾。
- Rust 侧：禁止 shell / 脚本类工具；乐谱是数据；渲染默认不自动播放；主机只接受回环 Host，`/v1/*` 需令牌；`/timbres/*` 只读音色库目录内的文件。
- Agent 内核：`mc-agent/src/harness.rs`。权限默认「不询问（全权限）」；工作区默认 `<资料库>/workspace`（`--workspace` / 设置 / `AgentRequest.workspace` 可改）。写操作工具由内核自动补 `save: true`，并丢掉模型抄来的 `base_version_id`（旧版本号会让整次写入 Conflict）；`music_*` 参数先经 `coerce.rs` 宽松化（数字字符串 / 音名 / 多余字段），模型漏写 save 也会落盘。编辑任务优先 `music_edit_track`（本地解析器能执行的指令就不给 music_harmonize / music_save_score 这类大工具，但 music_put_track 仍可用：模型可用 bars 分段重写）；流式参数被截断（`__raw`）两次即提前结束；模型一次都没写进工程时 runtime 用本地引擎兜底；步数与总时长都不设上限（只有用户点「停止」才会中断）；模型请求在独立线程里跑，`LlmClient::step_observed` 每 150ms 检查一次取消与无响应——**没有任何 socket 响应超时**（`wire.rs` 只保留 20s 连接超时），`timeout_secs` 只用于设置里的连通性测试；「无响应判定」= 流式请求连续 `stall_secs`（默认 300 秒）没有任何增量就报 `LLM_STALLED`（不重试）；还没等到第一个字节时放宽到 2 倍（模型在思考 / 网关在排队），回落到非流式后放宽到 3 倍且不少于 15 分钟；等待期间每 30 秒记一条「等待模型响应中…」心跳，面板上看得出任务还活着。嵌套任务：`music_edit_track(use_llm=true)` 在工具里用 `jobs::run_sync` 同步跑 Router 模型循环，内核在 `dispatch` 前 `jobs::set_current_job`，嵌套 Router 用 `Observer::of(job).with_parent(parent)` 盯住父任务——用户点「停止」时父子任务都在 0.2 秒内取消，不会把内核线程卡死在工具里（`scripts/verify-cancel.mjs` 覆盖这个场景）。输出上限用模型目录的 `maxTokens`（`wire.rs` 不再 `min(8192)`；未知时 OpenAI 兼容接口不传 `max_tokens`，Anthropic 必填退回 8192）。
- 思考强度：设置 `llm.reasoning_effort`（空 = provider 默认；none / low / medium / high，`wire::normalize_effort`），`wire::apply_reasoning` 按协议映射——openai-completions `reasoning_effort`、openai-responses `reasoning.effort`、anthropic `thinking.budget_tokens`（开启时去掉 temperature、抬高 max_tokens）、google `thinkingConfig.thinkingBudget`；网关回 400 时 `strip_reasoning` 后重试一次并按 api+base 记住（`reasoning_rejected`），档案可带 `reasoningEffort` 覆盖。面板模型菜单一键切换（`A.setEffort`），设置对话框里也能选。
- 流式显示：任务进度里 `step.type == "edit"` 的事件带 `project_id` / `version_id`；前端订阅 `/api/agent/jobs/{id}/stream`（SSE）后用 `S.preview(project)` 实时贴谱，面板顶部显示「实时预览」。
- 思考流：**四种协议都走流式**（`llm/wire.rs`：`stream_openai` / `stream_anthropic` / `stream_google` / `stream_responses`，统一用 `post_stream` + `read_sse`），网关忽略 `stream` 直接回 JSON 时按非流式解析；思考增量（reasoning_content / thinking_delta / thought / reasoning_text）打成 `step.type == "thinking_delta"`，正文是 `text_delta`；思考只显示累计字数（`思考 Nc`），正文流式阶段按纯文本显示，每轮结束的 `assistant` 事件带 Rust 渲染好的 `html`（`mc_core::markdown`，原始 HTML 一律转义），前端换成 Markdown 显示。
- 「关于 Music Composer III」的正文在 `crates/mc-host/src/about.rs` 用 Markdown 维护（版本号取 `CARGO_PKG_VERSION`），`GET /api/about` 渲染；`app.showAbout()` 在线时取主机内容，离线退回一句内置文案。功能有变化时改 Rust 侧，不要改前端。
- 采纳幂等：大模型模式下工具直接落盘，实时预览已经把最终工程贴进界面（`A.liveVersion` / `A.liveIds` 记下预览到的版本与轨道）。`A.accept` 在 `liveVersion == version_id` 时只 `S.commit` 记一步撤销、不重放变更集；`A.applyChanges` 对预览贴进来的 `add_tracks` 同 id 原位覆盖，不再换 id 追加（否则会出现两条一模一样的音轨）。主机侧 `music_compose(save, replace=false)` 对同 id 轨道也按 `replace_tracks` 处理。
- 工具容错：`music_put_track` 遇到 `start + duration 超出全曲 duration` 会自动扩展 duration（结果里 `duration_extended_to`），不要退回「报错让模型重试」。
- 长轨分段读写（`registry.rs`）：`music_projects(project_id, track_id)` 读单轨，事件数 > 220 时自动只返回开头 16 个整小节（`bars_returned` / `total_events` / `events_returned` / `truncated` / `next_bars`，hint 里写明怎么继续）；`bars=[起, 止]`（从 1 起、闭区间，`parse_bars` 也接受 `"17-32"`）只读这一段。`music_put_track(…, bars=[起, 止])` 分段替换：只换这一段里起音的事件，其余小节原样保留，沿用原轨的名称 / 音色 / 音量，新事件 id 一律重新生成，事件越界直接拒绝；结果带 `partial / bars / replaced_events / kept_events`。整谱读取（`project_view`）超过 300 个音符或 40 KB 时省略事件明细只给摘要。`compact_result` 的阈值放到字段 60 KB / 数组 600 条（单轨按段读取的结果必须完整到达模型——曾经的失败：134 小节的和弦轨被整个省略，模型只能「请用户提供 JSON」）；Router 在 edit_track 模式下模型只回文字没写工程时提醒一次（不能向用户索要数据、按 bars 分段读再写）。`beats_per_bar` = 分子 × 4 / 分母。
- 界面没有新手引导遮罩（已移除），不要重新加自动弹出的引导。

## 验证

```powershell
cargo test                                   # 151 个单元测试
node --test plugin/dsh-music-composer-iii/tests/bridge-client.test.mjs
node scripts/verify-api.mjs                  # 主机 API（音色库 / 三种 Agent 模式 / 渲染 / MIDI / 导出 / 网关）
node scripts/verify-timbres.mjs             # 音色库：目录 pitch_map / 导入与删除音色 / 热加载 / /api/about
node scripts/verify-mcp.mjs                  # MCP stdio
node scripts/verify-llm.mjs                  # 大模型路由（四协议 mock + 模型档案，无需真实 Key）
node scripts/verify-stream.mjs              # 事件流：SSE 推送模型步骤与乐谱编辑
node scripts/verify-cancel.mjs              # 嵌套模型编辑卡住时的「停止」传播、无响应判定、思考强度字段与 400 回退
$env:MC3_PLAYWRIGHT = "<playwright 的 node_modules 路径>"; node scripts/verify-ui.mjs   # Playwright 界面（含音色库与采样解码）
.\scripts\verify-install.ps1                 # 安装包端到端：静默安装 → 启动 → 健康检查 → 卸载
.\scripts\verify.ps1                         # 一把跑完（不含安装包）
```

- 前端语法检查：`for f in js/*.js; do node --check "$f"; done`
- 无头截图（浏览器直开，Agent 面板显示未连接）：
  `"C:\Program Files\Google\Chrome\Application\chrome.exe" --headless=new --window-size=1600,900 --screenshot=out.png --virtual-time-budget=4000 "http://127.0.0.1:4317/"`
- 桌面窗口截图：先启动 `music-composer-iii-app.exe`，再用 PowerShell 抓屏（`System.Drawing` + `CopyFromScreen`）；抓桌面图标前先 `(New-Object -ComObject Shell.Application).MinimizeAll()`，抓完 `UndoMinimizeAll()`。
- 图标：改 `scripts/make-icon.ps1` 后重新运行，再 `cargo build`（`crates/mc-host/build.rs` 用 windres 把 `assets/icon.ico` 编进两个 exe，窗口图标用 `assets/icon-64.rgba`）；快捷方式与卸载信息指向安装目录的 `icon.ico`。
- PowerShell 脚本必须带 UTF-8 BOM（本机按 ANSI 读无 BOM 的 .ps1，中文注释会截断语句）。
- 写大文件用编辑器工具，不要用 shell heredoc（本机环境容易截断）；PowerShell 里反引号 n 不是换行，多行替换请用编辑器工具。


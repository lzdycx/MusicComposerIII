# Music Composer III

本机安装的编曲工作站：**安装包 → 开始菜单 / 桌面快捷方式 → 原生桌面窗口**（WebView2），
写作、编曲、混音、Agent 作曲全部在本机完成，不上传任何工程。

- 人工编曲：钢琴卷帘 / 编排时间线 / 混音台 / 和弦与节奏素材库
- **全量音色库**：375 个采样音色（7 个可再分发的音色库，32 kHz MP3 多音高采样）+ 15 个内置合成音色；可自行导入 MP3 / WAV；每个音色标注音高覆盖（打击单件 / 单采样 / 稀疏采样 / 鼓组），钢琴卷帘与 Agent 都能看到
- **编曲 Agent**（Rust 主机内置）：统一助手，模型自选作曲 / 润色 / 编辑音轨工具，回复按 Markdown 渲染；可选接大模型，未配置时全部本地引擎
- 离线渲染 WAV、MIDI 导入导出、ZIP 交付包、带令牌的工具网关与 MCP

## 许可证

代码以 [MIT](LICENSE) 发布。内置采样音色库来自 **FluidR3 GM**（Frank Wen；经 [gleitz/midi-js-soundfonts](https://github.com/gleitz/midi-js-soundfonts) 渲染，CC BY 3.0）、**VSCO 2 CE** 与 **VCSL**（Versilian Studios，CC0）、**Frequency 303**（Allan Legemaate，CC0），以及本项目原创的 DSP 合成音色（CC0）；逐项署名见 `resources/timbres/ATTRIBUTION.md`。

## 安装

```powershell
# 1) 构建 + 打包（产出 output\MusicComposerIII-Setup-0.1.13.exe）
.\scripts\package.ps1

# 2) 安装（双击安装包也可以；静默安装用于批量部署）
.\output\MusicComposerIII-Setup-0.1.13.exe --silent

# 3) 从开始菜单「Music Composer III」启动，或：
& "$env:LOCALAPPDATA\Programs\MusicComposerIII\music-composer-iii-app.exe"
```

安装到 `%LOCALAPPDATA%\Programs\MusicComposerIII`（程序、界面、音色库），创建开始菜单与桌面快捷方式，
并在「设置 → 应用」登记卸载项。作品资料库在 `%APPDATA%\music-composer-iii\library`，卸载不会删除。

```powershell
# 卸载（也可以用「设置 → 应用」）
.\output\MusicComposerIII-Setup-0.1.13.exe --uninstall --silent
```

## 界面

![主界面](docs/screenshots/09-installed-app.png)

![桌面快捷方式](docs/screenshots/10-desktop-shortcut.png)

图标由 `scripts/make-icon.ps1` 生成（渐变圆角 + 白色八分音符，7 个尺寸 16–256），
编进两个 exe（windres 资源）并通过快捷方式 `icon.ico` 显示。

安装后的桌面窗口；左侧「乐器」页即全量音色库（搜索 375 个音色，按音色库分组）。

## 文件：打开与导出

- 打开（Ctrl+O）：`.json` 工程 / 乐谱 v3（工程 JSON 直接载入，乐谱交主机 `POST /api/import/score` 转换），
  以及 `.mid / .midi` 标准 MIDI（浏览器内解析成工程）。
- 导出（Ctrl+Shift+E，或 Agent 结果里的「导出…」）：先选文件夹再写文件——WAV 由主机渲染
  （`POST /api/export/audio`）、MIDI 由主机导出（`POST /api/export/midi`）、MP3 在界面用 lamejs 编码后经
  `POST /api/files/save` 写入；文件不会落到 `%APPDATA%`。

## 命令行

安装目录里同时有一个带控制台的 `music-composer-iii.exe`，给脚本 / 调试 / 无界面场景用：

```powershell
$mc = "$env:LOCALAPPDATA\Programs\MusicComposerIII\music-composer-iii.exe"
& $mc serve                     # 只在后台跑主机（默认 http://127.0.0.1:4317），不弹窗口
& $mc status                    # 主机 / 资料库 / 音色库 / 网关令牌
& $mc mcp                       # MCP stdio（DSH 等 Agent 接入）
& $mc demo --brief "一首爵士钢琴曲"   # 命令行作曲并保存到资料库
& $mc --help
```

外部 Agent 通过带令牌的 HTTP 网关调用同一组 19 个 `music_*` 工具：

```powershell
$token = (& $mc status | ConvertFrom-Json).settings.gateway_token
curl.exe -H "Authorization: Bearer $token" http://127.0.0.1:4317/v1/tools
```

DSH 插件在 `plugin/dsh-music-composer-iii`（工具转发 + 常驻提示词 + 技能），安装见其 README。

## 大模型：独立配置 + 一键切换

模型清单与 DSH（DeepSeek Harness）同源：`resources/models/catalog.json` 由 `scripts/build-models.mjs`
从 pi-ai 的 provider 数据生成（40 个 provider / 1500+ 个对话模型），启动时再叠加本机
`~/.dsh/profiles/*/cordis.patch.yml` 里的自定义 provider，合计 44 个 provider / 1629 个模型。

但**配置是 MC3 自己的**：模型档案存在资料库的 `settings.json` 里，与 DSH 解耦——DSH 只是「一键导入」的来源。

- **档案（profile）**：`provider + 模型 + 可选单独 Key + 可选接口地址`，可增删改；
  首次启动会自动为「已有 Key 的 provider」建好档案，并默认选中 DSH 的默认模型。
- **切换**：面板右上角的模型按钮点一下就能换（菜单里带 ● 标记），或用命令行 / API。
- **Key 复用**：优先用档案里填的 Key；没填就按 provider 的鉴权环境变量查找，
  再到 `~/.dsh/.credentials.yaml` 的 `refs` 里找——所以 DSH 里配过的 Key 不用重填。
- **接口**：支持 `openai-completions`、`openai-responses`、`anthropic-messages`、`google-generative-ai`
  四种线上协议（含 OpenCode 的 `x-opencode-session` 等网关要求）；bedrock / vertex / mistral 等只展示不调用。

```powershell
& $mc models                        # 列出档案与当前模型
& $mc models use opencode-go/deepseek-v4.1-flash   # 切换（不在档案里会自动建）
& $mc models init                   # 从本机 DSH 导入推荐档案
& $mc models add --llm-provider deepseek --llm-model deepseek-v4-pro --llm-key sk-…
& $mc models --json                 # 给脚本用
```

HTTP 侧：`GET /api/llm`、`POST /api/llm/active`、`POST /api/llm/profiles`、
`DELETE /api/llm/profiles/{id}`、`POST /api/llm/import-dsh`。

## Agent 内核（Rust 版 DSH）

`crates/mc-agent/src/harness.rs` 是按 DeepSeek Harness 的 turn / step 生命周期重写的 Agent 内核
（源码参考 `github.com/deepseek-ai/deepseek-harness`），统一助手（以及兼容的 compose / polish / edit_track 三种模式）都走它：

- **工作区**：新建工程时会弹出对话框让你手动选择工作区（也可以直接粘贴路径），目录按工程记住；
  之后每次 Agent 请求都会带上它。默认仍是 `<资料库>/workspace`，也可以 `POST /api/agent/run`
  的 `workspace` 字段指定。`workspace_list / workspace_read / workspace_write` 只能在该目录内读写，
  路径做规范化 + 前缀校验，`..` / 盘符 / 绝对路径一律拒绝。
- **工程文件跟工作区走**：工程（`project.json` + 不可变版本）写在 `<工作区>/.mc3/projects/<id>/`，
  渲染和导出在 `<工作区>/.mc3/{renders,exports}`；`%APPDATA%` 资料库只留 `projects.index.json`
  索引、设置、锁和审计日志。旧工程第一次带工作区保存时会自动迁移过去；资料库里超过 1 小时的
  渲染 / 导出残留会在下次启动时清理。
- **权限**：默认「不询问（全权限）」（等同 DSH 的 danger-full-access + approval never，不弹询问）；
  也支持「只改工作区」与「只读」。
- **必落盘**：`music_compose / music_polish / music_save_score / music_harmonize / music_edit_track`
  会被内核自动补 `save: true`——模型忘了写 save 也能保存；模型抄来的过期 `base_version_id` 会被丢掉，
  工具参数先经 `coerce.rs` 宽松化（数字字符串 / 音名 / 多余字段）；简单编辑优先走 `music_edit_track`
  （不需要模型复述整条轨），流式参数被截断两次就提前收尾；模型一次都没写进工程时，内核会用本地引擎
  兜底执行（结果里 `report.fallback = "local"`），所以不会再出现「模型没有保存任何修改」。
- **输出上限**：直接用模型目录里的 `maxTokens`（例如 deepseek-v4.1-flash 是 384000），不再统一压到
  8192；OpenAI 兼容接口在未知上限时不传 `max_tokens`，交给 provider 默认。只有 Anthropic 的
  `max_tokens` 是必填字段，未知时才退回 8192。
- **思考流**：openai-compatible 接口按 stream: true 拉取，思考过程只在面板里显示累计字数（单位 c），不展示思考正文；正文逐块显示。
- **事件流**：每一步都写进任务日志并通过 SSE（`GET /api/agent/jobs/{id}/stream`）推给界面，
  类型有 `assistant / tool_call / tool_result / edit`；`edit` 带最新版本号，界面收到就把乐谱
  贴上来（面板顶部显示「实时预览：模型已改动乐谱 N 次」），不用等任务结束。

```powershell
# 工作区与权限也可以在命令行给
& $mc serve --workspace D:\agent-work --permission bypass
# 模型档案：导入本机 DSH 的全部模型（105 条）
& $mc models init --all
```

## 音色库

`resources/timbres`（随安装包部署）来自 Music Composer Ⅱ 的资料库：

| 音色库 | 数量 | 说明 |
| --- | --- | --- |
| `gm` | 128 | FluidR3 GM 128 音色（部分已由实录替换采样） |
| `mc2` | 96 |  |
| `tx81z` | 54 |  |
| `tec` | 23 |  |
| `ms20` | 21 |  |
| `phk` | 16 |  |
| `fnk` | 15 |  |
| `vcsl` | 15 |  |
| `nat` | 7 |  |

- 每个音色带多条按音高的采样（共 1780 个采样文件）；鼓音色是单个鼓件（kick / snare / hat …），一个鼓轨可以只用一件，也可以按 GM 键位混用内置鼓组。
- **音高覆盖图谱**（`mc-core::pitchmap`）：每个音色算出 128 个键位的实际发声方式——`one_shot` 打击单件（所有琴键同一声音）、`single` 单采样（只有根音，其它键位移调、越远越失真）、`sparse` 稀疏采样（如 phonk 每八度 3 个采样，范围外明显失真）、`full` 全程覆盖、`kit` 鼓组。目录 / 详情 / `music_timbres` 都带 `pitch_map`（含中文 `note`），钢琴卷帘按键位着色，`music_put_track` 越界时返回 `warnings`。
- **导入自己的音色**：素材库「乐器」→「导入音色…」选一个装有 MP3 / WAV 的文件夹（或 `POST /api/timbres/import`）。主机用 YIN 检测根音，文件名带音名（`C4` / `A#2` / `p60`）的多个文件合成多采样音色，检测不到音高的按打击乐；采样复制到资料库 `timbres/user/`，`catalog-user.json` 热加载，Agent 也能选到。`DELETE /api/timbres/{id}` 删除。
- 界面播放：`js/sampler.js` 用 Web Audio 解码 MP3，按 2^((音高−采样音高)/12) 变速，`sustain` 织体在 25%–75% 区间循环。
- 离线渲染：`mc-render` 用 symphonia 解码 MP3，与界面同一套选样 / 变速 / 循环规则，所以导出的 WAV 用的就是你在界面里听到的音色。
- 未安装音色库时自动退回 15 个内置合成音色（`js/instruments.js`），界面不报错。

## 与 Music Composer Ⅱ 的对应

| Ⅱ | Ⅲ |
| --- | --- |
| Python 主机 + Electron 桌面 | Rust 工作区 + WebView2 桌面窗口 + 自解压安装包 |
| 13 个 `music_*` 工具、提示词、技能、v3 乐谱、版本模型 | 全部保留；新增 `music_compose` / `music_polish` / `music_edit_track` / `music_agent_run` / `music_agent_jobs` |
| `resources/timbres` 全量音色库 + 多音高采样 | 原样安装并接入界面播放与离线渲染 |
| 离线 MP3 渲染 + ZIP 交付 | 离线 WAV 渲染 + ZIP（score / project / changes / report / render.wav） |

## 源码结构

```
crates/mc-core       乐理、工程与乐谱 v3、校验、互转、变更集、ZIP、音色库目录
crates/mc-store      资料库：项目 / 不可变版本 / 设置 / 主机锁 / 审计日志
crates/mc-compose    作曲引擎：和声移植、27 风格、节奏、旋律、润色、音轨编辑
crates/mc-agent      19 个工具分派、任务、大模型路由、嵌入提示词与技能
crates/mc-render     WAV 渲染：内置合成 + 采样器（symphonia MP3 解码）
crates/mc-midi       SMF 导入导出
crates/mc-host       主机：HTTP / MCP / CLI / 桌面窗口（wry + tao + WebView2）
crates/mc-setup      安装程序：自解压、快捷方式、卸载登记
js/                  界面（原生 JS，无构建步骤）；新增 timbres.js / sampler.js / agent.js
scripts/             build / package / run / verify 系列脚本
plugin/              DeepSeek Harness 插件
docs/                architecture.md、analysis/（对 Ⅱ 的技术规格）、screenshots/
```

## 验证

```powershell
cargo test                                   # 146 个单元测试
node scripts/verify-api.mjs                  # 主机 API（含音色库、渲染、MIDI、导出、Agent 三种模式、网关鉴权）
node scripts/verify-timbres.mjs             # 音色库：音高图谱、导入 / 删除音色、热加载、「关于」
node scripts/verify-mcp.mjs                  # MCP stdio 行协议
node scripts/verify-llm.mjs                  # 大模型路由（自带 OpenAI 兼容 mock）
node scripts/verify-ui.mjs                   # Playwright 界面（含音色库、采样解码、无新手引导）
node scripts/verify-stream.mjs               # 事件流：SSE 推送模型步骤与乐谱编辑
.\scripts\verify-install.ps1                 # 安装包：静默安装 → 启动 → 健康检查 → 卸载
.\scripts\verify.ps1                         # 一把跑完（不含安装包）
```

## 已知限制

- 渲染是采样 + 简单混音（无母带处理）；听感验收仍需人工。
- 本仓库只包含许可允许再分发的音色库（CC0 / CC BY 3.0，署名见 `resources/timbres/ATTRIBUTION.md`）；不可再分发的语料不在仓库里。
- 首次播放某个音色会有一次解码延迟（之后走缓存）。
- 统一助手需要大模型；兼容的 compose / polish / edit_track 模式未配置时仍可由本地引擎完成。
- 大模型请求没有响应超时（长上下文下模型可能先思考几分钟）；只有设置里的连通性测试保留超时。「停止」会传播到工具里嵌套的模型任务（0.2 秒内生效）；流式请求连续 N 秒（设置「无响应判定」，默认 300 秒）没有任何输出才判定卡住。
- 思考强度可在面板模型菜单或设置里切换（默认 / 关闭 / 低 / 中 / 高），按接口协议映射；网关不认该字段时自动忽略重试。

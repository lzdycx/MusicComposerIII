# Music Composer III — 前端技术规格（MC3 Frontend Spec）

> **文档定位**：本文件是 Music Composer III 当前前端实现的完整技术蓝图，也是后续扩展（尤其是「编曲 Agent」侧栏 + 本地后端）的实施依据。
> **生成方式**：逐行阅读 `index.html`、`css/base.css`、`css/layout.css`、`css/components.css` 与 `js/` 下全部 14 个源文件后撰写；所有标识符（id、类名、函数名、字段名、命令 id）均按源码逐字抄录。
> **代码基线**：纯静态站点，无构建步骤、无外部依赖、无网络请求，支持 `file://` 直接打开。

---

## 目录

0. [速览与全局对象](#0-速览与全局对象)
1. [页面结构（index.html）](#1-页面结构indexhtml)
2. [数据模型（store.js）](#2-数据模型storejs)
3. [乐理与通用工具（core.js / icons.js）](#3-乐理与通用工具corejs--iconsjs)
4. [音频引擎（audio.js / instruments.js）](#4-音频引擎audiojs--instrumentsjs)
5. [钢琴卷帘（pianoroll.js）](#5-钢琴卷帘pianorolljs)
6. [编排区（arrange.js）](#6-编排区arrangejs)
7. [混音台 / 素材库 / 属性面板（mixer.js、panels.js）](#7-混音台--素材库--属性面板mixerjs-panelsjs)
8. [命令、快捷键、菜单、走带栏、状态栏、引导（commands.js、app.js）](#8-命令快捷键菜单走带栏状态栏引导commandsjs-appjs)
9. [MIDI 导入导出（midi.js）](#9-midi-导入导出midijs)
10. [现有缺口与 Agent 扩展蓝图](#10-现有缺口与-agent-扩展蓝图)
11. [文件写入约定与验证](#11-文件写入约定与验证)
- [附录 A：CSS 类名索引](#附录-acss-类名索引)
- [附录 B：命令 id 全表（66 条）](#附录-b命令-id-全表66-条)
- [附录 C：术语与易错点](#附录-c术语与易错点)

---

## 0. 速览与全局对象

### 0.1 文件与职责

| 路径 | 职责 |
|---|---|
| `index.html` | 页面骨架：菜单栏 / 走带栏 / 工作区 / 状态栏 + 浮层挂载点 |
| `css/base.css` | 主题变量（`data-theme="dark"` / `"light"`）、重置、基础控件、滚动条、动画 |
| `css/layout.css` | 整体布局网格（`.app`）、走带栏与 LCD、编排区 / 钢琴卷帘 / 混音台栅格、状态栏、窄屏适配 |
| `css/components.css` | 轨道头、素材库、属性面板、旋钮 / 推子 / 混音通道、菜单 / 弹出框、对话框、提示、新手引导 |
| `js/icons.js` | 内联 SVG 图标精灵（`#i-<name>`），`MC.icon` / `MC.iconEl` / `MC.iconCursor` |
| `js/core.js` | `MC.PPQ`、工具函数、事件总线 `MC.bus`、乐理、主题色表 `THEMES`、偏好 `MC.prefs` |
| `js/instruments.js` | 15 条乐器定义（13 种合成音色 + 2 套鼓组）、`MC.createVoice` 实时合成 |
| `js/store.js` | 数据模型（工程→轨道→片段→音符）、选择、撤销/重做、自动保存、载入规范化 |
| `js/audio.js` | `MC.audio` 主链/通道条、`MC.transport` 调度器、录音、WAV 导出 |
| `js/demo.js` | `MC.loadDemo()`：12 小节演示工程「雨后城市」 |
| `js/midi.js` | `MC.midi.export()` / `MC.midi.import()`（SMF 格式 1 / 解析 0、1） |
| `js/widgets.js` | `MC.ui`：toast / tooltip / menu / popover / modal / Scrollbar / knob / fader / fitCanvas / onResize |
| `js/pianoroll.js` | `MC.pianoroll`：琴键 + 网格 + 标尺 + 力度区 |
| `js/arrange.js` | `MC.arrange`：轨道头 + 片段时间线 |
| `js/mixer.js` | `MC.mixer`：通道条 + 主输出 + 电平轮询 |
| `js/panels.js` | `MC.panels`：素材库（乐器 / 和弦 / 节奏）+ 属性面板 |
| `js/commands.js` | `MC.commands`：命令注册表、菜单内容、快捷键、键盘演奏 |
| `js/app.js` | `MC.app`：启动装配、走带栏、状态栏、分栏、新手引导 |

### 0.2 全局对象清单（挂在 `window.MC`）

```
MC.PPQ                480
MC.bus                事件总线 { on, emit }
MC.store              S   数据/撤销/保存
MC.audio              A   音频引擎
MC.transport          T   走带
MC.pianoroll          PR  钢琴卷帘
MC.arrange            AR  编排区
MC.mixer              MX  混音台
MC.panels             PN  素材库 + 属性面板
MC.commands           CMD 命令/菜单
MC.ui                 ui  widgets
MC.app                app 启动/走带栏/状态栏/引导
MC.midi               导入导出
MC.loadDemo           演示工程
MC.theme              画布主题 { name, c, font, set() }
MC.prefs              本地偏好 { get, set }
MC.INSTRUMENTS / MC.INST / MC.DRUMS / MC.INST_CATS
MC.ICONS / MC.icon / MC.iconEl / MC.iconCursor
MC.NOTE_NAMES / MC.KEY_NAMES / MC.SCALES / MC.scaleById
MC.CHORDS / MC.SNAPS / MC.LENGTHS / MC.TIME_SIGS / MC.TRACK_COLORS
```

**注意**：源码中 **不存在** `MC.boot`。启动函数是 `app.js` IIFE 内部的私有函数 `boot()`（见 §1.9）。

---

## 1. 页面结构（index.html）

### 1.1 文档头与资源顺序

```html
<html lang="zh-CN" data-theme="dark">
<title>Music Composer III · 编曲工作站</title>
<link rel="stylesheet" href="css/base.css">      <!-- 1 -->
<link rel="stylesheet" href="css/layout.css">    <!-- 2 -->
<link rel="stylesheet" href="css/components.css"><!-- 3 -->
```

CSS **必须**按 `base → layout → components` 顺序加载：`base.css` 定义 CSS 变量与重置，`layout.css` 依赖这些变量构建栅格，`components.css` 依赖前两者定义组件外观。

`<head>` 内还有一段**防闪烁内联脚本**（在 CSS 之后、`<body>` 之前执行）：

```js
try {
  var p = JSON.parse(localStorage.getItem('mc3.prefs') || '{}');
  if (p.theme === 'light' || p.theme === 'dark') document.documentElement.dataset.theme = p.theme;
} catch (e) {}
```

它直接读写 `localStorage` 的 `mc3.prefs.theme`（此时 `MC.prefs` 尚未存在），目的是在首帧之前定好主题。

### 1.2 DOM 骨架总览

```
body
├── div.app#app
│   ├── header.menubar#menubar
│   │   ├── .brand  (.brand-logo > svg.ic > use#i-note | .brand-name "Music Composer <b>III</b>")
│   │   ├── nav.menus#menus            (7 × button.menu-btn[data-menu])
│   │   ├── .project-box               (input#projectName.project-name | span#saveState.save-state)
│   │   └── .menubar-right             (6 × button.icon-btn[data-cmd])
│   ├── div.transport#transport
│   │   ├── .tgroup                    (4 × button.tbtn[data-cmd])
│   │   ├── .tgroup                    (2 × button.tbtn.tbtn-toggle[data-cmd])
│   │   ├── div.lcd#lcd                (6 个 .lcd-cell + #btnTap + 2 × i.lcd-sep)
│   │   ├── span.flex1
│   │   └── .tgroup.master             (svg#i-volume | input#masterVol | #masterMeter | #masterDb)
│   ├── div.workspace#workspace
│   │   ├── aside.side-panel#browser          （左：素材库）
│   │   ├── main.center#center
│   │   │   ├── section.panel#arrange         （上：编排区）
│   │   │   ├── div.splitter#splitter         （5px 拖拽条）
│   │   │   └── section.panel#bottom          （下：编辑器）
│   │   │       ├── .panel-head#bottomHead    （tabs + pr-toolbar）
│   │   │       ├── div.pr-body#pianoroll
│   │   │       └── div.mixer#mixer [hidden]
│   │   └── aside.side-panel.right#inspector  （右：属性面板）
│   └── footer.statusbar#statusbar
└── div#overlay-root                          （菜单/对话框/toast/tooltip/引导 统一挂载点）
```

`js/icons.js` 会在 `document.body` 最前面 `insertBefore` 一个动态生成的 `<svg id="icon-sprite" aria-hidden="true">`，内含全部 `<symbol id="i-<name>">`。

### 1.3 全部元素 id 清单

| id | 标签 / 类 | 作用 |
|---|---|---|
| `app` | `div.app` | 全局栅格容器；`.playing` / `.recording` 状态类挂在这里 |
| `menubar` | `header.menubar` | 菜单栏 |
| `menus` | `nav.menus` | 主菜单按钮容器 |
| `projectName` | `input.project-name` | 工程名（`maxlength=40`） |
| `saveState` | `span.save-state` | 保存状态（`已自动保存` / `编辑中…` / `无法自动保存`） |
| `transport` | `div.transport` | 走带栏 |
| `lcd` | `div.lcd` | 硬件风格信息屏 |
| `lcdPos` | `span.lcd-val` | 小节·拍·分（`MC.fmtPos`） |
| `lcdTime` | `span.lcd-val.dim` | 时间（`MC.fmtTime`） |
| `bpmBox` | `div.lcd-cell.lcd-bpm` | BPM 拖动/双击/滚轮热区 |
| `lcdBpm` | `span.lcd-val` | BPM 数值文本 |
| `btnTap` | `button.lcd-tap` | TAP 敲击测速 |
| `selTimeSig` | `select.lcd-select` | 拍号（`MC.TIME_SIGS`） |
| `selKey` | `select.lcd-select` | 主音 0–11（`MC.KEY_NAMES`） |
| `selScale` | `select.lcd-select` | 音阶（`MC.SCALES`） |
| `masterVol` | `input[type=range]` | 主输出音量 0–1 step .01 |
| `masterMeter` | `div.master-meter` | 主输出电平条（内部 2 × `.mm-bar > i`） |
| `masterDb` | `span.master-db` | 主输出 dB 文本 |
| `workspace` | `div.workspace` | 三栏 flex 容器（无 grid-template-areas，见 §1.11） |
| `browser` | `aside.side-panel` | 左侧素材库（宽度 236px） |
| `browserTabs` | `div.seg` | 乐器 / 和弦 / 节奏 分段 |
| `browserBody` | `div.side-body` | 素材库内容容器（由 panels.js 填充） |
| `browserFoot` | `div.side-foot` | 素材库脚注 |
| `center` | `main.center` | 中部（编排 + 分栏 + 编辑器） |
| `arrange` | `section.panel` | 编排区面板（`.focused` 状态） |
| `arrSnap` | `select` | 片段吸附：`bar` / `beat` / `grid` / `off` |
| `arrZoomOut` `arrZoomIn` `arrZoomFit` | `button.icon-btn.sm` | 编排区缩放 |
| `arrBody` | `div.arr-body` | 编排区栅格（见 §1.11） |
| `arrCount` | `span.arr-count` | 轨道计数（“N 条”） |
| `arrHeadersWrap` | `div.arr-headers` | 轨道头视口 |
| `arrHeaders` | `div.arr-headers-in` | 轨道头内容（整体 `translateY` 滚动） |
| `arrRuler` | `canvas` | 编排标尺 |
| `arrGrid` | `canvas` | 编排网格 + 片段 |
| `arrVScroll` `arrHScroll` | `div.sb` | 自绘滚动条容器 |
| `arrPlayhead` | `div.playhead` | 编排播放头 |
| `splitter` | `div.splitter` | 上下分栏拖拽条 |
| `bottom` | `section.panel` | 编辑器面板（`.focused` 状态） |
| `bottomHead` | `div.panel-head` | 编辑器工具栏 |
| `bottomTabs` | `div.tabs` | 钢琴卷帘 / 混音台 |
| `prToolbar` | `div.pr-toolbar` | 钢琴卷帘工具条（混音台时 `display:none`） |
| `prSnap` | `select` | 卷帘吸附（`MC.SNAPS`） |
| `prLen` | `select` | 新音符长度（`MC.LENGTHS`，绑定 `S.ui.noteLen`） |
| `prChord` | `select` | 和弦画笔（`MC.CHORDS`，绑定 `S.ui.chord`） |
| `btnNoteTools` | `button.btn.sm` | 「处理」下拉（`CMD.noteToolsMenu`） |
| `prClipInfo` | `div.clip-info` | 当前轨道/片段摘要 |
| `prZoomGroup` | `div.zoom-group` | 卷帘缩放按钮组 |
| `pianoroll` | `div.pr-body` | 卷帘栅格（见 §1.11） |
| `prCorner` | `div.pr-corner` | 左上角调式标签（`MC.keyLabel`） |
| `prRuler` | `canvas` | 卷帘标尺 |
| `prKeys` | `canvas` | 琴键列 |
| `prGrid` | `canvas` | 音符网格 |
| `prEmpty` | `div.pr-empty` | 空态提示卡（`.pe-card`） |
| `prVScroll` `prHScroll` | `div.sb` | 卷帘滚动条 |
| `prVelVal` | `span.pvl-val` | 力度数值显示 |
| `prVel` | `canvas` | 力度区 |
| `prPlayhead` | `div.playhead` | 卷帘播放头 |
| `mixer` | `div.mixer` `[hidden]` | 混音台容器 |
| `inspector` | `aside.side-panel.right` | 属性面板（宽度 248px） |
| `inspectorBody` | `div.side-body` | 属性面板内容 |
| `statusbar` | `footer.statusbar` | 状态栏 |
| `stHint` | `span.st-hint` | 左侧提示（`app.setHint`） |
| `stCursor` | `span.st-item` | 光标位置（`app.setCursorInfo`） |
| `stSel` | `span.st-item` | 选择计数 |
| `stTyping` | `span.st-item.st-badge` `[hidden]` | “键盘演奏 开”徽标 |
| `stAudio` | `span.st-item` | 音频状态（`i.dot` + `span`） |
| `overlay-root` | `div` | 所有浮层挂载点（`position:fixed; inset:0; z-index:100; pointer-events:none`） |
| `icon-sprite` | `svg`（运行时生成） | 图标精灵 |

### 1.4 菜单栏（`.menubar`，高 `--h-menubar:36px`）

- `.brand`：`.brand-logo`（渐变圆角方块 + `#i-note`）、`.brand-name`（`Music Composer <b>III</b>`）。
- `nav#menus`，7 个按钮，`data-menu` 依次为：`file` 文件、`edit` 编辑、`view` 视图、`track` 轨道、`transport` 走带、`tools` 工具、`help` 帮助。菜单内容由 `MC.commands.buildMenus()` 在**每次打开时**生成（见 §8.3）。
- `.project-box`：`#projectName` + `#saveState`。
- `.menubar-right`，`data-cmd` 依次：`edit.undo`、`edit.redo`、`i.vsep`、`view.browser`、`view.inspector`、`view.theme`（内含 `.only-dark`→`#i-sun`、`.only-light`→`#i-moon`）、`help.shortcuts`。
- 全局派发：`document` 上的 `click` 监听器捕获任意 `[data-cmd]` 并调用 `MC.commands.run(dataset.cmd)`（app.js `boot()` 中注册）。

### 1.5 走带栏（`.transport`，高 `--h-transport:54px`）

| 区块 | 元素 | `data-cmd` / id | 行为 |
|---|---|---|---|
| `.tgroup` | `button.tbtn` | `transport.toStart` | 回到开头 |
| | `button.tbtn.tbtn-play` | `transport.toggle` | 播放/暂停（`.ic-play` / `.ic-pause` 由 `.app.playing` 切换） |
| | `button.tbtn` | `transport.stop` | 停止并回到本次播放起点 |
| | `button.tbtn.tbtn-rec` | `transport.record` | 录音（`.app.recording` 时脉冲动画） |
| `.tgroup` | `button.tbtn.tbtn-toggle` | `transport.loop` | 循环开关（`.on`） |
| | `button.tbtn.tbtn-toggle` | `transport.metronome` | 节拍器（`.on`） |
| `#lcd` | `#lcdPos` / `#lcdTime` / `#bpmBox`+`#lcdBpm` / `#btnTap` / `#selTimeSig` / `#selKey`+`#selScale` | — | 见下 |
| `.tgroup.master` | `#masterVol` `#masterMeter` `#masterDb` | — | 主输出 |

LCD 细节：
- `#lcdPos` 由 `app.js` 的 `frame()` 每帧写入 `MC.fmtPos(Math.floor(tick), S.project.timeSig)`（格式 `小节.拍.十六分`，均从 1 计）。
- `#lcdTime` 写 `MC.fmtTime(tick * 60 / (bpm * PPQ))`。
- `#bpmBox` 三种交互：垂直拖动（步长 1，Shift 时 0.1，范围 20–300）、双击替换为 `input[type=text]`、滚轮 ±1（均以 `S.commit('调整速度')` 结束；拖动中 `bus.emit('project',{transient:true})`）。
- `#btnTap`：保留 2400ms 内的点击，≥3 次后按平均间隔计算 `60000/avg`，`S.commit('敲击测速')`。
- `#selTimeSig`：`MC.TIME_SIGS`（`4/4 3/4 2/4 6/8 5/4 7/8 12/8 2/2`）→ `S.commit('修改拍号')`。
- `#selKey` / `#selScale` → `S.commit('修改调式')`。
- `#masterVol`：`input` 时写 `S.project.master` + transient 事件；`change` 时 `S.commit('调整主音量')`。
- `#masterMeter`：两个 `.mm-bar > i`，`frame()` 里用 `clipPath: inset(0 X% 0 0)` 表示电平。

### 1.6 工作区（`.workspace`）

三栏：`#browser`（236px，`flex:none`）、`#center`（`flex:1`）、`#inspector`（248px，`flex:none`），`gap:1px`，背景 `var(--line)` 形成分隔线。

**`#center`** 是 3 行 grid：`var(--arr-h, 40%)` / `5px` / `minmax(0,1fr)`。
- 拖拽 `#splitter` 调节 `--arr-h`（12%–75%），双击移除该属性恢复默认。
- `.center.max-bottom`（F7 / `view.maximize`）→ 单行，隐藏 `#arrange` 与 `.splitter`。

**`#arrange`**（`section.panel`）：`.panel-head` 内含 `.panel-title`、`data-cmd="track.add"`、`label.field > #arrSnap`、`.panel-hint`（提示文案）、`.zoom-group`（3 个缩放按钮）。

**`#bottom`**（`section.panel`）：`.panel-head#bottomHead` 内含
- `.tabs#bottomTabs`：`button.tab[data-tab="pianoroll"]`（`#i-piano`）、`button.tab[data-tab="mixer"]`（`#i-sliders`）；
- `.pr-toolbar#prToolbar`：`.tool-group`（`tool.select` `tool.draw` `tool.erase` `tool.slice` `tool.mute`）→ `i.vsep` → `#prSnap` / `#prLen` / `#prChord` → `i.vsep` → `view.scaleHL` `view.scaleLock` `view.ghost` `view.follow` → `i.vsep` → `button[data-cmd="note.quantize"]`、`#btnNoteTools`、`transport.typing`；
- `span.flex1`、`#prClipInfo`、`#prZoomGroup`（`view.zoomOut` / `view.zoomIn` / `view.zoomFit`）、`view.maximize`。

### 1.7 状态栏（`.statusbar`，高 `--h-status:24px`）

`#stHint`（左，`app.setHint`）→ `span.flex1` → `#stCursor`（`app.setCursorInfo`，内容形如 `3.1.1 · C4`）→ `#stSel`（`已选 N 个音符` / `已选 N 个片段`）→ `#stTyping`（徽标，`hidden` 取反于 `S.ui.typing`）→ `#stAudio`（`i.dot` + `span`：`音频待启动` / `点击任意处启用音频` / `音频就绪`，就绪时父元素加 `.st-on`）。

### 1.8 脚本装载顺序（`</body>` 前，顺序即依赖）

```html
<script src="js/icons.js"></script>       <!-- 1  MC.ICONS / iconEl / iconCursor，注入精灵 -->
<script src="js/core.js"></script>        <!-- 2  MC.PPQ / MC.bus / 乐理 / MC.theme / MC.prefs -->
<script src="js/instruments.js"></script> <!-- 3  MC.INSTRUMENTS / MC.INST / MC.DRUMS / MC.createVoice -->
<script src="js/store.js"></script>       <!-- 4  MC.store（构造时即引用 MC.INST） -->
<script src="js/audio.js"></script>       <!-- 5  MC.audio / MC.transport -->
<script src="js/demo.js"></script>        <!-- 6  MC.loadDemo（依赖 MC.store） -->
<script src="js/midi.js"></script>        <!-- 7  MC.midi -->
<script src="js/widgets.js"></script>     <!-- 8  MC.ui -->
<script src="js/pianoroll.js"></script>   <!-- 9  MC.pianoroll -->
<script src="js/arrange.js"></script>     <!-- 10 MC.arrange -->
<script src="js/mixer.js"></script>       <!-- 11 MC.mixer -->
<script src="js/panels.js"></script>      <!-- 12 MC.panels -->
<script src="js/commands.js"></script>    <!-- 13 MC.commands（引用 store/ui/transport） -->
<script src="js/app.js"></script>         <!-- 14 MC.app + 启动 -->
```

约束：`core.js` 必须最先（其余模块在 IIFE 顶部就解构 `MC.bus`）；`instruments.js` 必须在 `store.js` 之前（`S.isDrum` 依赖 `MC.INST`）；`app.js` 必须最后（调用各模块 `init()`）。

### 1.9 启动流程（无 `MC.boot`，私有 `boot()`）

`js/app.js` 末尾：

```js
if (document.readyState === 'loading') {
  document.addEventListener('DOMContentLoaded', boot);
} else {
  boot();
}
```

`boot()` 执行顺序（严格）：

1. 缓存 DOM 引用：`#stHint` `#stCursor` `#stSel` `#stTyping` `#stAudio` `#lcdPos` `#lcdTime` `#lcdBpm` `#masterVol` `#masterDb` `$$('#masterMeter .mm-bar i')`。
2. **数据**：`if (!S.loadSaved()) MC.loadDemo();` —— 有 `localStorage['mc3.project']` 就还原，否则载入演示工程。
3. **模块初始化**：`MC.pianoroll.init()` → `MC.arrange.init()` → `MC.mixer.init()` → `MC.panels.init()`。
4. 主音量滑杆接线（`masterVol.value = S.project.master`，input/change + `bus.on('project')` 回写）。
5. 编排区缩放按钮 3 个。
6. `document.addEventListener('click', …)` 全局 `[data-cmd]` 派发。
7. 底部标签 `$$('#bottomTabs .tab')` 绑定 `app.showBottomTab`，随后 `app.showBottomTab('pianoroll')`。
8. `wireBpm()` → `wireMenus()` → `wireSplitter()` → `wireFocus()` → `wireToolbar()` → `fillSelects()` → `wireProject()` → `wireAudioUnlock()`。
9. 恢复面板开合偏好：`MC.prefs.get('browser') === false` → `#browser.display='none'`；`inspector` 同理。
10. 事件联动：`bus.on('transport', syncTransport)`、`bus.on('selection', updateSelInfo)`、`bus.on('ui', …)`、`bus.on('project', updateSelInfo)`。
11. `syncTransport()`、`updateSelInfo()`、`syncCorner()`、`app.setHint('提示：空格播放 · B 画笔写音符 · 双击编排区空白新建片段 · \` 开启键盘演奏')`。
12. `window.addEventListener('resize', …)` → 两个 `redraw()`。
13. `requestAnimationFrame(() => { MC.arrange.zoomFit(); MC.pianoroll.zoomFit(); })`。
14. `frame()` —— 启动**永不停止**的 `requestAnimationFrame` 循环（LCD / 播放头 / 跟随 / 电平）。
15. `setTimeout(() => app.startTour(false), 600)`。

`frame()` 每帧做：LCD 文本（仅变化时写 DOM）、`placePlayhead($('#prPlayhead'), MC.pianoroll, tick)` 与 `placePlayhead($('#arrPlayhead'), MC.arrange, tick)`（用 `translateX` + 越界时 `opacity:0`）、播放跟随（`S.ui.follow` 时 `ensureVisible`）、`MC.mixer.tickMeters()`、主表 `clipPath`。

### 1.10 `#notour` 哈希与新手引导元素

```js
app.startTour = function (force) {
  if (location.hash.indexOf('notour') >= 0) return;   // 硬性跳过，force 无效
  if (!force && MC.prefs.get('tourDone')) return;
  …
};
```

- URL 形如 `…/index.html#notour` 时**无论 force 与否**都不显示引导，用于无头截图。
- 引导完成或跳过 → `MC.prefs.set('tourDone', true)`（`localStorage['mc3.prefs']`）。
- 引导**不使用固定 id**，而是按选择器定位目标元素：`#transport`、`#arrange`、`#pianoroll`、`#browser`、`#inspector`、`.tbtn-rec`。
- 每次 `step()` 动态创建 3 个节点并挂到 `#overlay-root`：`.tour-block`（全屏遮罩层，承载 `pointerdown` 前进）、`.tour-spot`（挖孔：`box-shadow: 0 0 0 9999px` + `2px` accent 描边）、`.tour-card`（内含 `h3`、`p`、`.tour-foot` → `.tour-dots > i.on`、`跳过`、`下一步`/`完成`）。
- 卡片按 `st.pos`（`bottom` / `top` / `right` / `left`）计算位置，并用 `clamp` 限制在视口内。

### 1.11 布局栅格与 CSS 变量锚点（**无 `grid-template-areas`**）

> 重要：`layout.css` **完全没有使用 `grid-template-areas` / 具名网格区域**。扩展新面板时不能"指定 area 名"，只能按下面的实际结构插入。

| 容器 | 布局 | 实际定义 |
|---|---|---|
| `.app` | grid，4 行 | `grid-template-rows: var(--h-menubar) var(--h-transport) minmax(0,1fr) var(--h-status)`；`height:100vh` |
| `.menubar` `.transport` `.statusbar` | flex | — |
| `.workspace` | **flex**，3 子项 | `display:flex; gap:1px; background:var(--line)` |
| `.center` | grid，3 行 | `grid-template-rows: var(--arr-h, 40%) 5px minmax(0,1fr)`；`.center.max-bottom → minmax(0,1fr)` |
| `.arr-body` | grid，3 列 × 3 行 | 列 `var(--arr-headw, 220px) minmax(0,1fr) 12px`；行 `26px minmax(0,1fr) 12px` |
| `.pr-body` | grid，3 列 × 4 行 | 列 `var(--pr-keyw, 72px) minmax(0,1fr) 12px`；行 `26px minmax(0,1fr) var(--pr-velh, 86px) 12px`；`.pr-body.no-vel` 第三行变 `0` |
| `.mixer` | flex（横向滚动） | `display:flex; gap:6px; padding:8px; overflow-x:auto` |
| `.side-panel` | flex 列 | 宽 236px；`.side-panel.right` 宽 248px |
| `.strip`（混音通道） | flex 列，固定 `width:88px`；`.strip.master` 108px |

`.arr-body` 子元素落位（按 DOM 顺序自动填充）：

```
(1,1) .arr-corner  (1,2) .cv-wrap.arr-ruler > #arrRuler   (1,3) .gap-cell
(2,1) #arrHeadersWrap                                     (2,2) .cv-wrap.arr-grid > #arrGrid   (2,3) #arrVScroll
(3,1) .gap-cell    (3,2) #arrHScroll                       (3,3) .gap-cell
绝对定位：#arrPlayhead（.playhead, bottom:12px）
```

`.pr-body` 子元素落位：

```
(1,1) #prCorner   (1,2) .cv-wrap.pr-ruler > #prRuler              (1,3) .gap-cell
(2,1) .cv-wrap.pr-keys > #prKeys   (2,2) .cv-wrap.pr-grid > #prGrid + #prEmpty   (2,3) #prVScroll
(3,1) .pr-vel-label  (3,2) .cv-wrap.pr-vel > #prVel                (3,3) .gap-cell
(4,1) .gap-cell   (4,2) #prHScroll                                 (4,3) .gap-cell
绝对定位：#prPlayhead
```

可在扩展中自定义的 CSS 变量（均带默认值，写在元素 inline style 或 `.center` 上）：`--arr-h`、`--arr-headw`、`--pr-keyw`、`--pr-velh`、`--row-h`（轨道头行高，默认 64px）。组件内还有 `--c`（个体主色）、`--fill`（range 填充）、`--t`（推子位置）、`--p`（刻度位置）。

---

## 2. 数据模型（store.js）

`store.js` 头部注释即权威结构定义：

```
project = { name, bpm, timeSig:[分子,分母], key, scale, master, loop:{on,start,end}, tracks:[] }
track   = { id, name, inst, color, vol, pan, rev, dly, mute, solo, clips:[] }
clip    = { id, name, start, len, notes:[] }          start / len 为绝对 tick
note    = { id, p, s, l, v, m? }                      p 音高，s 相对片段起点的 tick，l 长度，v 力度，m 静音
```

### 2.1 字段级定义

**project（`S.project`）**

| 字段 | 类型 | 约束 / 默认 | 说明 |
|---|---|---|---|
| `name` | string | `'未命名工程'`，≤60 字符 | 工程名 |
| `bpm` | number | 20–300，保留 2 位 | 速度 |
| `timeSig` | `[number, number]` | `[4,4]`；分母限定 `1/2/4/8/16`，分子 1–16 | 拍号 |
| `key` | number | 0–11（0=C） | 主音 |
| `scale` | string | `MC.SCALES[].id`，默认 `'major'` | 音阶 |
| `master` | number | 0–1，默认 0.8（= 0 dB） | 主输出（推子位置，非增益） |
| `loop.on` | boolean | `false` | 循环开关 |
| `loop.start` | tick | ≥0，默认 `0` | 循环起点 |
| `loop.end` | tick | 默认 `PPQ*16`（4 小节） | 循环终点 |
| `tracks` | track[] | `[]` | 轨道数组，顺序即显示顺序 |

**track**

| 字段 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `id` | number | `MC.nextId()` | 运行时唯一 |
| `name` | string | 乐器名 / `'轨道 N'`，≤40 | 轨道名 |
| `inst` | string | `'piano'` | 必须是 `MC.INST` 的键 |
| `color` | string | `'#rrggbb'`（小写） | 取自 `MC.TRACK_COLORS` |
| `vol` | number | 0–1，0.7 | 推子位置（`MC.posToGain` 转增益） |
| `pan` | number | -1–1，0 | 声像 |
| `rev` | number | 0–1，默认 `MC.INST[inst].rev` | 混响发送 |
| `dly` | number | 0–1，0 | 延迟发送 |
| `mute` | boolean | false | 静音 |
| `solo` | boolean | false | 独奏 |
| `clips` | clip[] | `[]` | — |

**注意**：源码中**没有** `track.kind` 字段。判断「鼓 vs 旋律」的唯一依据是 `S.isDrum(track)` → `MC.INST[track.inst].drums === true`。

**clip**

| 字段 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `id` | number | `MC.nextId()` | — |
| `name` | string | `''`，≤40 | 显示名（空则回退为乐器名） |
| `start` | tick | ≥0 | **绝对**位置 |
| `len` | tick | ≥1，默认一小节 | 长度 |
| `notes` | note[] | `[]` | 音符按写入顺序存放（绘制与命中检测"后写在上"） |

**note**

| 字段 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `id` | number | `MC.nextId()` | — |
| `p` | number | 0–127，默认 60 | MIDI 音高（60 = C4；鼓组时是 GM 打击乐键位） |
| `s` | tick | 可为负（`-1e9..1e9`） | **相对片段起点**的偏移 |
| `l` | tick | ≥1，默认 120 | 长度 |
| `v` | number | 1–127，默认 100 | 力度 |
| `m` | `true` \| 不存在 | — | 可选；`true` 表示静音（`delete n.m` 取消） |

### 2.2 PPQ 与 tick 语义

- `MC.PPQ = 480`（每四分音符）。`store.js` 内部有局部常量 `const PPQ = MC.PPQ`。
- 一拍：`S.beatTicks() = (PPQ*4)/timeSig[1]`（4/4 时 480）。
- 一小节：`S.barTicks() = beatTicks * timeSig[0]`（4/4 时 1920）。
- **所有编辑单位都是整数 tick**；钢琴卷帘里音符 `s` 相对片段，编排区里片段 `start` 绝对。
- 绝对位置 = `clip.start + note.s + note.l`（用于 `S.extendClip`、事件调度、MIDI/WAV 导出）。

### 2.3 ID 生成

```js
let idSeq = 1;
MC.nextId = () => idSeq++;
```

- 单调整数，**每个页面会话从 1 开始**，未持久化。
- 因此**跨会话不唯一**：导入/载入时 `normalize()` 会为所有轨道/片段/音符重新分配 id。
- `S.cloneClip` / `S.duplicateTrack` / `S.duplicateClips` / `S.splitClip` 全部经 `MC.nextId()` 生成新 id。
- **Agent 集成要点**：后端返回的对象**不要携带 id**，一律由前端分配（见 §10.3）。

### 2.4 选择状态与界面状态（都不进入撤销历史）

```js
S.sel = { trackId: null, clipId: null, notes: new Set(), clips: new Set() }
S.ui  = {
  tool: 'select',      // select | draw | erase | slice | mute
  snap: '1/16',        // 卷帘吸附（MC.SNAPS.id）
  arrSnap: 'bar',      // 编排吸附：bar | beat | grid | off
  noteLen: PPQ,        // 新音符默认长度
  velocity: 100,       // 新音符默认力度
  chord: 'none',       // 和弦画笔（MC.CHORDS.id）
  scaleHL: true,       // 音阶高亮
  scaleLock: false,    // 音阶锁定
  ghost: true,         // 幽灵音符
  follow: true,        // 播放跟随
  typing: false,       // 电脑键盘演奏
  octave: 4,           // 演奏八度
  metronome: false,
  countIn: true,       // 录音预备一小节
  recQuantize: true,   // 录音自动量化
  focus: 'pianoroll',  // pianoroll | arrange（决定方向键行为）
  bottomTab: 'pianoroll',
}
```

其它可变状态：`S.clipboard`（`{type:'notes', span, notes:[…]}` 或 `{type:'clips', span, clips:[{row,start,len,name,notes}]}`）、`S.undoStack`、`S.redoStack`、`S.saved`（**上一次提交时刻的 `JSON.stringify(project)`**）、`S.unsaved`、`S.saveFailed`。

### 2.5 撤销 / 重做：`S.commit(label, merge)`

```js
S.commit = function (label, merge) {
  const cur = JSON.stringify(S.project);
  if (cur !== S.saved) {
    const top = S.undoStack[S.undoStack.length - 1];
    const now = Date.now();
    if (merge && top && top.label === label && now - top.time < 900) top.time = now;  // 合并
    else {
      S.undoStack.push({ state: S.saved, label: label || '编辑', time: now });
      if (S.undoStack.length > MAX_UNDO) S.undoStack.shift();   // MAX_UNDO = 100
    }
    S.redoStack.length = 0;
    S.saved = cur;
    touch();                 // S.unsaved = true; autosave()
    bus.emit('history');
  }
  bus.emit('project');       // 注意：即使无变化也会发
  return true;
};
```

要点：
- **模型 = 全量 JSON 快照**，不是 diff。撤销点存的是「修改前」的 `S.saved`。
- `merge=true` 且同 label 且间隔 < 900 ms → 合并为一步（方向键微调、滑杆拖动、推子）。
- 只有**内容真的变了**才入栈；`bus.emit('project')` 无论如何都会发出。
- `S.undo()` / `S.redo()` 返回被撤销/重做的 `label`（供 toast）；`restore()` 内部：
  ```js
  S.project = JSON.parse(state); S.saved = state;
  S.fixSelection(); touch();
  bus.emit('project', { restored: true }); bus.emit('selection'); bus.emit('history');
  ```
- **撤销后 `S.project` 是全新对象**（`JSON.parse`），任何外部持有的 track/clip 引用都会失效 —— 所有视图都靠 `project` 事件重建 UI。
- `S.load()` 会清空 `undoStack` / `redoStack`。

### 2.6 自动保存与 localStorage 键

| 键 | 内容 | 写入方 |
|---|---|---|
| `mc3.project`（`SAVE_KEY`） | 工程 JSON 字符串；写入的是 **`S.saved`**（最后一次 commit 的快照） | `S.commit → touch() → autosave` |
| `mc3.prefs`（`PREF_KEY`） | `{ theme?, browser?, inspector?, tourDone? }` | `MC.prefs.set` |

行为细节：
- `autosave = MC.debounce(fn, 700)`：700 ms 静默后写 `localStorage`，成功后 `S.unsaved=false`，`bus.emit('saved')`；抛错则 `S.saveFailed=true`。
- `S.flushSave()` 立即触发；`S.saveNow()` = `autosave()` + `flush()`。
- `S.loadSaved()` 读 `mc3.project`，校验 `Array.isArray(p.tracks)` 后 `S.load(p)`，失败返回 `false`。
- **重要**：只有 `S.commit()` / `restore()` 会调用 `touch()`。**直接改数据而不 commit，数据既不会进撤销栈也不会自动保存**。

### 2.7 载入规范化 `normalize(p)`（私有）

`S.load(proj)` → `S.project = normalize(proj)`，随后清空历史：
`S.undoStack=[]`、`S.redoStack=[]`、`S.saved=JSON.stringify(S.project)`、`S.sel` 重置、`S.fixSelection()`、`touch()`，并依次 `emit('project',{loaded:true})` / `'selection'` / `'history'`。

`normalize` 的容错规则（扩展时**必须**遵守同一套约束）：

| 字段 | 规则 |
|---|---|
| `name` | `String(...)`, 截 60 |
| `bpm` | `Math.round(num(bpm,20,300,120)*100)/100` |
| `timeSig` | 分子 1–16；分母必须在 `[1,2,4,8,16]` |
| `key` | `((round % 12)+12)%12` |
| `scale` | 不在 `MC.SCALES` 则回落 `'major'` |
| `master` | 0–1，默认 0.8 |
| `loop` | `start ≥ 0`；`end > start`，否则 `start + bar*4` |
| `tracks[].inst` | 不在 `MC.INST` 则 `'piano'` |
| `tracks[].color` | 需匹配 `/^#[0-9a-f]{6}$/i`，否则按 `COLOR_ORDER` 取色 |
| `vol/pan/rev/dly` | 分别 `0..1` / `-1..1` / `0..1`（默认取 `MC.INST[inst].rev`）/ `0..1` |
| `clips[].start/len` | `start ≥ 0`；`len ≥ 1`，默认一小节 |
| `notes[].p/s/l/v` | `p` 取整 0–127；`s` 取整（可为负）；`l ≥ 1` 默认 120；`v` 取整 1–127 默认 100；`m` 只保留真值 |
| 全部 id | **重新分配**（`MC.nextId()`） |

### 2.8 导入 / 导出 JSON

- **导出**（`file.save`，`Ctrl+S`）：
  ```js
  S.flushSave();
  MC.download(MC.safeFileName(S.project.name) + '.mc.json',
              JSON.stringify(S.project, null, 2), 'application/json');
  ```
  即「裸 `project` 对象，2 空格缩进，扩展名 `.mc.json`」，**无版本号、无 schema 标记**。
- **导入**（`file.open`，`Ctrl+O`）：`MC.pickFile('.json,application/json')` → `f.text()` → `JSON.parse` → `S.load(data)`；解析失败 toast `打开失败：文件格式不正确`。
- 与 MIDI 导入的差别：MIDI 解析器构造的是「**部分字段**的 project」（只有 `name / bpm / tracks[{name,inst,clips:[clip]}]`），靠 `normalize()` 补齐 —— 证明 `S.load()` 可以接受不完整对象。

### 2.9 事件总线（`MC.bus`）

```js
MC.bus = { on(ev, fn), emit(ev, arg) }
```
`emit` 对每个监听器 `try/catch`，异常只 `console.error('[bus:'+ev+']', err)`，不会中断其它监听器；`arg` 省略时监听器收到 `{}`。

| 事件 | payload | 发出位置 | 订阅者 |
|---|---|---|---|
| `project` | 无 / `{transient:true}` / `{restored:true}` / `{loaded:true}` | `S.commit`、`restore`、`S.load`、所有拖动中的视图 | pianoroll、arrange、mixer、panels、app、audio（延迟重建事件表） |
| `selection` | 无 | `selectTrack` / `setActiveClip` / `setNoteSel` / `setClipSel` / 各删除与插入操作 / `restore` / `S.load` / 视图拖拽 | pianoroll、arrange、mixer、panels、app |
| `ui` | `{key}` | `S.setUI(key,val)`（值相同则不 emit） | pianoroll、app（工具按钮、选择信息） |
| `transport` | 无 | `T.play/pause/stop/toggleRecord/finalizeRecording` | app（`syncTransport`：`.playing`/`.recording`、循环与节拍器按钮 `.on`） |
| `seek` | 无 | `T.seek`、`T.stop` | pianoroll、arrange（重绘播放头区域） |
| `history` | 无 | `S.commit`、`restore`、`S.load`、`MC.loadDemo` | **当前无订阅者**（撤销/重做按钮的 enabled 在菜单构建时求值） |
| `saved` | 无 | autosave 成功后 | app（`#saveState` 文本） |
| `theme` | 无 | `MC.theme.set(name)` | pianoroll、arrange（画布全量重绘） |
| `live` | `{pitch, on:boolean, trackId}` | `A.noteOn` / `A.noteOff` / `A.allNotesOff` / `A.audition` | pianoroll（琴键高亮） |
| `audio` | — | **从未 emit**（仅 `core.js` 注释提及）；音频状态由 `app` 直接轮询 `MC.audio.running()` | — |

### 2.10 `MC.store` 公开 API 全表

#### 状态字段

| 名称 | 类型 | 说明 |
|---|---|---|
| `S.project` | project | 当前工程（唯一真源） |
| `S.sel` | object | 选择状态 |
| `S.ui` | object | 界面状态 |
| `S.clipboard` | object \| null | 剪贴板 |
| `S.undoStack` / `S.redoStack` | `{state,label,time}[]` | 历史栈（上限 100） |
| `S.saved` | string | 最后提交的 JSON 快照 |
| `S.unsaved` | boolean | 有未落盘修改 |
| `S.saveFailed` | boolean | 自动保存失败 |

#### 工厂与查询

| 签名 | 说明 |
|---|---|
| `S.newProject()` | 返回默认空工程对象（不赋值给 `S.project`） |
| `S.makeNote(p, s, l, v)` | 造一个带新 id 的音符（`v` 缺省 100） |
| `S.makeClip(start, len, name)` | 造一个带新 id 的空片段 |
| `S.cloneClip(c)` | 深拷贝片段，**父/子 id 全部重建** |
| `S.beatTicks()` | 一拍 tick 数 |
| `S.barTicks()` | 一小节 tick 数 |
| `S.snapTicks()` | 卷帘吸附步长（`'off'` → 0） |
| `S.arrSnapTicks()` | 编排吸附步长（`bar`→小节、`beat`→拍、`grid`→`snapTicks()`、`off`→0） |
| `S.songEnd()` | 所有轨道所有片段的最大 `start+len`，0 表示空工程 |
| `S.track(id)` | 按 id 取轨道，未找到返回 `null` |
| `S.activeTrack()` | 当前选中轨道（`S.sel.trackId`） |
| `S.findClip(id)` | 跨轨道查找，返回 `{track, clip}` 或 `null` |
| `S.activeClip()` | 当前轨道 + `S.sel.clipId` 的片段 |
| `S.selNotes()` | 当前片段中选中的音符数组 |
| `S.selClips()` | 全部选中片段，元素为 `{track, clip}` |
| `S.isDrum(track)` | 该轨道是否鼓组（`MC.INST[inst].drums`） |
| `S.anySolo()` | 是否有任意轨道 solo |
| `S.isSilent(track)` | 是否不发声（mute 或他人 solo） |
| `S.targets()` | 处理对象：选中音符；无选中则当前片段全部音符 |

#### 界面 / 选择

| 签名 | 说明 |
|---|---|
| `S.setUI(key, val)` | 改 `S.ui[key]`，变化时 `emit('ui',{key})` |
| `S.setFocus(name)` | 等价 `setUI('focus', name)` |
| `S.selectTrack(id)` | 选中轨道，自动把播放头所在片段设为活动片段，清空音符选择，`emit('selection')` |
| `S.setActiveClip(id)` | 选中片段（同时切轨道）；`null` 清空；清空音符选择 |
| `S.setNoteSel(ids)` | 设置音符选择集合并 emit |
| `S.setClipSel(ids)` | 设置片段选择集合并 emit |
| `S.fixSelection()` | 数据变化后修正失效的 track/clip/note/clip 选择 |

#### 历史 / 持久化

| 签名 | 说明 |
|---|---|
| `S.commit(label, merge)` | 提交一次修改（见 §2.5），返回 `true` |
| `S.undo()` | 撤销一步，返回被撤销的 label 或 `null` |
| `S.redo()` | 重做一步，返回 label 或 `null` |
| `S.load(proj)` | 规范化载入工程（清空历史、重置选择、三连 emit） |
| `S.loadSaved()` | 从 `localStorage['mc3.project']` 还原，成功返回 `true` |
| `S.flushSave()` | 立即落盘挂起的自动保存 |
| `S.saveNow()` | 触发并立即落盘 |

#### 轨道

| 签名 | 自动 commit | 说明 |
|---|---|---|
| `S.addTrack(instId, name)` | ✅ `'添加轨道'` | 新建轨道并选中，返回 track |
| `S.removeTrack(id)` | ✅ `'删除轨道'` | 删除并修正选择 |
| `S.duplicateTrack(id)` | ✅ `'复制轨道'` | 原位插入副本（含 `cloneClip`） |
| `S.moveTrack(id, dir)` | ✅ `'调整轨道顺序'` | `dir` 为 `-1`/`+1` |

#### 片段

| 签名 | 自动 commit | 说明 |
|---|---|---|
| `S.addClip(track, start, len, name)` | ❌ | 直接 `push` 到 `track.clips`，返回 clip |
| `S.removeClips(ids)` | ❌ | 从所有轨道剔除，随后 `fixSelection()` |
| `S.splitClip(track, clip, tick)` | ❌ | 在绝对 `tick` 处二分，右侧新片段返回；跨界音符被截断 |
| `S.extendClip(clip, from, to)` | ❌ | 按小节向外扩展以覆盖 `[from,to)`，左侧扩展会平移全部音符 `s` |
| `S.clipForInput(track, tick)` | ❌ | 决定输入落点：当前片段 → 切换到的重叠片段 → 无遮挡则扩展 → 否则新建一小节片段 |
| `S.deleteClips()` | ✅ `'删除片段'` | 删除 `S.sel.clips`，返回数量 |
| `S.selectAllClips()` | ❌ | 全选所有片段 |
| `S.copyClips()` | ❌ | 写入 `S.clipboard`（`type:'clips'`，含 `row` 相对轨道序号） |
| `S.pasteClips(tick)` | ✅ `'粘贴片段'` | 以当前轨道为基准行粘贴，返回数量 |
| `S.duplicateClips()` | ✅ `'创建片段副本'` | 紧接原位后再复制一份 |
| `S.splitClipsAt(tick)` | ✅ `'分割片段'` | 优先处理选中片段，否则当前轨道跨过该点的片段 |

#### 音符

| 签名 | 自动 commit | 说明 |
|---|---|---|
| `S.addNote(clip, p, s, l, v)` | ❌ | `push` 一个音符，返回 note |
| `S.removeNotes(clip, ids)` | ❌ | 过滤音符并从选择集中移除 |
| `S.transform(kind, arg)` | ✅ 按 kind 命名 | 批量处理（见下表），返回 boolean |
| `S.deleteNotes()` | ✅ `'删除音符'` | 删除选中音符，返回数量 |
| `S.selectAllNotes()` | ❌ | 当前片段全选 |
| `S.copyNotes()` | ❌ | 写入 `S.clipboard`（`type:'notes'`，坐标归零到 `lo`） |
| `S.insertNotes(tick, notes, label)` | ✅ `label 或 '插入音符'` | 在绝对 `tick` 写入 `{p,s,l,v,m?}` 数组到**当前轨道**，选中新音符，返回数量 |
| `S.pasteNotes(tick)` | ✅ `'粘贴音符'` | `insertNotes` 的剪贴板版本 |
| `S.duplicateNotes()` | ✅ `'创建音符副本'` | 按吸附网格紧接复制 |

`S.transform(kind, arg)` 支持的 kind（label 与 merge 策略一并列出）：

| kind | arg | 效果 | label | merge |
|---|---|---|---|---|
| `'quantize'` | — | 起点对齐吸附网格 | `量化` | ✗ |
| `'humanize'` | — | 起点 ±15 tick、力度 ±12 随机 | `人性化` | ✗ |
| `'legato'` | — | 长度延伸到下一个起点 | `连奏` | ✗ |
| `'staccato'` | — | `l = max(30, l/2)` | `断奏` | ✗ |
| `'reverse'` | — | 时间轴反向 | `时间反向` | ✗ |
| `'invert'` | — | 音高倒影（`lo+hi-p`） | `音高倒影` | ✗ |
| `'transpose'` | 半音数 | 越界则返回 `false` | `移调` | ✓ |
| `'stretch'` | 倍率 | 起点/长度按倍率缩放 | `时值加倍`/`时值减半` | ✗ |
| `'nudge'` | tick | 整体平移（不越过 0） | `移动音符` | ✓ |
| `'length'` | tick | 相对增减（下限为网格） | `调整音符长度` | ✓ |
| `'setLength'` | tick | 绝对设置（下限 15） | `调整音符长度` | ✗ |
| `'velocity'` | 增量 | 力度加减（1–127） | `调整力度` | ✓ |
| `'setVelocity'` | 绝对值 | 力度设定 | `调整力度` | ✓ |
| `'mute'` | — | 全部有 `m` 则取消，否则全静音 | `静音音符`/`取消静音` | ✗ |

所有 transform 结束后都会 `spanOf` + `S.extendClip(clip, lo, hi)` 再 commit。

> **不存在的函数**（扩展时最容易误用）：`S.addClips`、`S.removeClip`、`S.replaceClipNotes`、`S.setClipNotes`、`S.transaction` / `beginBatch` / `endBatch`、`S.normalize`（私有）、`S.snapshot`、`S.applyPatch`、`S.on`（订阅需用 `MC.bus.on`）。

---

## 3. 乐理与通用工具（core.js / icons.js）

### 3.1 基础工具

| 标识符 | 签名 / 值 | 说明 |
|---|---|---|
| `MC.PPQ` | `480` | 每四分音符 tick |
| `MC.clamp` | `(v, lo, hi) => number` | 夹取 |
| `MC.nextId` | `() => number` | 自增 id（始于 1） |
| `MC.debounce` | `(fn, ms) => fn'` | 防抖；`fn'.flush()` 立即执行挂起调用（内部用 `t=0` 哨兵，`setTimeout` 返回数字 id） |
| `MC.$` | `(sel, root?) => Element` | `querySelector` |
| `MC.$$` | `(sel, root?) => Element[]` | `Array.from(querySelectorAll)` |
| `MC.h` | `(tag, props?, ...children) => Element` | 创建元素。`props` 支持 `class` / `text` / `html` / `style`（字符串或对象，`--*` 走 `setProperty`）/ `data`（→ `dataset`）/ `on*` 函数（→ `addEventListener`）/ 其余优先属性赋值、否则 `setAttribute`（`true` → 空串）。子节点可为 Node / 数组 / 文本 |
| `MC.download` | `(name, data, mime?) => void` | Blob 下载（4s 后 revoke URL） |
| `MC.pickFile` | `(accept) => Promise<File|null>` | 弹出文件选择 |
| `MC.safeFileName` | `(s) => string` | 过滤 `<>:"/\|?*`，空则 `'未命名'` |

### 3.2 事件总线 `MC.bus`

```js
MC.bus = {
  on(ev, fn) { (listeners[ev] = listeners[ev] || []).push(fn); },
  emit(ev, arg) { /* 逐个 try/catch 调用 fn(arg || {}) */ },
};
```
无 `off`、无 `once`、无优先级。事件名与 payload 见 §2.9。

### 3.3 音名 / 音阶

| 标识符 | 值 / 签名 | 说明 |
|---|---|---|
| `MC.NOTE_NAMES` | `['C','C#','D','D#','E','F','F#','G','G#','A','A#','B']` | 升号命名 |
| `FLAT_NAMES`（私有） | `['C','Db','D','Eb','E','F','Gb','G','Ab','A','Bb','B']` | 降号命名 |
| `MC.KEY_NAMES` | `['C','C# / Db','D','D# / Eb','E','F','F# / Gb','G','G# / Ab','A','A# / Bb','B']` | 调式下拉 |
| `MC.noteName(p)` | `p → 'C4'` | 60 = C4 |
| `MC.isBlack(p)` | `p → boolean` | 黑键判定（表 `BLACK`） |
| `MC.SCALES` | 12 项 `{id,name,short,steps}` | 见下表 |
| `MC.scaleById(id)` | `id → scale` | 未命中回落 `SCALES[0]` |
| `MC.scaleMask(key, scaleId)` | `→ boolean[12]` | 12 个音级是否属于该调 |
| `MC.snapToScale(p, key, scaleId)` | `→ pitch` | 吸附到最近调内音（等距取低） |
| `MC.isMinorish(scaleId)` | `→ boolean` | 含 3 不含 4 |
| `MC.harmonyScale(scaleId)` | `→ scale` | 非七声音阶回落到同主音大/小调 |
| `MC.useFlats(key, scaleId)` | `→ boolean` | 是否用降号记谱（相对大调主音 ∈ `[5,10,3,8,1]`） |
| `MC.pcName(pc, flats)` | `→ string` | 音级名 |
| `MC.keyLabel(key, scaleId)` | `→ 'C 大调'` | `pcName + scale.short` |

`MC.SCALES`（`id` / `name` / `short` / `steps`）：

| id | name | short | steps |
|---|---|---|---|
| `major` | 自然大调 | 大调 | `[0,2,4,5,7,9,11]` |
| `minor` | 自然小调 | 小调 | `[0,2,3,5,7,8,10]` |
| `harmMinor` | 和声小调 | 和声小调 | `[0,2,3,5,7,8,11]` |
| `melMinor` | 旋律小调 | 旋律小调 | `[0,2,3,5,7,9,11]` |
| `pentaMajor` | 大调五声（宫调式） | 五声大调 | `[0,2,4,7,9]` |
| `pentaMinor` | 小调五声（羽调式） | 五声小调 | `[0,3,5,7,10]` |
| `blues` | 布鲁斯 | 布鲁斯 | `[0,3,5,6,7,10]` |
| `dorian` | 多利亚 | 多利亚 | `[0,2,3,5,7,9,10]` |
| `phrygian` | 弗里几亚 | 弗里几亚 | `[0,1,3,5,7,8,10]` |
| `lydian` | 利底亚 | 利底亚 | `[0,2,4,6,7,9,11]` |
| `mixolydian` | 混合利底亚 | 混合利底亚 | `[0,2,4,5,7,9,10]` |
| `chromatic` | 半音阶（全部音） | 半音阶 | `[0,1,…,11]` |

### 3.4 和弦

**`MC.CHORDS`（和弦画笔，14 项；`steps:null` 表示"按调自动"）**

| id | name | steps |
|---|---|---|
| `none` | 单音 | `[0]` |
| `diatonic` | 调内三和弦（自动） | `null` |
| `maj` | 大三和弦 | `[0,4,7]` |
| `min` | 小三和弦 m | `[0,3,7]` |
| `dim` | 减三和弦 dim | `[0,3,6]` |
| `aug` | 增三和弦 aug | `[0,4,8]` |
| `sus2` | 挂二和弦 sus2 | `[0,2,7]` |
| `sus4` | 挂四和弦 sus4 | `[0,5,7]` |
| `maj7` | 大七和弦 maj7 | `[0,4,7,11]` |
| `min7` | 小七和弦 m7 | `[0,3,7,10]` |
| `dom7` | 属七和弦 7 | `[0,4,7,10]` |
| `add9` | 加九和弦 add9 | `[0,4,7,14]` |
| `power` | 强力和弦 5 | `[0,7,12]` |
| `oct` | 八度叠加 | `[0,12]` |

**`MC.chordPitches(pitch, chordId, key, scaleId) → number[]`**：`diatonic` 时按调内音级构建根音/三音/五音；否则按 `steps` 叠加。

**`MC.buildChord(key, steps7, degree, seventh, octave, flats) → {pitches, name, roman, notes, degree}`**

- `quality` 表 `QUALITY` 把音程串映射为后缀：`'0,4,7'→''`、`'0,3,7'→'m'`、`'0,3,6'→'dim'`、`'0,4,8'→'aug'`、`'0,4,7,11'→'maj7'`、`'0,4,7,10'→'7'`、`'0,3,7,10'→'m7'`、`'0,3,6,10'→'m7b5'`、`'0,3,6,9'→'dim7'`、`'0,3,7,11'→'mM7'`、`'0,4,8,11'→'maj7#5'`、`'0,4,8,10'→'aug7'`；未知为 `'?'`。
- 罗马数字 `ROMAN = ['I','II','III','IV','V','VI','VII']`：小三度转小写，减三和弦加 `°`，增三和弦加 `+`，七和弦追加 `7`。
- 根音 = `12*(octave+1) + rootPc`（`octave=3` → C3 起）。

和弦进行 / 节奏型在 `panels.js`（见 §7.3、§7.4）。

### 3.5 时间网格与格式化

**`MC.SNAPS`（10 项）**

`1/1`=1920、`1/2`=960、`1/4`=480、`1/8`=240、`1/16`=120、`1/32`=60、`1/4T`=320、`1/8T`=160、`1/16T`=80、`off`=0（名称形如 `1/8 八分`、`关闭吸附`）。

**`MC.LENGTHS`（9 项，仅 `{ticks, name}`）**

`1920 全音符`、`1440 附点二分`、`960 二分音符`、`720 附点四分`、`480 四分音符`、`360 附点八分`、`240 八分音符`、`120 十六分音符`、`60 三十二分音符`。

**`MC.TIME_SIGS`**：`['4/4','3/4','2/4','6/8','5/4','7/8','12/8','2/2']`。

| 函数 | 说明 |
|---|---|
| `MC.fmtPos(tick, ts)` | `"小节.拍.十六分"`，均从 1 起；`beat=(PPQ*4)/ts[1]`、`bar=beat*ts[0]` |
| `MC.fmtTime(sec)` | `"mm:ss.xx"`（`padStart`） |
| `MC.fmtBpm(bpm)` | 整数则不显示小数，否则 1 位 |
| `MC.posToGain(p)` | `(p/0.8)^2`；`0.8` = 0 dB |
| `MC.dbToPos(db)` | `0.8*sqrt(10^(db/20))` |
| `MC.fmtDb(p)` | `'-∞'`（`p ≤ 0.004`）/ `'-3.1'` / `'+1.2'` |
| `MC.fmtPan(v)` | `居中` / `左 30` / `右 55` |
| `MC.fmtPct(v)` | `Math.round(v*100)+'%'` |

### 3.6 颜色

- `MC.TRACK_COLORS`（12 色，轨道调色板）：
  `#ff6b6b` `#ff9f43` `#ffd166` `#9be564` `#2ed8a3` `#35d0e6` `#5aa8ff` `#8f8cff` `#c28bff` `#ff8fd0` `#f78c6b` `#a8b5c8`
- `MC.rgba(hex, a)` → `rgba(r,g,b,a)`（同时兼容 `rgb(...)` 输入）。
- `MC.mix(a, b, t)` → `rgb(...)`，`t=0` 得 `a`，`t=1` 得 `b`。
- 轨道取色顺序 `COLOR_ORDER = [6,2,4,9,0,8,5,1,3,7,10,11]`（`store.js` 私有）。

### 3.7 画布主题色表 `THEMES`（`core.js` 私有，经 `MC.theme.c` 暴露）

`MC.theme = { name, c, font, set(name) }`；`set` 会写 `document.documentElement.dataset.theme`、`MC.prefs.set('theme', …)` 并 `emit('theme')`。初始主题读自 `html[data-theme]`。

`MC.theme.c` 的键（深/浅两套同构，共 40 个）：

| 分组 | 键 |
|---|---|
| 行背景 | `rowW` `rowB` `rowOut` `rowRoot` |
| 行线 | `lineRow` `lineOct` |
| 时间线 | `bar` `beat` `sub` `altBar` |
| 遮罩/幽灵 | `shade` `ghost` |
| 选中 | `sel` `selMix` `selAmt` |
| 音符 | `noteBase` `noteText` `noteMuted` `noteMutedText` |
| 框选 | `marquee` `marqueeLine` |
| 力度区 | `velBg` |
| 标尺 | `rulerBg` `rulerTick` `rulerTickDim` |
| 文本 | `text` `textDim` |
| 循环 | `loop` `loopOff` `loopFill` `loopStrip` |
| 琴键 | `keyW` `keyWHover` `keyLine` `keyB` `keyBHover` `keyOn` `keyOnB` `keyText` `keyTextDim` `keyDrumBg` `keyHover` `keyEdge` |
| 编排 | `arrBg` `laneSel` `lineLane` |
| 片段 | `clipText` `clipDim` |
| 强调 | `accent` `rec` |

常用取值（dark / light）：`rowW` `#1c2027` / `#ffffff`；`rowB` `#171a20` / `#eff2f6`；`noteBase` `#20242c` / `#ffffff`；`accent` `#6e8bff` / `#4662e6`；`loop` `#3ddc97` / `#16a865`；`sel` `#ffffff` / `#10131a`（配 `selAmt` 0.45 / 0.25 与 `MC.mix` 使用）。

### 3.8 偏好 `MC.prefs`

`MC.prefs.get(key, default)` / `MC.prefs.set(key, value)`，落在 `localStorage['mc3.prefs']`（`PREF_KEY`），写入失败静默忽略（file:// 下某些浏览器会禁 localStorage）。已用键：`theme`、`browser`、`inspector`、`tourDone`。

### 3.9 图标（icons.js）

- `MC.ICONS`：`{name: svgInnerString}`，约 70 个图标。
- 精灵：`<svg id="icon-sprite">` 内 `<symbol id="i-<name>" viewBox="0 0 24 24">`；HTML 用法 `<svg class="ic"><use href="#i-play"/></svg>`。
- `MC.icon(name, cls?)` → HTML 字符串；`MC.iconEl(name, cls?)` → DOM 节点（`template` 解析）。
- `MC.iconCursor(name, hotX, hotY, fallback?)` → CSS `cursor` 值（data-URI SVG，白色描边 + 深色外描边），钢琴卷帘的工具光标即由它生成。
- 图标名分组（节选）：走带 `play pause stop record toStart loop metronome`；编辑 `undo redo cursor pencil eraser scissors mute volume magnet copy paste duplicate split trash wand grid`；视图 `zoomIn zoomOut fit maximize minimize panelLeft panelRight layers lock scale follow sun moon help info search tour`；通用 `plus minus x check chevronDown/Up/Right/Left arrowUp arrowDown more`；文件 `fileNew folder save download upload`；乐器 `piano drum guitar note waves wave saw wind chord sliders headphones keyboard midi`。

---

## 4. 音频引擎（audio.js / instruments.js）

### 4.1 乐器清单（`MC.INSTRUMENTS`，共 **15** 条 = 13 种合成音色 + 2 套鼓组）

> 注：`AGENTS.md` 写"15 种合成音色 + 2 套鼓组"，实际 `MC.INSTRUMENTS.length === 15`（其中 13 条 `drums` 为假、2 条为真）。

| id | name | cat | icon | gm | rev | 特征 |
|---|---|---|---|---|---|---|
| `piano` | 大钢琴 | keys | piano | 0 | 0.18 | 三角波 + 锯齿 + 倍频正弦，`decKey`，滤波器包络 |
| `epiano` | 电钢琴 | keys | piano | 4 | 0.22 | 双正弦 + FM（ratio 1, index 1.7） |
| `organ` | 电风琴 | keys | piano | 16 | 0.16 | 5 个正弦加法（h 0.5/1/2/3/4）+ 颤音 |
| `musicbox` | 音乐盒 | keys | note | 10 | 0.32 | 正弦 + 2×三角 + 5.4×正弦，极短起音 |
| `strings` | 弦乐合奏 | strings | waves | 48 | 0.36 | 双锯齿失谐 ±9 音分 + 慢起音 + 颤音 |
| `pad` | 暖色铺底 | strings | waves | 89 | 0.42 | 双锯齿 ±12 音分 + 低频三角，a=0.5s |
| `bass` | 指弹贝斯 | bass | wave | 33 | 0.02 | 三角 + 少量锯齿，低截止 |
| `synthbass` | 合成贝斯 | bass | wave | 38 | 0.02 | 锯齿 + 方波(0.5×)，Q=5 |
| `lead` | 锯齿主音 | lead | saw | 81 | 0.22 | 双锯齿 ±7 音分 + 颤音 |
| `square` | 方波 8-bit | lead | saw | 80 | 0.10 | 单方波，高截止 |
| `flute` | 长笛 | lead | wind | 73 | 0.30 | 正弦 + 三角 + 2×正弦，深颤音 |
| `guitar` | 尼龙吉他 | pluck | guitar | 24 | 0.20 | 三角 + 锯齿，`decKey` |
| `pluck` | 合成拨弦 | pluck | guitar | 45 | 0.26 | 锯齿/方波失谐，Q=2.6 |
| `drums` | 标准鼓组 | drums | drum | 0 | 0.08 | `drums:true, kit:'std'` |
| `drums808` | 电子鼓 808 | drums | drum | 25 | 0.05 | `drums:true, kit:'808'` |

`MC.INST_CATS`：`keys` 键盘、`strings` 弦乐 / 铺底、`bass` 贝斯、`lead` 主音 / 管乐、`pluck` 拨弦、`drums` 打击乐。

`MC.INST` 是 `{id: inst}` 的索引表。

### 4.2 鼓组键位（`MC.DRUMS`，GM 打击乐）

`36` 底鼓 · `37` 鼓边 · `38` 军鼓 · `39` 拍手 · `40` 电军鼓 · `41` 落地嗵鼓 · `42` 闭镲 · `43` 低音嗵鼓 · `44` 踩镲 · `45` 中音嗵鼓 · `46` 开镲 · `47` 中高嗵鼓 · `48` 高音嗵鼓 · `49` 吊镲 · `50` 最高嗵鼓 · `51` 叮叮镲 · `54` 铃鼓 · `56` 牛铃 · `70` 沙锤。

`drumVoice` 还接受 `57`/`53`/`59`（并入吊镲 / 叮叮镲分支），其余键位回落到「短促敲击声」。嗵鼓频率表 `TOM_FREQ = {41:82, 43:98, 45:118, 47:142, 48:165, 50:196}`。

### 4.3 合成参数语义（`inst.p`）与单 voice 图

参数注释（`instruments.js` 原文）：
- `gain` 整体音量；`decKey` 高音衰减更快（钢琴、拨弦类）
- `env: {a, d, s, r}` 起音 / 衰减 / 保持电平 / 释音（秒）
- `oscs: [{t, h, d, g, nofm}]` 波形 / 泛音倍数 / 微分音（音分）/ 音量 / 不受调频影响
- `filt: {f, key, q, amt, dec}` 低通：基础截止 / 随音高变化量 / 共振 / 包络开合量(Hz) / 包络衰减
- `vib: {rate, depth, delay}` 颤音
- `fm: {ratio, index, dec, sus}` 调频

**旋律 voice 图**（`synthVoice`）：

```
osc₁..n ──► gain(o.g) ──► [lowpass filt] ──► env ──► rel ──► dest(轨道 input)
lfo ──► vibGain ──► 各 osc.detune（颤音）
modOsc ──► fmGain ──► 各 osc.frequency（调频，nofm 跳过）
```

- 频率：`440 * 2^((pitch-69)/12)`。
- 力度：`v = clamp(vel/127, .02, 1)`，`peak = P.gain * (0.18 + 0.82*v^1.6)`。
- `decKey`：`kd = 2^((60-pitch)/28)`。
- env：`0 → peak`（linear，`E.a`）→ `setTargetAtTime(peak*E.s, t+E.a, (E.d* kd)/3)`。
- 释放：`tc = max(0.006, E.r/4)`，`rel.gain.setTargetAtTime(0, at, tc)`，`srcs.stop(at + tc*7 + 0.02)`。
- 返回 `{release(at), kill(at), onended(fn)}`；`kill` 用 0.012 时间常数并在 `at+0.09` 停源。

**鼓 voice 图**（`drumVoice`）：`osc / noise → [biquad] → amp(exponential) → out → dest`；噪声来自 `noiseCache`（`WeakMap<AudioContext, AudioBuffer>`，2 秒白噪声）。

统一入口：**`MC.createVoice(ctx, dest, instId, pitch, vel, t)`** → 按 `inst.drums` 分派 `drumVoice` / `synthVoice`。

### 4.4 主链与通道条

```
masterGain → DynamicsCompressor → AnalyserNode(fftSize 1024) → destination
convolver(1.9s 指数衰减噪声 IR) → revOut(0.85) → masterGain
dlyInput → delay(≤2s, 附点八分) → feedback(0.36) → lowpass(3400) → delay（反馈环）→ dlyOut(0.8) → masterGain
```

轨道通道条 `makeStrip(ctx)`：

```
input ─► vol ─► pan(StereoPanner) ─┬─► masterGain
                                  └─► analyser(fftSize 512)
       vol ─► revSend ─► convolver
       vol ─► dlySend ─► dlyInput
```

- `applyStrip(track, st)`：静音时 `vol→0`，否则 `MC.posToGain(track.vol)`；`pan.pan = track.pan`；`revSend = track.rev^1.5 * 0.9`；`dlySend = track.dly^1.5 * 0.85`；全部用 `setTargetAtTime(..., 0.015)`。
- `strips: Map<trackId, strip>`；`syncStrips()` 会回收已消失的轨道节点（断连 + delete）。
- 主增益 `MC.posToGain(S.project.master)`；延迟时间 `min(1.9, (60/bpm)*0.75)`（附点八分）。
- `voices: Set` 管理所有在播 voice，`panic()` 快速淡出全部。
- 电平：`A.levels()` 返回 `{ master: 0..1, tracks: Map<id, 0..1> }`，带 `*0.86` 缓慢回落；`peakOf` 每 2 个采样取绝对值峰值。

### 4.5 走带调度器

- 常量：`LOOKAHEAD = 0.12` 秒、`TICK_MS = 25` 毫秒。
- `tps = (bpm/60) * PPQ`（每秒 tick 数）；`anchorTime` ↔ `anchorTick` 锚点对；`currentTick() = anchorTick + (now - anchorTime) * tps`（暂停时返回 `pausedTick`）。
- `timeAtTick(tk) = anchorTime + (tk - anchorTick)/tps`。
- 事件表：`buildEvents()` 遍历 `tracks → clips → notes`（跳过 `n.m`），生成 `{t: 绝对起点, e: 绝对终点, p, v, track, l}` 并按 `t` 排序；`buildEventsSoon = MC.debounce(buildEvents, 150)`，仅在播放中由 `project` 事件触发。
- `pump()`（每 25ms）：
  1. BPM 变化时重锚点（保持位置连续）并 `syncDelayTime()`；
  2. 计算 `horizon = now + LOOKAHEAD`；
  3. `while (guard++ < 200)`：若循环终点已过（标签页休眠）→ 直接跳回 `L.start`；若窗口跨过循环终点 → 先调度到 `L.end` 再重锚到 `L.start`；否则 `scheduleWindow(schedTick, target0)` 并 `schedTick = target0` 收尾。
- `scheduleWindow(a, b)`：二分查找（`binSearch`）跳过 `t < a` 的事件，逐个 `scheduleNote`（`spawn` + `voice.release(timeAtTick(ev.e))`，跳过 `S.isSilent(track)`）；节拍器按 `beat` 步进调用 `click(at, accent)`（方波 1900 / 1350 Hz，40/45 ms 包络）。
- `metroActive() = S.ui.metronome || (T.recording && countInActive())`。
- 循环开关：`L.on && L.end > L.start + 10`。

### 4.6 录音

- 状态：`recStart`（起点 tick）、`recBuf`（已完成音符）、`recDown: Map<'trackId:pitch', {t, v}>`、`countInTicks`。
- `T.toggleRecord()`：已录 → `finalizeRecording()`；否则要求存在活动轨道（否则 toast `请先添加一条轨道再录音`），`recStart = round(pausedTick)`，`countInTicks = S.ui.countIn ? barTicks() : 0`，随后从 `recStart - countInTicks` 开始播放。
- 只有 `S.sel.trackId` 的按键会被记录（`recNoteOn` 里 `trackId !== S.sel.trackId` 直接返回）。
- `finalizeRecording()`：强制关闭所有按住的键 → 按 `S.ui.recQuantize ? (S.snapTicks() || 120) : 0` 量化（相对第一个音符）→ `S.insertNotes(t0, rel, '录音')`（**一次撤销步骤**，label `'录音'`）→ toast `已录入 N 个音符`。

### 4.7 WAV 导出

`A.exportWav()`：

1. `end = S.songEnd()`，为 0 时 toast `工程里还没有内容，无法导出` 并返回 `Promise.resolve(false)`。
2. `sr = 44100`，`secPerTick = 60/(bpm*PPQ)`，`dur = end*secPerTick + 2.4`。
3. `OfflineAudioContext(2, ceil(dur*sr), sr)`，**重建简化主链**（masterGain → compressor → destination，convolver + 延迟反馈）。
4. 每条非静音且有片段的轨道重建 input → vol → pan → master + 混响/延迟发送，逐音符 `MC.createVoice(ctx, input, track.inst, n.p, n.v, t0)` + `release(t1)`。
5. `startRendering()` → `encodeWav(buf)`（44 字节 RIFF/`fmt `/`data` 头，16-bit PCM，交错）→ `MC.download(safeFileName(name)+'.wav', blob)` → toast `已导出 WAV（X MB）`。

### 4.8 `MC.transport` API

| 成员 | 签名 | 说明 |
|---|---|---|
| `T.playing` | boolean | 是否在播放 |
| `T.recording` | boolean | 是否在录音 |
| `T.tick` | getter → number | 当前位置（tick） |
| `T.play()` | — | 开始/继续播放（从末尾且未开循环时归零；`anchorTime = ctx.currentTime + 0.06`） |
| `T.pause()` | — | 暂停并保留位置（若在录音则 `finalizeRecording()`），`panic()` |
| `T.stop()` | — | 停止并回到 `startTick`，清 `recording`，emit `transport` + `seek` |
| `T.togglePlay()` | — | 播放/暂停切换 |
| `T.seek(tick)` | — | 移动播放头（≥0 取整），播放中重锚；emit `seek` |
| `T.toStart()` | — | `seek(0)` |
| `T.toEnd()` | — | `seek(S.songEnd())` |
| `T.toggleRecord()` | — | 录音开关 |

### 4.9 `MC.audio` API

| 成员 | 说明 |
|---|---|
| `A.ctx` | `AudioContext`（懒创建） |
| `A.ensure()` | 创建/恢复 ctx，返回 ctx 或 `null` |
| `A.running()` | `ctx.state === 'running'` |
| `A.noteOn(pitch, vel?, trackId?)` | 实时演奏按下（默认作用当前轨道），emit `live`，录音中触发 `recNoteOn` |
| `A.noteOff(pitch, trackId?)` | 松开，emit `live` |
| `A.allNotesOff()` | 松开全部（切八度 / 窗口失焦时调用） |
| `A.audition(pitch, vel?, ms?, trackId?)` | 定长试音（琴键试听、和弦试听、乐器选择试听） |
| `A.levels()` | 电平状态（供 `frame()` 与 `MX.tickMeters` 轮询） |
| `A.exportWav()` | 离线渲染下载 WAV，返回 `Promise<boolean>` |

### 4.10 订阅的事件

`audio.js` 只订阅两个：

```js
bus.on('project', () => { if (T.playing) buildEventsSoon(); });   // 播放中重建事件表
bus.on('project', () => { if (A.ctx) syncSoon(); });              // 60ms 防抖同步通道条
```

即：**任何** `project` 事件都会触发音频参数同步；播放中还会延迟 150 ms 重建事件表。没有订阅 `selection` / `ui` / `theme`。

---

## 5. 钢琴卷帘（pianoroll.js）

### 5.1 视图状态

```js
const view = {
  pxBeat: 56,    // 横向缩放：每拍像素（clamp 8..320）
  keyH: 13,      // 纵向缩放：每个半音行高（clamp 7..26）
  scrollX: 0,    // 横向滚动，单位 tick
  scrollY: 0,    // 纵向滚动，单位 px（相对 pitch 127 顶部）
};
```

坐标换算（模块内闭包函数）：

```js
pxTick() = view.pxBeat / PPQ
X(tick)  = (tick - view.scrollX) * pxTick()
Y(pitch) = (127 - pitch) * view.keyH - view.scrollY
tickAtX(x) = view.scrollX + x / pxTick()
pitchAtY(y) = 127 - Math.floor((y + view.scrollY) / view.keyH)
```

内容尺寸：宽 `(max(songEnd, clip.start+clip.len) + barTicks*4) * pxTick()`，高 `128 * keyH`。初始视野 `view.scrollY = (127-84)*keyH - 40`（约 C3–C6）。

### 5.2 手势与提交（编辑 → store → commit）

| 手势 | 触发 | store 调用 | commit label |
|---|---|---|---|
| 画笔写音符 | `tool==='draw'` + 空白处 `pointerdown`；或双击网格 | `S.clipForInput` → `MC.chordPitches` → 循环 `S.addNote` → `S.extendClip` → `S.commit` | `写入音符` |
| 画笔拖长 | 写入后拖动（`drag.mode='stretch'`） | 直接改 `n.l` + `S.extendClip`，拖动中 `bus.emit('project',{transient:true})` | 无（写入时已 commit） |
| 移动 | 命中音符主体拖动（`mode='move'`） | 改 `n.s` / `n.p`（受 `snapPitch` 约束） | `移动音符` |
| 调整长度 | 命中音符右缘（`hit.edge==='r'`，`mode='resize'`） | 改 `n.l`（下限 15） | `调整音符长度` |
| 复制拖动 | 移动中首次按住 Ctrl（`drag.dup`） | `S.addNote` 复制一份并改选副本 | `复制音符` |
| 框选 | `tool==='select'` + 空白拖动（`mode='marquee'`） | 只改 `S.sel.notes` + `emit('selection')` | 无 |
| 单选/加选 | 点击音符；Ctrl 切换；Shift 追加 | 改 `S.sel.notes` | 无 |
| 橡皮 | `tool==='erase'` 或**右键**（`mode='erase'`） | `S.removeNotes(clip, [id])`（按 `erasedIds` 去重） | `删除音符`（抬起时） |
| 切割 | `tool==='slice'`，抬起时分音符 | 原位截短 + `push` 右半段（`MC.nextId()`） | `切割音符` |
| 静音 | `tool==='mute'`（`mode='mute'`，可刷） | `n.m = true` / `delete n.m` | `静音音符` |
| 力度 | 力度区拖动（`mode='vel'`） | 命列音符（或选中列附近）`n.v = v` | `调整力度`（抬起时） |
| 琴键试听 | `prKeys` 按下/滑动 | `MC.audio.noteOn/noteOff` | 无 |
| 标尺定位 | 标尺点击/拖动（`mode='scrub'`） | `MC.transport.seek(snapTick(tick, true))` | 无 |
| 设置循环 | 标尺 **Shift**+拖动（`mode='loopset'`） | 改 `S.project.loop.start/end/on` + transient 事件 | `设置循环` |

细节：
- `placeNotes(tick, pitch, len, vel, select)` 是画笔与双击的公共路径，返回 `{clip, first, ids}`；写完调用 `MC.audio.audition(placed.first.p, S.ui.velocity, 280)`。
- `onGridUp` 在 move/resize 结束时会重新计算 `lo/hi` 并 `S.extendClip(drag.clip, lo, hi)`，再 commit —— 保证音符移出片段时片段自动变大。
- 橡皮/静音/移动都**先改数据、再 commit**，符合 AGENTS.md 约定。
- 中键（`e.button === 1`）在 `onGridDown` 直接 return（未实现平移）。
- `contextmenu` 被 `preventDefault()`，右键 = 橡皮。

### 5.3 吸附

```js
function snapTick(tick, alt) {
  const g = S.snapTicks();
  if (!g || alt) return Math.round(tick);     // Alt 临时关闭吸附；'off' 时 g=0
  return Math.round(tick / g) * g;
}
function snapPitch(p) {
  p = clamp(Math.round(p), 0, 127);
  if (S.ui.scaleLock) p = MC.snapToScale(p, S.project.key, S.project.scale);
  return p;
}
```

- 吸附网格由 `S.ui.snap`（`MC.SNAPS.id`）决定；`snapTicks()` 为 0 时 `transform` 类操作回落到 120（`g = S.snapTicks() || 120`）。
- 音高锁定由 `S.ui.scaleLock` 控制。
- 写入长度 = `S.ui.noteLen`（`#prLen` 下拉），力度 = `S.ui.velocity`（默认 100）。

### 5.4 画布绘制方式

四个 canvas，均通过 `MC.ui.fitCanvas(canvas)` 按 `devicePixelRatio` 设置位图尺寸并 `ctx.setTransform(dpr,0,0,dpr,0,0)`：

| 函数 | 目标 | 内容 |
|---|---|---|
| `drawKeys()` | `#prKeys` | 白/黑键、C 音标注、鼓组模式下显示 `MC.DRUMS[p]` 名称、`liveDown` 高亮、悬停高亮 |
| `drawRuler()` | `#prRuler` | 循环区（`loopFill` + `loop` 顶条 + 三角把手）、小节号与拍刻度、当前片段范围色条 |
| `drawGrid()` | `#prGrid` | 行背景（调外音 `rowOut`、主音 `rowRoot` 叠加）→ 细分/拍/小节竖线（按 `pxBeat` 决定细分密度：≥150 用 `beat/8`、≥80 用 `beat/4`、≥44 用 `beat/2`）→ 隔小节 `altBar` 底色 → 八度横线 → 幽灵音符 → 片段外 `shade` → 循环边界 → 音符（圆角矩形 + 力度明暗 + 音名/鼓名标签）→ 框选矩形 → 切割虚线 |
| `drawVel()` | `#prVel` | 小节线 + 25/50/75% 参考线 + 每音符力度柱（选中加顶条） |

- `redrawAll()`：`clampScroll()` → 四个 draw → 滚动条 `update()` → `updateEmptyHint()` → `PR.redrawPlayhead && …`。
- `redrawSoon()`：`requestAnimationFrame` 合流。
- 音符配色：`MC.mix(MC.mix(track.color, T.noteBase, 0.42 - v*0.3), '#ffffff', sel ? 0.18 : 0)`；静音用 `noteMuted`。
- 空态：`#prEmpty` 内 `.pe-card`，文案随「无轨道 / 空片段」两种变化。
- `ui.onResize(el.gridWrap, redrawAll)` 与 `ui.onResize('.pr-keys', drawKeys)`。

### 5.5 选择模型

- 音符选择是**当前片段内的 note.id 集合**（`S.sel.notes: Set<number>`）。切换片段会 `clear()`。
- 片段选择 `S.sel.clips: Set<number>`（编排区用），卷帘也会读它的并集判断高亮。
- `S.sel.trackId` / `S.sel.clipId` 决定"活动轨道/片段"，卷帘所有编辑都作用其上。
- `S.fixSelection()` 在数据变动后清理已消失的 id。

### 5.6 `MC.pianoroll` 公开 API

| 成员 | 说明 |
|---|---|
| `PR.init()` | 绑定 DOM、创建滚动条、注册事件（`project`/`selection`/`ui`/`theme`/`live`/`seek`） |
| `PR.redraw()` | 全量重绘 |
| `PR.zoomX(factor, centerX?)` | 以某点为锚横向缩放（`pxBeat` clamp 8–320） |
| `PR.zoomY(factor)` | 以视口中心为锚纵向缩放（`keyH` clamp 7–26） |
| `PR.zoomFit()` | 让当前片段/全曲填满宽度 |
| `PR.ensureVisible(tick)` | 播放跟随时确保 tick 在视野内 |
| `PR.tickToX(tick)` | tick → canvas x |
| `PR.gridMetrics()` | `{left, w}`（网格相对 `#pianoroll` 的偏移与宽度，供播放头定位） |
| `PR.cursor` | `{tick, pitch}`；鼠标在网格上移动时更新，`panels.js` 用它决定和弦/节奏写入位置 |

---

## 6. 编排区（arrange.js）

### 6.1 视图与布局

```js
const ROW_H = 64;                                   // 每条轨道固定行高
const view = { pxBeat: 30, scrollX: 0, scrollY: 0 }; // pxBeat clamp 4..200
```

- `X(tick)` 与 `tickAtX(x)` 同卷帘；行（lane）由 y 决定：`laneAt(y) = floor((y + scrollY) / ROW_H)`，越界返回 `-1`。
- 内容高 `tracks.length * ROW_H + ROW_H`（末尾留一行给「添加轨道」按钮）。
- 轨道头是 **DOM**（`.trk` 行，见 §7.1 与附录 A），通过 `#arrHeaders.style.transform = translateY(-scrollY)` 与画布同步滚动。
- 画布只画 `#arrRuler` 与 `#arrGrid`。

### 6.2 手势

| 手势 | 行为 | commit label |
|---|---|---|
| 单击片段 | 选中（`S.sel.clips` 单元素 + `S.sel.trackId` + `S.sel.clipId`，清空音符选择） | — |
| Ctrl/⌘+单击片段 | 切换该片段是否在多选中 | — |
| 拖动片段主体 | 平移（跨轨道拖也会移动，`dLane` 时把 clip 从源轨道 `splice` 到目标轨道 `push`） | `移动片段` |
| 拖动右缘（`edge==='r'`） | `len = max(beat/2, len + dTick)` | `调整片段长度` |
| 拖动左缘（`edge==='l'`） | 同时改 `start` 与 `len`（保持右端不动，最短 `beat/2`） | `调整片段长度` |
| 拖动中首次按住 Ctrl | 先 `S.cloneClip` 复制一份再拖副本 | `复制片段` |
| 空白拖动 | 框选（Shift 追加） | — |
| 双击片段 | `S.setActiveClip` → `MC.app.showBottomTab('pianoroll')` → `MC.pianoroll.zoomFit()` | — |
| 双击空白 | 在吸附位置新建一小节片段并选中 | `新建片段` |
| 右键片段 | 弹出上下文菜单（见下） | — |
| 标尺点击/拖动 | `MC.transport.seek(tick)`（**不吸附**） | — |
| 标尺 Shift+拖动 | 设置循环区间（对齐 `arrSnap`，最短 `barTicks()`），`loop.on = true` | `设置循环` |
| Ctrl+滚轮 | `AR.zoomX(±1.22, x)` | — |
| Shift+滚轮 | 横向滚动 | — |
| 滚轮 | 纵向滚动 | — |

吸附：`arrSnap(tick, alt)` 使用 `S.arrSnapTicks()`（`#arrSnap` 下拉：`bar`/`beat`/`grid`/`off`），Alt 临时关闭。

### 6.3 片段右键菜单（`ui.menu`）

`编辑音符`（`pencil`）· `重命名`（`cursor`，`ui.prompt`）· ─ · `复制`（`Ctrl+C`）· `创建副本`（`Ctrl+D`）· `在播放头处分割`（`Ctrl+E`）· ─ · `删除片段`（`Del`，`danger`）。这些项内部都会 `MC.commands.run(...)`，因此与快捷键共享逻辑。

### 6.4 轨道头（`renderHeaders()`，DOM）

每行结构：

```html
<div class="trk [sel] [dim]" style="--c:<color>; height:64px">
  <div class="trk-color"></div>                 <!-- 点击弹色板 popover -->
  <div class="trk-main">
    <div class="trk-row">                        <!-- row1 -->
      <span class="trk-ic">…</span>
      <span class="trk-name">轨道名（双击变 input）</span>
      <button class="trk-inst">乐器名（打开 instPicker）</button>
    </div>
    <div class="trk-row trk-row2">                <!-- row2 -->
      <button class="tb m [on]">M</button>
      <button class="tb s [on]">S</button>
      <input type="range" class="trk-vol" min=0 max=1 step=0.01>
    </div>
  </div>
  <div class="trk-meter"><i data-meter="<trackId>"></i></div>
</div>
```

底部固定追加一个 `.trk-add`（虚线按钮）→ `MC.commands.run('track.add')`。左上角 `.arr-corner` 内的 `#arrCount` 写 `N 条`。

修改类操作：换色 `S.commit('更换颜色')`、重命名 `S.commit('重命名轨道')`、M/S `S.commit('切换静音'/'切换独奏')`、音量 `input` → transient、`change` → `S.commit('调整音量')`。

### 6.5 `MC.arrange` 公开 API

`AR.init()`、`AR.redraw()`、`AR.zoomX(factor, centerX?)`、`AR.zoomFit()`、`AR.ensureVisible(tick)`、`AR.tickToX(tick)`、`AR.gridMetrics() → {left, w}`。

重绘策略：`project`（非 transient）与 `selection` → `redrawHeadersSoon()`（整表重建 DOM）；`project {transient:true}` 与 `seek` → `redrawSoon()`（只重绘画布）。

---

## 7. 混音台 / 素材库 / 属性面板（mixer.js、panels.js）

### 7.1 混音台（`MC.mixer`）

- 容器 `#mixer`（`.mixer`，`hidden` 由底部标签切换）。
- `stripFor(track)` 生成 `.strip`：
  - `.strip-name`（轨道名）、`.strip-inst`（乐器图标 + 名称）
  - `.strip-knobs`：3 个 `ui.knob` — `pan`（声像，-1..1，双击回 0）、`rev`（混响，0..1，双击回 `inst.rev`）、`dly`（延迟，0..1，双击归零）；`oninput` 改值 + transient，`oncommit` → `S.commit('调整声像/混响/延迟')`
  - `.strip-fader`：`.fader-scale`（`[1,0.8,0.6,0.4,0.1]` 刻度，用 `MC.fmtDb(p)`）＋ `ui.fader`（`track.vol`，`oncommit → S.commit('调整音量')`）＋ `.meter > i`
  - `.strip-db`（`MC.fmtDb(vol) + ' dB'`）
  - `.strip-btns` M/S
- `masterStrip()`：`.strip.master`（`主输出` + `Master` + 推子 + 双表），`oncommit → S.commit('调整主音量')`。
- `MX.render()` 全量重建（清空 `meters` Map）；`MX.tickMeters()` 由 `app.frame()` 每帧调用，用 `clipPath: inset(x% 0 0 0)` 画电平（`min(1, level*1.4)`）。
- 订阅：`project`（非 transient → render）、`selection`（render）。

### 7.2 乐器列表与选择器

- 素材库「乐器」页（`renderInstTab`）：搜索框 `.search` + 按 `MC.INST_CATS` 分组的 `.inst-item` 列表（图标、名称、`当前` 标签、两个 `.mini-btn`：试听 `play` / 新建轨道 `plus`）。
  - 单击 → 给当前轨道换音色（`S.commit('更换乐器')`）并试听；无轨道则 `S.addTrack(inst.id)`。
  - 双击 → 直接 `S.addTrack(inst.id)`。
  - 脚注：`点击乐器分配给当前轨道，双击新建轨道；全部音色由内置合成器实时生成。`
- `PN.instPicker(anchor, track, onPicked?)`：`ui.popover` + `.inst-picker`（3 列 `.ip-grid`），点击项 → `track.inst = inst.id` + `S.commit('更换乐器')` + `MC.audio.audition(60,100,500,track.id)`。轨道头 `.trk-inst` 与属性面板「乐器」按钮都调用它。

### 7.3 和弦库（素材库「和弦」页）

- 顶部 `.key-banner`：`MC.keyLabel(P.key, P.scale)` + 提示。
- 选项：`第七和弦` 开关（三和弦 / 七和弦）与八度 `2 / 3 / 4`（`chordOpts = { seventh:false, octave:3 }`）。
- `.chord-grid`：**7 个调内级数**（I–VII）卡片，由 `MC.buildChord(P.key, MC.harmonyScale(P.scale).steps, deg, chordOpts.seventh, chordOpts.octave, MC.useFlats(...))` 生成，显示 `roman` / `name` / `notes`；点击试听全部 `ch.pitches` 并 `insertChord`。
- 第 8 格是 `.chord-tip` 占位（文案 `写入位置：播放头 / 光标处`）。
- **内置进行 `PROG`（5 条）**：

| name | deg | sub |
|---|---|---|
| `I–V–vi–IV` | `[0,4,5,3]` | 流行金曲进行 |
| `I–vi–IV–V` | `[0,5,3,4]` | 50 年代经典 |
| `ii–V–I–VI` | `[1,4,0,5]` | 爵士 turnaround |
| `I–IV–I–V` | `[0,3,0,4]` | 布鲁斯骨架 |
| `vi–IV–I–V` | `[5,3,0,4]` | 伤感流行 |

- 写入逻辑：
  - `insertChord(pitches)`：起点 = `MC.pianoroll.cursor ? cursor.tick : MC.transport.tick`；长度 `max(noteLen*2, beatTicks())`；`S.insertNotes(tick, notes, '写入和弦')`。
  - `writeProgression(degs)`：起点按小节对齐，每个和弦一小节（`l = bar - 30`），一次性 `S.insertNotes(tick, all, '写入和弦进行')`，随后 `MC.app.showBottomTab('pianoroll')`。

### 7.4 节奏型（素材库「节奏」页，`GROOVES`，6 条）

`pat` 的键是**鼓键位**（36 底鼓 / 38 军鼓 / 42 闭镲 / 46 开镲 / 49 吊镲），值是 0–15 的 16 分步序号。

| name | sub | pat |
|---|---|---|
| `基础流行 4/4` | 底鼓 1·3 拍，军鼓 2·4 拍 | `36:[0,8] 38:[4,12] 42:[0,2,4,6,8,10,12,14]` |
| `四踩舞步` | 底鼓每拍，开镲反拍 | `36:[0,4,8,12] 38:[4,12] 42:[0,2,…,14] 46:[2,6,10,14]` |
| `嘻哈律动` | 懒散的后拍军鼓 | `36:[0,7,10] 38:[4,12] 42:[0,2,4,6,8,10,11,12,14]` |
| `摇滚驱动` | 八分底鼓推进 | `36:[0,2,8,10] 38:[4,12] 42:[0,2,…,14] 49:[0]` |
| `放克十六分` | 密集踩镲 + 幽灵军鼓 | `36:[0,6,10] 38:[4,12,15] 42:[0..15]` |
| `民谣刷奏` | 简洁的 6/8 感 | `36:[0,8] 38:[8,12] 42:[0,3,6,9,12,15]` |

`writeGroove(g)`：`stepLen = bar/16`，起点按小节对齐光标/播放头，重音步（`step % 4 === 0`）力度 110、其余 88，长度 `stepLen*0.9`，一次 `S.insertNotes(base, notes, '写入节奏型')`；轨道不是鼓组时 toast 警告但仍写入。

### 7.5 属性面板（`renderInspector`）

`PN.init()` 把 `#inspectorBody` 作为容器；`project`（非 transient）与 `selection` 都会触发重渲染。分区由 `sec(icon, title, badge?)` 构造（`.insp-sec > .insp-head + .insp-body`），滑杆由 `rowSlider(label, min, max, step, val, fmt, oninput, oncommit)` 构造（`.row > .lbl + .row-slider > input[type=range] + output`）。

| 场景 | 分区 | 字段 | 绑定 |
|---|---|---|---|
| 无选中轨道 | `工程`（`note`） | `速度` 40–240（`BPM`） | transient / `S.commit('调整速度')` |
| | `开始创作`（`sliders`） | 空态文案 | — |
| 有轨道 | `轨道`（`sliders`，badge=乐器名） | `名称`（input） | `S.commit('重命名轨道')` |
| | | `乐器`（`.btn.sm` → `PN.instPicker`） | `S.commit('更换乐器')` |
| | | `颜色`（`.swatches` 12 色） | `S.commit('更换颜色')` |
| | | `音量` 0–1（`MC.fmtDb`） | transient / `调整音量` |
| | | `声像` -1–1（`MC.fmtPan`） | transient / `调整声像` |
| | | `混响` 0–1（`MC.fmtPct`） | transient / `调整混响` |
| | | `延迟` 0–1（`MC.fmtPct`） | transient / `调整延迟` |
| | | `静音`/`独奏`（`.btn.sm.m/s`） | `切换静音` / `切换独奏` |
| | | `复制轨道`/`删除`（调 `MC.commands.run`） | — |
| 有片段 | `片段`（`layers`，badge=`N 个音符`） | `名称` | `S.commit('重命名片段')` |
| | | `位置`（stepper，按小节） | `S.commit('移动片段')` + `renderInspector()` |
| | | `长度`（stepper，按小节） | `S.commit('调整片段长度')` + `renderInspector()` |
| | | `副本`/`分割`/`删除` | `MC.commands.run` |
| 有选中音符 | `音符`（`piano`，badge=`N 个选中`） | 信息行：单音 `音名 · 力度 · 长度`；多音 `音域 C4 – G5` | — |
| | | `+8度` `-8度` `+半音` `-半音` | `S.transform('transpose', ±12/±1)` |
| | | `量化` `人性化` `连奏` | `S.transform(...)` |
| | | `静音切换` `删除` | `S.transform('mute')` / `MC.commands.run('edit.delete')` |

**无** 任何“Agent / AI”相关字段或分区。

---

## 8. 命令、快捷键、菜单、走带栏、状态栏、引导（commands.js、app.js）

### 8.1 命令注册机制

```js
const CMD = (MC.commands = { map: {}, menus: {} });
function reg(id, label, key, run, opts) {
  CMD.map[id] = Object.assign({ id, label, key, run }, opts || {});
}
CMD.run = function (id) {
  const c = CMD.map[id];
  if (!c) return;
  if (c.enabled && !c.enabled()) return;
  c.run();
};
```

`opts` 目前只用到 `{ enabled: () => boolean }`（`item()` 构建菜单时还会读可选的 `c.icon`，但当前没有任何命令设置 `icon`，因此菜单项左侧多为空白）。

注册总量 **66 条**（明细见 附录 B）。

### 8.2 快捷键派发（`KEYBINDS`，真实生效表）

`document.addEventListener('keydown')`：先 `isEditableTarget(e)` 过滤（`INPUT` / `SELECT` / `TEXTAREA` / `isContentEditable` 直接 return）；若 `S.ui.typing` 且无修饰键则走键盘演奏；再走方向键微调；最后查 `KEYBINDS`。

```js
const KEYBINDS = {
  'space': 'transport.toggle',
  'home': 'transport.toStart', 'end': 'transport.toEnd',
  'ctrl+z': 'edit.undo', 'ctrl+shift+z': 'edit.redo', 'ctrl+y': 'edit.redo',
  'ctrl+x': 'edit.cut', 'ctrl+c': 'edit.copy', 'ctrl+v': 'edit.paste',
  'ctrl+d': 'edit.duplicate', 'ctrl+a': 'edit.selectAll', 'ctrl+e': 'edit.split',
  'ctrl+q': 'note.quantize', 'ctrl+t': 'track.add', 'ctrl+s': 'file.save',
  'ctrl+o': 'file.open', 'ctrl+n': 'file.new', 'ctrl+r': 'file.exportWav',
  'ctrl+0': 'view.zoomFit', 'ctrl+up': 'note.octUp', 'ctrl+down': 'note.octDown',
  'delete': 'edit.delete', 'backspace': 'edit.delete',
  'f1': 'help.shortcuts', 'f5': 'view.browser', 'f6': 'view.inspector', 'f7': 'view.maximize',
  '=': 'view.zoomIn', '+': 'view.zoomIn', '-': 'view.zoomOut',
  'l': 'transport.loop', 'k': 'transport.metronome', 't': 'track.mute', 'r': 'transport.record',
  '`': 'transport.typing',
  'v': 'tool.select', 'b': 'tool.draw', 'e': 'tool.erase', 'x': 'tool.slice', 'm': 'tool.mute',
};
```

组合键字符串由 `comboOf(e)` 生成：`ctrl+` / `shift+` / `alt+` 前缀（`ctrl` 同时接受 `metaKey`）+ `e.key.toLowerCase()`（空格 → `'space'`）。

方向键（`handleArrows`，按 `S.ui.focus` 分流）：

- `focus==='pianoroll'`：`←/→` `S.transform('nudge', ∓g)`；`Shift+←/→` `S.transform('length', ∓g)`；`↑/↓` `transpose ±1`；`g = S.snapTicks() || 120`。
- 否则（`arrange`）：`←/→` 平移所有选中片段（`S.commit('移动片段', true)`）；`↑/↓` 在轨道间移动片段（同上）。

### 8.3 菜单内容（`CMD.buildMenus()`，每次打开重建）

| 菜单 | 条目（按顺序） |
|---|---|
| `file` | 新建工程 · 打开工程… · 保存工程文件 · ─ · 导出 WAV 音频… · 导出 MIDI 文件… · 导入 MIDI 文件… · ─ · 载入演示工程 |
| `edit` | 撤销 · 重做 · ─ · 剪切 · 复制 · 粘贴 · 创建副本 · 删除 · 全选 · ─ · 在播放头处分割 · 量化 · **音符处理 ▸** |
| `edit ▸ 音符处理` | 量化 · 人性化 · ─ · 连奏（填满缝隙） · 断奏（长度减半） · 时间反向 · 音高倒影 · ─ · 时值加倍 · 时值减半 · ─ · 高八度 · 低八度 · 升高半音 · 降低半音 · 力度 +10 · 力度 -10 |
| `view` | ☑显示 / 隐藏素材库 · ☑显示 / 隐藏属性面板 · 最大化编辑区 · ─ · ☑音阶高亮 · ☑音阶锁定 · ☑显示幽灵音符 · ☑播放跟随 · ─ · 横向放大 · 横向缩小 · 缩放到合适大小 · ─ · 切换深浅色主题 |
| `track` | 添加轨道 · 复制轨道 · 删除轨道 · ─ · 轨道上移 · 轨道下移 · ─ · ☑切换静音 · ☑切换独奏 |
| `transport` | 播放 / 暂停 · 停止 · 录音 · ─ · ☑循环播放 · ☑节拍器 · ─ · ☑录音预备拍 · ☑录音自动量化 · ─ · 回到开头 · 跳到结尾 · ─ · ☑电脑键盘演奏 |
| `tools` | 选择(V) · 画笔(B) · 橡皮(E) · 切割(X) · 静音(M)（`checked = S.ui.tool === id`） |
| `help` | 新手引导 · 键盘快捷键 · ─ · 关于 Music Composer III |

另：`CMD.noteToolsMenu(anchor)` 是工具栏「处理」按钮用的平面版（与上表 `音符处理` 子菜单同内容）。

菜单渲染：`ui.menu(items, x, y, anchor)` → `.menu`，项结构支持 `{label, icon, key, checked, disabled, danger, sub, action, sep, title, dot}`。

### 8.4 键盘演奏（键盘当钢琴）

```
KEYMAP = { a:0, w:1, s:2, e:3, d:4, f:5, t:6, g:7, y:8, h:9, u:10, j:11,
           k:12, o:13, l:14, p:15, ';':16 }
typingPitch(key) = 12 * (S.ui.octave + 1) + KEYMAP[key]
typingVel = 100（运行时可调）
```

- 开启：`` ` ``（`transport.typing`，`S.ui.typing`）→ 状态栏 `#stTyping` 徽标显示；关闭时 `MC.audio.allNotesOff()`。
- 键位语义：白键 `A S D F G H J K`；黑键 `W E T Y U`；高八度 `O L P ;`；`Z / X` 八度 −/+（clamp 1–7）；`C / V` 力度 −/+（clamp 20–127，步长 10）。
- `S.ui.octave` 默认 4 → `12*(4+1)=60` = C4 为 `a`。
- `keydown` 去重（`downKeys` Set + `e.repeat`），`keyup` 释放；`window blur` 清空并 `allNotesOff()`。
- 与快捷键的冲突处理：`typing` 开启时字母键**优先给演奏**（`e.preventDefault()` 后 return），因此 `V/B/E/X/M/T/L/K/R` 等单字母快捷键在演奏模式下不生效。

### 8.5 走带栏控件汇总（与 §1.5 对应）

| 控件 | 类型 | 绑定点 |
|---|---|---|
| 回到开头 / 播放暂停 / 停止 / 录音 | `[data-cmd]` → `transport.*` | `MC.transport` |
| 循环 / 节拍器 | `[data-cmd]` → `transport.loop` / `transport.metronome` | `S.project.loop.on` / `S.ui.metronome`，`.on` 类由 `syncTransport()` 同步 |
| `#lcdPos` `#lcdTime` | 文本 | `app.frame()` 每帧 |
| `#bpmBox` `#lcdBpm` `#btnTap` | 拖动/双击/滚轮/TAP | `wireBpm()` |
| `#selTimeSig` `#selKey` `#selScale` | select | `fillSelects()` |
| `#masterVol` `#masterMeter` `#masterDb` | 滑杆/电平/文本 | `boot()` + `frame()` |

`syncTransport()` 还在 `#app` 上切 `.playing` / `.recording` 类（驱动按钮配色与暂停图标切换）。

### 8.6 状态栏字段

| id | 写入方 | 内容 |
|---|---|---|
| `#stHint` | `app.setHint(text)`；`boot()` 结尾写死一条提示 | 操作提示 |
| `#stCursor` | `app.setCursorInfo(text)`；卷帘 `updateCursorInfo` 写 `fmtPos(tick) + ' · ' + noteName(p)`；离开网格清空 | 光标位置 |
| `#stSel` | `updateSelInfo()` | `已选 N 个音符` / `已选 N 个片段` / 空 |
| `#stTyping` | `updateSelInfo()` 的 `stTyping.hidden = !S.ui.typing` | `键盘演奏 开` |
| `#stAudio` | `wireAudioUnlock()` | `音频待启动` → `点击任意处启用音频` → `音频就绪`（`.st-on`） |

### 8.7 帮助对话框与新手引导

- `app.showShortcuts()`：`ui.modal`（宽 660）内 `.help-grid`，6 个 `.help-sec`：走带 / 编辑 / 工具 / 音符微调 / 视图 / 键盘演奏（` 开启）。每行 `.help-row` = 说明 + `<kbd>`。
- `app.showAbout()`：`.about` 卡片（logo、标题、副标题、6 条特性 `li`），按钮「开始创作」。
- `app.startTour(force)`：6 步（顺序即 `TOUR` 数组）：

| # | `sel` | title | pos |
|---|---|---|---|
| 1 | `#transport` | 走带控制 | bottom |
| 2 | `#arrange` | 编排区 | bottom |
| 3 | `#pianoroll` | 钢琴卷帘 | top |
| 4 | `#browser` | 素材库 | right |
| 5 | `#inspector` | 属性面板 | left |
| 6 | `.tbtn-rec` | 准备好了就开始吧 | bottom |

### 8.8 `MC.app` 公开 API

| 成员 | 说明 |
|---|---|
| `app.showBottomTab(name)` | `'pianoroll'` \| `'mixer'`；切标签、`hidden`、工具条显隐、`#prZoomGroup`/`#prClipInfo` 可见性、必要时 `MC.pianoroll.redraw()` |
| `app.setCursorInfo(text)` | 写 `#stCursor` |
| `app.setHint(text)` | 写 `#stHint` |
| `app.showShortcuts()` | 快捷键对话框 |
| `app.showAbout()` | 关于对话框 |
| `app.startTour(force)` | 新手引导（`#notour` 直接 return） |

---

## 9. MIDI 导入导出（midi.js）

### 9.1 导出 `MC.midi.export()`（无快捷键，菜单 `导出 MIDI 文件…`）

- 格式 **1**（多轨）；`MThd` 长度 6，`format = u16(1)`，`ntrks = tracks.length`，**`division = PPQ = 480`**。
- 第 0 轨为全局 meta：`FF 51 03`（`Math.round(60000000 / bpm)`）、`FF 58 04`（`timeSig[0]`、`round(log2(timeSig[1]))`、24、8）、`FF 2F 00`。
- 每条轨道一个 `MTrk`：
  - `FF 03 <len> <trackName>`（音序名）
  - `C0|ch <inst.gm & 0x7f>`（音色）
  - 每个非静音音符：`90|ch p v`（on）+ `80|ch p 64`（off，力度固定 64），按绝对 tick 排序后写变长 delta（`vlq`）
  - `FF 2F 00`
- 通道分配：`inst.drums` → **9**；否则 `Math.min(15, tracks.length) === 9 ? 15 : Math.min(15, tracks.length)`（`tracks` 含第 0 轨 meta，故首条实际轨道通常落到 ch 1）。
- 文件名 `MC.safeFileName(name) + '.mid'`，MIME `audio/midi`；空工程 toast `工程里还没有内容，无法导出`。

### 9.2 导入 `MC.midi.import()`

- `MC.pickFile('.mid,.midi,audio/midi')` → `Uint8Array` → `parseMidi(buf)` → `S.load(proj)` → toast `已导入：<文件名>`。
- 解析能力：
  - 校验 `MThd`（`0x4d546864`）；`division & 0x8000`（SMPTE）**不支持**，返回 `null`。
  - `scale = PPQ / division`，把所有 tick 换算到内部 480。
  - 支持 running status；跳过 `F0/F7` 系统专用；`FF 51` 读 tempo 为 bpm（2 位）；`FF 03` 读轨名（最多 30 字节，按字节截取，**不处理多字节编码**）；`FF 2F` 结束。
  - 音符配对：`active[ch:pitch]` 用 **FIFO（`shift()`）** 配对 note-on / note-off，保证同音重复不出错；`s = 绝对 tick`、`l = max(1, off - on)`、保留 `v`、`ch`。
  - 按通道拆分成多条轨道：`+ch === 9` → 名 `鼓组`、`inst:'drums'`；否则名 `MIDI 通道 N`、`inst:'piano'`。
  - 每个通道**只生成一个片段**：`start = 0`，`len = max(一小节, ceil(maxEnd / 一小节) * 一小节)`，音符 `s` 直接落在片段内（`l ≥ 15`）。
- 结果工程：`S.newProject()` 基础上 `name = '导入的 MIDI'`、`bpm = clamp(bpm, 30, 300)`、`tracks = outTracks`（**缺少 id/color/vol/…，由 `normalize()` 补齐**）。
- 局限（扩展时需注意）：不保留原曲的小节/片段结构、不解析 velocity 曲线、不映射 GM 音色到 `MC.INSTRUMENTS`（除鼓组外一律钢琴）、不读拍号（仍为 4/4）、不做多轨时间对齐以外的偏移处理。

---

## 10. 现有缺口与 Agent 扩展蓝图

### 10.0 事实基线（先明确"现在没有什么"）

| 能力 | 现状 |
|---|---|
| 网络层 | **零**。全仓库无 `fetch` / `XMLHttpRequest` / `WebSocket` / `EventSource`；无 `http(s)://` 请求 |
| 后端 | **无**。纯静态，`file://` 直接打开即可运行 |
| 持久化 | 仅 `localStorage`（`mc3.project` / `mc3.prefs`），无 IndexedDB、无服务器 |
| AI / Agent | **无** `MC.agent`、无侧栏、无对话 UI、无 prompt、无模型调用 |
| 批量事务 | **无**：`S.commit` 是唯一提交入口，没有 `beginBatch/endBatch`，`S.addTrack` 会**自行 commit** |
| 预览机制 | **无**：任何修改直接落到 `S.project` |
| 版本号 | JSON 导出**无** `version` / `schema` 字段 |
| 历史事件订阅 | `history` 事件无人监听（撤销按钮的 `enabled` 只在建菜单时求值） |

### 10.1 (a) 「编曲 Agent」侧栏需要新增的内容

#### 10.1.1 功能需求拆解

| 需求 | 实现要点 |
|---|---|
| 聊天式 brief 输入 | `.agent-log`（滚动消息区）+ `textarea#agentBrief` + 发送按钮；`Enter` 发送、`Shift+Enter` 换行；历史只存内存（或 `MC.prefs` 不存，避免 localStorage 膨胀） |
| 模式选择器（独立作曲 / 辅助润色 / 指定音轨编辑） | `<select id="agentMode">`，值建议 `compose` / `refine` / `track`；不同模式决定 payload 里带不带 `selection` 与 `targetTrackId` |
| 目标轨道选择器 | `<select id="agentTrack">`，选项来自 `S.project.tracks`（`value = track.id`），仅在 `mode === 'track'` 时启用；选中变化时 `S.selectTrack(id)` 以保持界面一致 |
| 结果预览 | `#agentPreview` 内列出待创建/修改的轨道·片段·音符数（`.agent-diff` 行）；可点条目定位（`S.setActiveClip`） |
| 接受 / 拒绝 | 两个 `.btn`：`接受`（`primary`）→ 提交一次撤销；`拒绝` → 回滚快照 |
| 运行状态 | 按钮 loading（`.btn:disabled` 已有样式）、`ui.toast` 报错、取消按钮（AbortController） |

#### 10.1.2 DOM 插入位置（**必须照做**）

`#workspace` 是 flex 容器，现有 3 个子项：`#browser`、`#center`、`#inspector`。**不要**给 `.app` 加第 5 行（会破坏 `grid-template-rows` 的 4 行契约），也**不要**指望 `grid-template-areas`（不存在）。

推荐：在 `index.html` 中紧接 `#inspector` 的 `</aside>` 之后、`#workspace` 的 `</div>` 之前插入：

```html
<!-- 右侧：编曲 Agent -->
<aside class="side-panel right agent-panel" id="agent" aria-label="编曲 Agent">
  <div class="side-head">
    <span class="side-title"><svg class="ic"><use href="#i-wand"/></svg>编曲 Agent</span>
    <button class="icon-btn sm" id="agentClose" data-tip="收起面板"><svg class="ic"><use href="#i-x"/></svg></button>
  </div>
  <div class="side-body" id="agentBody">
    <div class="agent-log" id="agentLog"></div>
    <div class="agent-form">
      <div class="row">
        <span class="lbl">模式</span>
        <select id="agentMode">
          <option value="compose">独立作曲</option>
          <option value="refine">辅助润色</option>
          <option value="track">指定音轨编辑</option>
        </select>
      </div>
      <div class="row">
        <span class="lbl">目标轨</span>
        <select id="agentTrack"></select>
      </div>
      <textarea id="agentBrief" class="agent-brief" rows="4"
                placeholder="描述你想要的音乐，例如：8 小节、C 大调、90 BPM 的暖色钢琴 + 弦乐铺底，情绪克制"></textarea>
      <div class="btn-row">
        <button class="btn sm primary" id="agentRun">生成</button>
        <button class="btn sm" id="agentCancel" disabled>取消</button>
      </div>
    </div>
    <div class="agent-preview" id="agentPreview" hidden>
      <div class="insp-head">待应用结果 <span class="insp-badge" id="agentPreviewBadge"></span></div>
      <div class="agent-diff" id="agentDiff"></div>
      <div class="btn-row">
        <button class="btn sm primary" id="agentAccept">接受</button>
        <button class="btn sm" id="agentReject">拒绝</button>
      </div>
    </div>
  </div>
  <div class="side-foot" id="agentFoot">本地模型 · 127.0.0.1</div>
</aside>
```

如果要放在底部面板（备选），需在 `#bottomTabs` 加 `<button class="tab" data-tab="agent">`，并**修改 `app.showBottomTab`**（它现在硬编码了 `#pianoroll` 与 `#mixer` 两个 id），建议改成映射：

```js
app.showBottomTab = function (name) {
  S.ui.bottomTab = name;
  $$('#bottomTabs .tab').forEach(t => t.classList.toggle('on', t.dataset.tab === name));
  const panels = { pianoroll: '#pianoroll', mixer: '#mixer', agent: '#agentBottom' };
  for (const k in panels) $(panels[k]).hidden = (k !== name);
  …
};
```

#### 10.1.3 脚本与命令接线

1. 新建 `js/agent.js`，IIFE 风格挂 `MC.agent`；在 `index.html` 中**放在 `commands.js` 之后、`app.js` 之前**（这样 `app.js` 的 `boot()` 能调用 `MC.agent.init()`）。
2. 在 `app.boot()` 的 `MC.panels.init();` 之后加一行 `MC.agent && MC.agent.init();`（放在 `wireProject()` 之前即可，此时 `S.project` 已就绪）。
3. 新增命令（在 `commands.js` 里 `reg`，以进入快捷键/菜单体系）：

```js
reg('view.agent', '显示 / 隐藏编曲 Agent', 'F8', () => {
  const el = document.getElementById('agent');
  const hidden = el.style.display !== 'none';
  el.style.display = hidden ? 'none' : '';
  MC.prefs.set('agent', hidden ? false : true);
});
reg('agent.run', '向编曲 Agent 发送 brief', 'Ctrl+Enter', () => MC.agent.run());
```
并把 `item('view.agent')` 加进 `buildMenus().view`，把 `'f8': 'view.agent'` 加进 `KEYBINDS`。

4. 面板开合偏好：沿用 `MC.prefs`（键名建议 `agent`），在 `boot()` 末尾恢复，写法与 `browser` / `inspector` 完全一致。

#### 10.1.4 视觉规范（**必须复用现有变量与类**，不要新增硬编码颜色）

- CSS 变量（`css/base.css`）：`--bg-0..--bg-5`、`--line`、`--line-2`、`--text` / `--text-2` / `--text-3`、`--accent` / `--accent-2` / `--accent-bg`、`--playhead`、`--ok`、`--mute`、`--solo`、`--rec`、`--shadow`、`--thumb`、`--r` / `--r-sm`、`--h-menubar` / `--h-transport` / `--h-status`、`--font` / `--mono`。
- 语义类：`.side-panel` / `.side-panel.right` / `.side-head` / `.side-title` / `.side-body` / `.side-foot`、`.panel` / `.panel-head` / `.panel-title` / `.panel-hint`、`.btn`（`.sm` `.primary` `.danger` `.ghost`）、`.icon-btn`（`.sm` `.on`）、`.seg` / `.seg-btn`、`.row` / `.lbl` / `.row-slider` / `output`、`.btn-row`、`.insp-sec` / `.insp-head` / `.insp-badge` / `.insp-body` / `.insp-empty`、`.list-group`、`.prog-item` / `.prog-main` / `.prog-name` / `.prog-sub`、`.empty-note`、`.field`、`.check`、`kbd`、`.toast` / `.tooltip` / `.menu` / `.modal`。
- 自定义属性约定：组件主色用 `--c`（见 `.trk`、`.strip`、`.knob`、`.swatch`、`.fader`）；range 填充用 `--fill`；推子位置用 `--t`；刻度位置用 `--p`。
- 提示：任何元素加 `data-tip="标题"` + 可选 `data-desc="说明"` + 可选 `data-key="快捷键"` 就会自动获得 tooltip（`widgets.js` 全局委托，延迟 420ms）。
- 新 CSS 应追加到 `css/components.css` 末尾（不要改 `base.css` 的变量集，否则两套主题都要同步），并在 `@media (max-width:1360px)` / `(max-width:1180px)` 里补窄屏规则。
- 新增面板宽度若改变三栏比例，记得 `#workspace` 的 `gap:1px` + `background: var(--line)` 是用背景色当分隔线，别给新面板加 `border`。
- 图标：只能用 `icons.js` 里已有的名字（`#i-wand`、`#i-x`、`#i-help`、`#i-note` 等）；新增图标要往 `MC.ICONS` 里加 symbol。

### 10.2 (b) 后端连接层（`MC.agent` + 本地 Rust 宿主）

**现状**：完全本地、无服务器。`file://` 下 `fetch` 的 `Origin` 为 `null`，本地宿主必须显式放开 CORS。

建议模块骨架（`js/agent.js`）：

```js
MC.agent = {
  host: MC.prefs.get('agentHost', 'http://127.0.0.1:8765'),
  online: false,
  async health() { /* GET /health → {ok, model, version} */ },
  async plan(req) { /* POST /v1/plan → 结构化编排结果 */ },
  async run() { /* 组装 brief → plan → 预览 → 用户接受 */ },
  init() { /* 渲染面板、绑定事件、恢复偏好 */ },
};
```

请求约定（建议）：

```jsonc
// POST /v1/plan
{
  "version": 1,
  "mode": "compose",              // compose | refine | track
  "brief": "8 小节 C 大调 90BPM 暖色钢琴 + 弦乐",
  "targetTrackId": null,           // mode === 'track' 时给
  "project": {                     // 精简投影，别把整个工程发给模型
    "name": "…", "bpm": 120, "timeSig": [4, 4], "key": 0, "scale": "major",
    "barTicks": 1920, "ppq": 480, "songEnd": 15360,
    "tracks": [{ "id": 7, "name": "电钢琴", "inst": "epiano", "clips": [
      { "id": 9, "start": 0, "len": 7680, "notes": [{"p":60,"s":0,"l":480,"v":96}] }] }]
  },
  "selection": { "trackId": 7, "clipId": 9, "noteIds": [], "clipIds": [] }
}

// 200 OK
{
  "version": 1,
  "summary": "8 小节，C 大调，I–V–vi–IV",
  "tracks": [{
    "name": "钢琴", "inst": "piano",
    "clips": [{ "start": 0, "len": 15360, "name": "主歌",
                "notes": [{ "p": 60, "s": 0, "l": 480, "v": 96 }, …] }]
  }],
  "patches": [                     // mode==='refine'/'track' 时使用
    { "clipId": 9, "op": "replaceNotes", "notes": [ … ] }
  ]
}
```

约束与注意事项：

- **CORS**：宿主需返回 `Access-Control-Allow-Origin: *`、`Access-Control-Allow-Headers: content-type`，并处理 `OPTIONS` 预检（`file://` 场景 `Origin: null`）。
- **不要发完整工程**：`project.tracks[].clips[].notes` 可能上万条；建议先 `structuredClone` 投影（去掉 `id` 之外的冗余），或只发 `summary` + 选中片段。
- **超时与取消**：`AbortController` + 30s 超时；取消按钮调用 `abort()`。
- **流式**：如需逐字输出，用 `fetch` + `ReadableStream` 读 SSE（`text/event-stream`），不要用 `EventSource`（无法带 body）。
- **健康检查**：`boot()` 后 `setTimeout(health, 800)`；离线时面板显示 `.side-foot` 文案"未连接本地宿主"，`#agentRun` 禁用（`.btn:disabled` 已支持）。
- **地址可配**：`MC.prefs.set('agentHost', …)`，默认 `http://127.0.0.1:8765`；Rust 侧建议 axum/actix + `tower-http::cors`。
- **安全**：只允许 `127.0.0.1`；响应必须过前端校验（见 §10.3），绝不 `eval`，绝不直接 `innerHTML` 渲染模型输出（用 `textContent`，`MC.h(..., {text})` 已安全）。

### 10.3 (c) Agent 结果如何合入 store（含撤销）

#### 现有可用函数（照抄签名）

| 函数 | 签名 | 自动 commit | 备注 |
|---|---|---|---|
| `S.addTrack` | `(instId, name) → track` | ✅ `'添加轨道'` | **每次调用产生一个撤销步** |
| `S.addClip` | `(track, start, len, name) → clip` | ❌ | 纯 push |
| `S.addNote` | `(clip, p, s, l, v) → note` | ❌ | `s` 相对片段 |
| `S.insertNotes` | `(tick, notes, label) → count` | ✅ `label` | 只写**当前活动轨道**，会自动 `clipForInput` 找/建片段 |
| `S.clipForInput` | `(track, tick) → clip` | ❌ | 决定写入哪个片段 |
| `S.extendClip` | `(clip, from, to)` | ❌ | 片段扩容（按小节对齐） |
| `S.cloneClip` | `(c) → clip` | ❌ | 深拷贝并重建 id |
| `S.transform` | `(kind, arg) → boolean` | ✅ | 只作用于**当前片段** |
| `S.fixSelection` | `()` | ❌ | 变更后修复选择 |
| `S.commit` | `(label, merge?)` | — | 唯一提交入口 |
| `S.load` | `(proj)` | 清空历史 | 整体替换（会丢撤销栈，慎用） |

#### 缺失的函数（必须补，否则集成会很难看）

1. `S.beginBatch()` / `S.endBatch(label)` —— 一次撤销覆盖整批修改。
2. `S.addClips(track, clips[])` —— 批量放片段（不 commit）。
3. `S.removeClip(clipId)` —— 按 id 删单个片段（现在只能 `removeClips([id])` 后手动 commit）。
4. `S.replaceClipNotes(clipId, notes)` —— **原子替换**某片段的全部音符（Agent 润色最常用；现在的 `S.insertNotes` 是"追加到活动片段"）。
5. `S.applyTrackPatch(trackId, {vol,pan,rev,dly,name,inst,color})` —— 批量改轨道参数并合成一个撤销步。
6. `S.normalizePartial(obj)` —— 把后端 JSON 校验/夹取成合法 note/clip/track（当前 `normalize` 是私有的，且只吃整包 project）。
7. `S.previewLayer()` / `S.clearPreview()` —— 可选的"影子预览"（若不用快照法）。
8. `S.clearHistory()`——已有等价行为（`S.load` 内），但无独立导出。

#### 推荐集成路径 A：**最小改动 + 单步撤销**（立刻可用）

利用 `S.commit` 的语义（它把 `S.saved`——即上一次提交的完整快照——压栈一次），只要**绕过 `S.addTrack` 内部的 commit**，就能把整份 Agent 结果合并成一个撤销步：

```js
function applyAgentResult(result) {
  const P = MC.store;
  const tracksBefore = P.project.tracks.slice();          // 仅用于失败回滚
  try {
    for (const t of result.tracks) {
      const instId = MC.INST[t.inst] ? t.inst : 'piano';   // 校验！未知音色回落 piano
      const track = {
        id: MC.nextId(),                                   // 前端分配 id，忽略后端 id
        name: String(t.name || 'Agent 轨道').slice(0, 40),
        inst: instId, color: nextColorLike(), vol: 0.7, pan: 0,
        rev: MC.INST[instId].rev, dly: 0, mute: false, solo: false, clips: [],
      };
      P.project.tracks.push(track);                        // 不用 S.addTrack（它会 commit）
      for (const c of (t.clips || [])) {
        const clip = {
          id: MC.nextId(), name: String(c.name || '').slice(0, 40),
          start: Math.max(0, Math.round(c.start || 0)),
          len: Math.max(1, Math.round(c.len || P.barTicks())),
          notes: (c.notes || []).map(n => ({
            id: MC.nextId(),
            p: MC.clamp(Math.round(n.p), 0, 127),
            s: Math.round(n.s || 0),
            l: Math.max(1, Math.round(n.l || 120)),
            v: MC.clamp(Math.round(n.v || 100), 1, 127),
            ...(n.m ? { m: true } : {}),
          })),
        };
        track.clips.push(clip);
      }
    }
    P.fixSelection();
    P.commit('Agent 编曲');        // ← 唯一一次提交 = 唯一一个撤销步
    MC.bus.emit('selection');      // 让面板/编排区刷新
    return true;
  } catch (e) {
    P.project.tracks = tracksBefore;   // 失败回滚（不产生撤销步）
    P.fixSelection();
    MC.bus.emit('project'); 
    return false;
  }
}
```

**注意**：`nextColorLike()` 内部依赖的 `store.js` 私有 `nextColor()` / `COLOR_ORDER` 未导出，需在 `store.js` 里新增 `S.nextColor = nextColor;`（1 行）或自行按 `MC.TRACK_COLORS` 去重挑色。

#### 推荐集成路径 B：**预览 / 接受 / 拒绝**（不新增 store API 也能做）

```js
let pending = null;                   // { snapshot: string, result }

function previewAgent(result) {
  pending = { snapshot: JSON.stringify(MC.store.project), result };
  applyAgentResult(result);           // 直接改内存，但【不 commit】
  MC.bus.emit('project');             // 只做 transient 级重绘，视图立即可见
}

function acceptAgent() {
  if (!pending) return;
  MC.store.commit('Agent 编曲');      // 此时才产生撤销步 + 触发自动保存
  pending = null;
}

function rejectAgent() {
  if (!pending) return;
  MC.store.project = JSON.parse(pending.snapshot);   // 回滚到预览前
  MC.store.fixSelection();
  MC.bus.emit('project', { restored: true });
  MC.bus.emit('selection');
  pending = null;                     // S.saved 未变，因此不留撤销痕迹
}
```

风险：预览期间若用户又做了别的编辑，`reject` 会把那些编辑一并丢掉。可接受（Agent 预览通常很短），但要在 UI 上禁用编辑或明确提示。

#### 推荐集成路径 C：**新增小 API，长期最干净**

在 `store.js` 末尾追加（不影响现有行为）：

```js
/* ---- 批量事务：一次撤销覆盖多步修改 ---- */
let batchDepth = 0, batchBase = '';
S.beginBatch = function () {
  if (batchDepth++ === 0) batchBase = S.saved;
};
S.endBatch = function (label) {
  if (--batchDepth > 0) return;
  const cur = JSON.stringify(S.project);
  if (cur !== batchBase) {
    S.undoStack.push({ state: batchBase, label: label || 'Agent 编曲', time: Date.now() });
    if (S.undoStack.length > MAX_UNDO) S.undoStack.shift();
    S.redoStack.length = 0;
    S.saved = cur;
    S.unsaved = true; autosave();
    bus.emit('history');
  }
  batchDepth = 0;
  bus.emit('project');
};

/* ---- 原子替换片段音符 ---- */
S.replaceClipNotes = function (clipId, notes) {
  const f = S.findClip(clipId);
  if (!f) return 0;
  f.clip.notes = notes.map(n => S.makeNote(
    clamp(Math.round(n.p), 0, 127), Math.round(n.s || 0),
    Math.max(1, Math.round(n.l || 120)), clamp(Math.round(n.v || 100), 1, 127)));
  const span = spanOf(f.clip, f.clip.notes);
  if (isFinite(span[0])) S.extendClip(f.clip, span[0], span[1]);
  return f.clip.notes.length;
};

/* ---- 导出取色器，供 agent 使用 ---- */
S.nextColor = nextColor;
```

然后 `S.addTrack` 的 `S.commit('添加轨道')` 应改成 `if (!batchDepth) S.commit('添加轨道');`，否则批量里仍会多出多个撤销步。

#### 结果校验清单（后端数据不可信）

1. `inst` ∈ `Object.keys(MC.INST)`，否则 `'piano'`。
2. `p` 取整并 clamp 0–127；鼓轨道建议再校验是否在 `MC.DRUMS` 已知键位内（否则会落到"短促敲击"分支）。
3. `l ≥ 1`（建议 `≥ 15`），`v` 1–127，`s` 允许负但通常应 `≥ 0`。
4. `start ≥ 0`，`len ≥ barTicks()/4`，且 `start + len ≤ 上限`（防止一条 10 亿 tick 的片段把 `songEnd()` 撑爆，进而让 `contentWidth()` 把卷帘缩放拉到底）。
5. 音符绝对时间 `start + s + l` 不应超过片段 `len`（否则会在卷帘里被"片段外调暗"遮住，虽然 `S.extendClip` 会扩，但批量时最好显式扩）。
6. 单次结果音符总数设上限（如 20000）与轨道数上限（如 24），超出拒绝并提示。
7. 不接受 `id` 字段；不接受 `m` 之外的未知字段（会被 `JSON.stringify` 带进快照，虽然无害但会污染 diff）。

### 10.4 集成后需要同步的其它位置

| 位置 | 改动 |
|---|---|
| `index.html` `<script>` 列表 | 加 `<script src="js/agent.js"></script>`（在 `commands.js` 之后、`app.js` 之前） |
| `app.boot()` | 加 `MC.agent.init()`；加 `MC.prefs` 恢复面板显隐 |
| `commands.js` | 新增 `view.agent`（F8）与 `agent.run`（Ctrl+Enter）命令；菜单 `view` 增加条目；`KEYBINDS` 增 `f8` |
| `app.showShortcuts()` | 「视图」段补一行 `编曲 Agent: F8` |
| `css/components.css` | 追加 `.agent-panel` / `.agent-log` / `.agent-form` / `.agent-brief` / `.agent-diff` 样式 |
| `AGENTS.md` | 结构表补 `js/agent.js`；约定段补"网络请求只允许 `MC.agent`" |
| `store.js` | 按需新增 `beginBatch/endBatch`、`replaceClipNotes`、`nextColor` 导出 |

### 10.5 已知怪癖（改造时容易踩）

1. `bus.on('history')` **没有任何订阅者**：如果 Agent 面板要显示"可撤销"，需要自己 `bus.on('history', …)`。
2. `S.commit` 在无变化时**仍会 emit `project`**，任何监听 `project` 的面板都会重渲染 —— 高频调用会造成无谓重绘。
3. `pianoroll` 的 `ui` 监听写法是 `if (!a || a.key !== 'snap') redrawSoon();`（吸附变化**不**重绘，其余都重绘），语义与字面相反，改动前先读源码。
4. `S.ui.noteLen` 的 `change` 处理是**直接赋值**（`S.ui.noteLen = +selLen.value;`），不发事件、不入撤销栈 —— 这是有意为之（纯 UI 状态）。
5. `app.frame()` 每帧调用两次 `MC.audio.levels()`（一次在 `MC.mixer.tickMeters()` 内，一次在主表），会重复做 FFT 读取。
6. `#prVelVal`（HTML id）在 JS 里对应 `el.velVal`；力度拖动时写入 `textContent`，但没有复位逻辑（会保留上次数值）。
7. 卷帘 `drag.mode` 有 `'stretch' | 'move' | 'resize' | 'marquee' | 'erase' | 'slice' | 'mute' | 'vel' | 'keys' | 'scrub' | 'loopset'`，编排区复用同一变量名 `drag.mode`（不同模块各自闭包，互不干扰）。
8. `AR.redrawPlayhead` / `PR.redrawPlayhead` 在代码里以 `&&` 方式调用，但**从未被赋值** —— 播放头实际由 `app.frame()` 的 `placePlayhead` 驱动，若新增视图需要自己实现同类逻辑。
9. `MC.loadDemo()` 结束时会 `S.commit('载入演示工程')` 随后清空 `undoStack` / `redoStack`，因此演示工程"载入不可撤销"。
10. `S.commit` 的 merge 判定依赖 `label` 字符串完全相等与 <900ms 间隔，Agent 批量操作**不要**传 `merge=true`，否则可能与用户的 `移动音符` 等操作意外合并。

---

## 11. 文件写入约定与验证

### 11.1 `AGENTS.md` 约定摘要（本项目"宪法"）

1. **纯静态**：HTML + CSS + 原生 JS；**无构建步骤、无外部依赖、无 npm 包**；必须能 `file://` 直接打开运行。
2. **全局命名空间** `window.MC`；每个模块是一个 IIFE（`(function () { 'use strict'; … })();`），把公开面挂到 `MC.store` / `MC.ui` / `MC.transport` 等。
3. **时间单位统一为 tick**，`MC.PPQ = 480`；**音符位置相对片段起点（`note.s`），片段位置为绝对 tick（`clip.start`）**。
4. **模块通信只走事件总线** `MC.bus`，事件名固定：`project`（拖动中带 `{transient:true}`）、`selection`、`ui`、`transport`、`seek`、`history`、`saved`、`theme`、`live`。
5. **撤销模型**：先直接改数据，再调 `S.commit(label)`；连续微调传 `merge=true` 合并为一步。**不要**在未改动的路径上调用 commit。
6. **颜色双轨制**：canvas 用 `core.js` 的 `THEMES`（`MC.theme.c`，深/浅两套，键必须两边都加）；DOM 用 `base.css` 的 CSS 变量。禁止硬编码新颜色。
7. **坐标与缩放**：钢琴卷帘与编排区各自维护 `{pxBeat, scrollX, scrollY}` 视图状态；canvas 一律经 `ui.fitCanvas` 按 `devicePixelRatio` 缩放。
8. **写大文件用编辑器/写文件工具，不要用 shell heredoc**（本机环境容易截断）。

### 11.2 验证命令

**语法检查**（逐文件 `node --check`）：

```bash
# AGENTS.md 里的写法（bash / Git Bash / WSL）
for f in js/*.js; do node --check "$f"; done
```

```powershell
# Windows PowerShell 等价写法（本机默认 shell）
Get-ChildItem js\*.js | ForEach-Object { node --check $_.FullName }
```

**无头浏览器截图**（跳过新手引导）：

```powershell
"C:\Program Files\Google\Chrome\Application\chrome.exe" --headless=new `
  --window-size=1600,900 --screenshot=out.png --virtual-time-budget=4000 `
  "file:///D:/Music%20Composer%20iii/index.html#notour"
```

- `#notour` 会命中 `app.startTour` 首行的 `location.hash.indexOf('notour') >= 0`，即使 `force=true` 也跳过，避免引导遮罩挡住截图。
- 截图前建议 `--virtual-time-budget` ≥ 4000，让 `requestAnimationFrame` 循环、`zoomFit()` 与演示工程加载完成。

**最小人工验收清单**（改完前端后逐条过）：

1. 打开页面 → 出现演示工程「雨后城市 · 演示」，5 条轨道、12 小节。
2. 空格播放有声音（首次需点击页面解锁音频，状态栏变「音频就绪」）。
3. 双击编排区空白 → 新建片段；双击片段 → 进卷帘。
4. 按 `B` 画音符、`V` 框选、`E` 橡皮、`X` 切割；`Ctrl+Z` 能逐步撤销。
5. 拖动 `#splitter` 上下分栏；`F7` 最大化编辑区。
6. 切到「混音台」标签，推子/旋钮有反应且电平条跳动。
7. 菜单 7 项均可打开、无控制台报错；`F5`/`F6` 开关左右面板。
8. 刷新页面后工程自动恢复（`localStorage['mc3.project']`）。
9. `Ctrl+R` 导出 WAV 成功；菜单「导出 MIDI 文件…」成功。
10. 控制台无 `[bus:xxx]` 报错。

---

## 附录 A：CSS 类名索引

| 分组 | 类名 |
|---|---|
| 布局 | `.app` `.menubar` `.brand` `.brand-logo` `.brand-name` `.menus` `.menu-btn` `.project-box` `.project-name` `.save-state`（`.dirty`）`.menubar-right` `.transport` `.tgroup` `.tbtn` `.tbtn-play` `.tbtn-rec` `.tbtn-toggle` `.lcd` `.lcd-cell` `.lcd-pos` `.lcd-time` `.lcd-bpm` `.lcd-val`（`.dim`）`.lcd-lbl` `.lcd-sep` `.lcd-tap`（`.hit`）`.lcd-select` `.lcd-key` `.master` `.master-meter` `.mm-bar` `.master-db` `.workspace` `.side-panel` `.side-panel.right` `.side-head` `.side-title` `.side-body` `.side-foot` `.center` `.max-bottom` `.splitter`（`.drag`）`.panel`（`.focused`）`.panel-head` `.panel-title` `.panel-hint` `.zoom-group` `.tabs` `.tab`（`.on`）`.pr-toolbar` `.tool-group` `.clip-info` `.cv-wrap` `.gap-cell` `.sb` `.sb-v` `.sb-h` `.sb-thumb` `.sb-off` `.sb.drag` `.playhead` `.arr-body` `.arr-corner` `.arr-headers` `.arr-headers-in` `.pr-body`（`.no-vel`）`.pr-corner` `.pr-vel` `.pr-vel-label` `.pvl-title` `.pvl-val` `.pvl-scale` `.pr-empty` `.pe-card` `.mixer` `.statusbar` `.st-hint` `.st-item` `.st-badge` `.st-on` `.dot` |
| 基础控件 | `.ic` `.only-dark` `.only-light` `.flex1` `.vsep` `.btn`（`.sm` `.primary` `.danger` `.ghost` `:disabled`）`.caret` `.icon-btn`（`.sm` `.on`）`.field` `.field-lbl` `.check` `.seg` `.seg-btn`（`.on`）`kbd` `.progress` |
| 轨道头 | `.trk`（`.sel` `.dim` `.compact`）`.trk-color` `.trk-main` `.trk-row` `.trk-row2` `.trk-ic` `.trk-name` `.trk-inst` `.trk-vol` `.trk-meter` `.trk-add` `.tb`（`.m.on` `.s.on`）`.meter` |
| 素材库 | `.search` `.list-group` `.inst-item`（`.cur` `.hit`）`.inst-ic` `.inst-name` `.inst-tag` `.mini-btn` `.empty-note` `.pane-pad` `.key-banner` `.opt-row` `.chord-grid` `.chord-card`（`.tonic` `.hit`）`.cc-deg` `.cc-name` `.cc-notes` `.chord-tip` `.prog-item`（`.hit`）`.prog-main` `.prog-name` `.prog-sub` `.groove-pat`（`i.b` `i.on` `i.on.k` `i.on.s`） |
| 属性面板 | `.insp-sec` `.insp-head` `.insp-badge` `.insp-body` `.insp-empty` `.row` `.lbl` `.row-slider` `.row-pair` `.swatches` `.swatch`（`.on`）`.btn-row` `.stepper` `.val` |
| 混音 | `.knob` `.knob-track` `.knob-val` `.knob-body` `.knob-ptr` `.knob-lbl` `.strip`（`.sel` `.dim` `.master`）`.strip-name` `.strip-inst` `.strip-knobs` `.strip-fader` `.fader` `.fader-track` `.fader-fill` `.fader-thumb` `.fader-scale` `.meter` `.strip-db` `.strip-btns` |
| 浮层 | `#overlay-root` `.menu` `.menu-item`（`.disabled` `.danger` `.open`）`.mi-ic` `.mi-dot` `.mi-label` `.mi-key` `.mi-arrow` `.menu-sep` `.menu-title` `.popover` `.pop-title` `.color-grid` `.inst-picker` `.ip-cat` `.ip-grid` `.ip-item`（`.cur`） |
| 对话框 | `.modal-back` `.modal` `.modal-head` `.modal-title` `.modal-body` `.modal-text` `.modal-foot` `.help-grid` `.help-sec` `.help-row` `.keys` `.about` |
| 提示 | `.tooltip` `.tt-head` `.tt-desc` `.toasts` `.toast`（`.ok` `.warn` `.err` `.show`） |
| 引导 | `.tour-block` `.tour-spot` `.tour-card` `.tour-foot` `.tour-dots`（`i.on`） |
| 动画 | `@keyframes pulse` / `pop-in` / `fade-in`（并有 `prefers-reduced-motion` 降级） |

CSS 变量（`base.css`）：`--font` `--mono` `--r` `--r-sm` `--h-menubar` `--h-transport` `--h-status` `--mute` `--solo` `--rec`；主题块内 `--bg-0..5` `--line` `--line-2` `--text` `--text-2` `--text-3` `--accent` `--accent-2` `--accent-bg` `--playhead` `--ok` `--shadow` `--thumb`。

---

## 附录 B：命令 id 全表（66 条）

| # | id | label | key | enabled |
|---|---|---|---|---|
| 1 | `file.new` | 新建工程 | Ctrl+N | — |
| 2 | `file.open` | 打开工程… | Ctrl+O | — |
| 3 | `file.save` | 保存工程文件 | Ctrl+S | — |
| 4 | `file.demo` | 载入演示工程 | — | — |
| 5 | `file.exportWav` | 导出 WAV 音频… | Ctrl+R | — |
| 6 | `file.exportMidi` | 导出 MIDI 文件… | — | — |
| 7 | `file.importMidi` | 导入 MIDI 文件… | — | — |
| 8 | `edit.undo` | 撤销 | Ctrl+Z | `undoStack.length > 0` |
| 9 | `edit.redo` | 重做 | Ctrl+Y | `redoStack.length > 0` |
| 10 | `edit.cut` | 剪切 | Ctrl+X | — |
| 11 | `edit.copy` | 复制 | Ctrl+C | — |
| 12 | `edit.paste` | 粘贴 | Ctrl+V | — |
| 13 | `edit.duplicate` | 创建副本 | Ctrl+D | — |
| 14 | `edit.delete` | 删除 | Delete | — |
| 15 | `edit.selectAll` | 全选 | Ctrl+A | — |
| 16 | `edit.split` | 在播放头处分割 | Ctrl+E | — |
| 17 | `note.quantize` | 量化 | Ctrl+Q | — |
| 18 | `note.humanize` | 人性化 | — | — |
| 19 | `note.legato` | 连奏（填满缝隙） | — | — |
| 20 | `note.staccato` | 断奏（长度减半） | — | — |
| 21 | `note.reverse` | 时间反向 | — | — |
| 22 | `note.invert` | 音高倒影 | — | — |
| 23 | `note.double` | 时值加倍 | — | — |
| 24 | `note.halve` | 时值减半 | — | — |
| 25 | `note.velUp` | 力度 +10 | — | — |
| 26 | `note.velDown` | 力度 -10 | — | — |
| 27 | `note.octUp` | 高八度 | Ctrl+Up | — |
| 28 | `note.octDown` | 低八度 | Ctrl+Down | — |
| 29 | `note.semiUp` | 升高半音 | — | — |
| 30 | `note.semiDown` | 降低半音 | — | — |
| 31 | `view.theme` | 切换深浅色主题 | — | — |
| 32 | `view.browser` | 显示 / 隐藏素材库 | F5 | — |
| 33 | `view.inspector` | 显示 / 隐藏属性面板 | F6 | — |
| 34 | `view.scaleHL` | 音阶高亮 | — | — |
| 35 | `view.scaleLock` | 音阶锁定 | — | — |
| 36 | `view.ghost` | 显示幽灵音符 | — | — |
| 37 | `view.follow` | 播放跟随 | — | — |
| 38 | `view.zoomIn` | 横向放大 | = | — |
| 39 | `view.zoomOut` | 横向缩小 | - | — |
| 40 | `view.zoomFit` | 缩放到合适大小 | Ctrl+0 | — |
| 41 | `view.maximize` | 最大化编辑区 | F7 | — |
| 42 | `track.add` | 添加轨道 | Ctrl+T | — |
| 43 | `track.duplicate` | 复制轨道 | — | `sel.trackId != null` |
| 44 | `track.remove` | 删除轨道 | — | `sel.trackId != null` |
| 45 | `track.up` | 轨道上移 | — | — |
| 46 | `track.down` | 轨道下移 | — | — |
| 47 | `track.mute` | 切换静音 | T | — |
| 48 | `track.solo` | 切换独奏 | — | — |
| 49 | `transport.toggle` | 播放 / 暂停 | Space | — |
| 50 | `transport.stop` | 停止 | — | — |
| 51 | `transport.record` | 录音 | R | — |
| 52 | `transport.toStart` | 回到开头 | Home | — |
| 53 | `transport.toEnd` | 跳到结尾 | End | — |
| 54 | `transport.loop` | 循环播放 | L | — |
| 55 | `transport.metronome` | 节拍器 | K | — |
| 56 | `transport.countIn` | 录音预备拍 | — | — |
| 57 | `transport.recQuantize` | 录音自动量化 | — | — |
| 58 | `transport.typing` | 电脑键盘演奏 | `` ` `` | — |
| 59 | `tool.select` | 选择工具 | V | — |
| 60 | `tool.draw` | 画笔工具 | B | — |
| 61 | `tool.erase` | 橡皮工具 | E | — |
| 62 | `tool.slice` | 切割工具 | X | — |
| 63 | `tool.mute` | 静音工具 | M | — |
| 64 | `help.shortcuts` | 键盘快捷键 | F1 | — |
| 65 | `help.about` | 关于 Music Composer III | — | — |
| 66 | `help.tour` | 新手引导 | — | — |

> 表中 `key` 是该命令的**展示用**标签；真正生效的按键映射以 §8.2 的 `KEYBINDS` 为准（两者不完全一致，例如 `transport.stop` / `help.tour` 没有绑定键）。

---

## 附录 C：术语与易错点

### C.1 术语

| 术语 | 含义 |
|---|---|
| tick | 时间最小单位，`MC.PPQ = 480` / 四分音符 |
| 片段（clip） | 编排区的色块，内部承载音符；有自己的绝对 `start` 与 `len` |
| 活动片段（active clip） | `S.sel.clipId` 指向的片段；卷帘编辑的唯一目标 |
| 幽灵音符（ghost） | 卷帘中淡淡显示的其它片段/轨道音符，仅作参照 |
| 提交（commit） | 把当前 `JSON.stringify(project)` 与 `S.saved` 比较后压栈一次撤销点 |
| 瞬态（transient） | `bus.emit('project', {transient:true})`，表示拖动中的中间态，订阅者应轻量重绘 |
| 推子位置 | `track.vol` / `project.master` 取值 0–1，**不是增益**；`0.8 = 0 dB`，由 `MC.posToGain` 转换 |
| 视图状态 | 各编辑器私有 `{pxBeat, scrollX, scrollY}`（+ 卷帘的 `keyH`），不进 store、不进撤销 |

### C.2 易错点（按踩坑概率排序）

1. **忘记 commit** → 改动不落盘、不进撤销栈（唯一后果最严重的错误）。
2. **在循环里调用会自行 commit 的函数**（`S.addTrack` / `S.insertNotes` / `S.transform`）→ 撤销栈爆炸。
3. **`note.s` 与 `clip.start` 混淆** → 音符画到完全错误的位置（`s` 相对，`start` 绝对）。
4. **用 `track.kind` 判断鼓** → 字段不存在，必须 `S.isDrum(track)`。
5. **假定 canvas 坐标 == CSS 像素** → 未用 `ui.fitCanvas` 时在高 DPI 屏上错位。
6. **在 `data-theme` 切换后不重绘 canvas** → 深色图表残留（订阅 `theme` 即可）。
7. **手写颜色** → 浅色主题下不可读（必须走 `MC.theme.c` 或 CSS 变量）。
8. **假定 `#workspace` 是 grid 或存在 `grid-template-areas`** → 布局必崩；它是 flex。
9. **在 `history` 事件上等待响应** → 没人 emit 给面板（要自己订阅）。
10. **直接 `S.load()` 做增量合并** → 撤销历史被清空、选择状态全丢。

# Music Composer Ⅱ 主机内核技术规格（Rust 移植蓝图）

- 文档状态：草案 v1（逐文件通读源码后写成，非推断）
- 目标：把 `D:\Music Composer Ⅱ`（Python 主机 + music-core + music-runtime + Electron 桌面 + dsh 插件）的可移植内核，重实现为 Rust
- 写作方法：对每个文件全文通读，字段名、默认值、数值上限、枚举值、错误文案、表内容均逐字抄录；凡源码没有的能力，本文件明确标注“不存在”，不补写想象设计
- 逐字范围：枚举、字段表、错误消息、常量、`DIRECTIONS`、`PROFILES`、10 个风格的 `title/modules/mix`、47 个细分的 `genre/option_label/featured/instrument_roles`、8 条 `examples`、7 个调式表、全部 `DRUM_MAP`、13 个工具规格，均为原文逐字。体量极大的规则正文（10 个风格各 8 条、47 个细分各 2–3 条、19 个模块各 6–9 条 `rules`）只给结构、计数与代表样例，权威副本是 `resources/composition/*.json`
- 行号引用以本次读取的版本为准（文件末尾统计见附录 C）

---

## 0. 阅读须知：与“原始假设”的三处事实更正

在开始任何移植前必须先确认以下事实，否则会照着一个不存在的设计写代码。

| 假设 | 源码实际情况 |
| --- | --- |
| `composition.py` 含和弦字典、音阶表、和弦进行库、旋律/节奏/贝斯/伴奏生成器、编曲模板 | **不存在任何生成器**。`composition.py`（364 行）是“长曲蓝图 / 材料 / 段落编译 / 结构检查”的**校验与编译层**。全仓库没有 chord/scale 枚举、没有进行表、没有 rhythm pattern 生成函数。作曲由外部 Agent（LLM）完成，主机只做确定性校验、编译、渲染、导出 |
| `palette.py` 提供按风格/情绪的和弦进行调色板 | `palette.py` 是**音色（timbre）候选选择器**，不是和声调色板。它按 `genre`、`DIRECTIONS` 配方、角色、能量、种子，从已安装采样目录里挑 instrument_id |
| 存在 `mood`（情绪）字段与取值表 | **不存在 `mood` 字段**。最接近的是 `energy`：`auto`/`gentle`/`balanced`/`intense`（`ProductionBrief.energy`、`Section.energy`）。整个 `apps/` 目录 grep `mood\|情绪` 无命中 |

由此，第 2 章按“真实存在的确定性算法 + 真实存在的乐理/风格表（在 `resources/` 里，由主机读取）”来写。这一点直接决定 Rust 侧的模块划分：

```text
Rust 侧应移植的“算法”= 校验器 + 编译器 + 选择器 + 编解码器
Rust 侧应原样搬运的“数据”= resources/composition/*.json、resources/timbres/catalog.json、SKILL.md
Rust 侧不应移植的“模型代码”= 任何“生成音符”的函数（原本就不存在）
```

另外，`docs/plugin-gateway.md` 明确记录了一批**已被删除**的模块（`arrangement.py`、`streaming.py`、`stream_events.py`、`preview_delta.py`、`long_form.py`、`model_transport.py`、`model_progress.py`、`provider.py`、`providers.py`、`composition_policy.py`、`music_runtime/section_analysis.py`）。本工作区仍残留它们的 `.pyc`（在 `__pycache__` 里），但 `.py` 源文件已不存在。**不要按 `.pyc` 复原这些模块**；Rust 版只需要保留渲染（`render`）与音频识别（`audio_import`）两类任务。

---

## 1. 乐谱数据模型（`packages/music-core/src/music_core/score.py`）

### 1.1 基类与全局约束

```python
class StrictModel(BaseModel):
    model_config = ConfigDict(extra="forbid", allow_inf_nan=False)
```

- `extra="forbid"`：任何未声明字段一律校验失败（Rust 侧用 `#[serde(deny_unknown_fields)]`）
- `allow_inf_nan=False`：`NaN`/`±Inf` 不接受（Rust 侧 `f64` 必须显式 `is_finite()` 检查，serde_json 默认会把 `NaN` 当错误，但 `-0.0`、`1e999` 需自行处理）
- pydantic 默认 `validate_assignment=False`、不强制 `strict=True`：**数字字符串、整数→float 的隐式转换在输入路径上是被允许的**（`float` 字段可接受 `120` 整数；`1500` 毫秒级非法值不会自动缩放）。Rust 若要 1:1 兼容，`f64` 反序列化需接受 JSON 整数。

### 1.2 两个枚举

```python
Synth = Literal["sine", "tri", "beep", "fm", "pulse", "saw", "noise", "hollow", "pretty_bell"]
Drum  = Literal["kick", "snare", "hat", "tom", "cymbal", "unknown_percussion"]
```

- `Synth` 共 9 个值，决定 `offline.py` 的振荡器分支（见 6.2）。注意 `beep` 在 `voice()` 里**没有专门分支**，会落到默认正弦分支。
- `Drum` 共 6 个值，顺序即 `apps/desktop/src/piano-roll-model.ts` 的 `DRUM_CLASSES` 顺序（UI 鼓行从下往上：kick…unknown_percussion）。

### 1.3 `Note`（内部名 events，即“音符/事件”）

| 字段 | 类型 | 必填 | 默认 | 约束 | 说明 |
| --- | --- | --- | --- | --- | --- |
| `id` | str | 是 | — | `min_length=1, max_length=100, pattern=^[a-zA-Z0-9_-]+$` | 全曲唯一 |
| `start` | float | 是 | — | `ge=0, le=2400` | musical=四分音符拍；absolute=秒 |
| `duration` | float | 是 | — | `gt=0, le=2400` | 同单位 |
| `pitch` | float | 否 | `60` | `ge=0, le=127` | **MIDI 浮点**，可微分音（如 `69.5`） |
| `velocity` | float | 否 | `0.65` | `ge=0, le=1` | 归一化力度，非 0..127 |
| `drum` | Drum \| None | 否 | `None` | 枚举 | 鼓轨必须有，有音高轨必须没有 |

音高表示要点：

- 存储为 MIDI 浮点（12-TET，A4=69=440 Hz）。渲染频率 `440 * 2 ** ((pitch - 69) / 12)`（`offline.py:73`）。
- 导出 MIDI 时按 `floor(pitch + 0.5)` 取整，偏差 `> 1e-9` 时追加 warning（见 7.4）。
- UI 显示音名 + 音分：`pitchLabel()` 输出 `C♯4` 或 `C♯4 +25¢`（见 10.4）。
- `pitch` 为 0..127，但 UI 新建音符限制在 `PIANO_MIN=21`(A0) .. `PIANO_MAX=108`(C8)。

### 1.4 `Track`（声部）

| 字段 | 类型 | 默认 | 约束 |
| --- | --- | --- | --- |
| `id` | str | — | 1..100，`^[a-zA-Z0-9_-]+$` |
| `name` | str | `"声部"` | `max_length=100` |
| `synth` | Synth | `"tri"` | 9 值枚举 |
| `instrument_id` | str \| None | `None` | `^[a-z0-9_]{1,100}$`，必须存在于音色目录 |
| `is_drum` | bool | `False` | 与 `instrument_id` 的 `is_drum` 必须一致 |
| `gain` | float | `0.3` | `0..1` |
| `pan` | float | `0` | `-1..1` |
| `mute` | bool | `False` | |
| `solo` | bool | `False` | |
| `events` | list[Note] | `[]` | **`max_length=50000`（单轨上限，不是全曲）** |

### 1.5 `Score`（乐谱/曲目）

| 字段 | 类型 | 默认 | 约束 |
| --- | --- | --- | --- |
| `schema_version` | Literal[3] | `3` | 只能是 3 |
| `title` | str | `"未命名作品"` | `max_length=200` |
| `timebase` | `"musical"` \| `"absolute"` | `"musical"` | |
| `bpm` | float | `120` | `30..240` |
| `duration` | float | `16` | `gt=0, le=2400` |
| `seed` | int | `1` | `0..2**31-1` |
| `source_offset_seconds` | float | `0` | `0..86400` |
| `origin` | `"composition"` \| `"audio_transcription"` \| `"legacy"` | `"composition"` | |
| `review_status` | `"not_applicable"` \| `"needs_review"` \| `"reviewed"` | `"not_applicable"` | |
| `tracks` | list[Track] | `[]` | `max_length=32` |

秒数换算（`@property seconds`，`score.py:52-54`）：

```text
seconds = duration * (60 / bpm)   if timebase == "musical"
        = duration                 otherwise ("absolute")
```

即 `musical` 下 `duration` 单位是四分音符拍（4/4 一小节 4 拍），`absolute` 下是秒。`bpm` 在 `absolute` 下只影响 MIDI 导出与 ruby 参考谱的 `sleep`。

### 1.6 校验规则（`check_events`，`model_validator(mode="after")`）

执行顺序与**原文错误消息**如下（顺序即“先命中先报”）：

1. 若 `self.seconds > 600` → `曲目最长 600 秒`
2. 逐轨：若 `track.instrument_id` 非空，先查音色目录；不存在时由 `timbres.instrument()` 抛 `音色不存在或未安装：{ident}`
3. 若 `instrument(instrument_id)["is_drum"] != track.is_drum` → `采样音色类型与鼓轨/有音高轨不匹配`
4. 若 `track.id` 已出现 → `重复声部 ID`
5. 逐音符：若 `note.id` 已出现 **或** `note.start + note.duration > self.duration + 1e-7` → `重复音符 ID 或音符超出曲目范围`
6. 若 `track.is_drum != (note.drum is not None)` → `鼓事件必须指定鼓类别，有音高声部不能包含鼓事件`
7. 若该轨有采样音色且 `is_drum` 且 `note.drum != timbre["drum"]` → `鼓采样类别必须与轨内全部鼓事件一致，请先按鼓类别拆分声部`
8. 收集完所有音符后，若 `len(eids) > 50000` → `最多 50000 个音符`
9. 复音扫描：把每个音符压成两个边界 `(start, +1)` 与 `(start+duration, -1)`，`sorted()` 后累加；`active > 128` → `同时发声最多 128 个音符`

两个移植细节：

- **音符 ID 唯一性是全曲级的**（`eids` 是单个 set，不按轨分），声部 ID 才按轨。
- 边界排序是二元组排序 `(时间, delta)`，同一时刻 `-1` 排在 `+1` 前面 ⇒ **同一 tick 上“结束”先于“开始”结算**，所以首尾相接的音符不算复音重叠。Rust 必须按 `(time, delta)` 升序、`delta = -1` 优先来排，或用稳定排序 + 先减后加。
- 复音上限 128 是**全曲同时发声**上限，不是每轨。

### 1.7 ID 规则汇总

| 位置 | 规则 |
| --- | --- |
| `Note.id` | `^[a-zA-Z0-9_-]+$`，1..100；全曲唯一 |
| `Track.id` | `^[a-zA-Z0-9_-]+$`，1..100；全曲唯一 |
| `Track.instrument_id` | `^[a-z0-9_]{1,100}$`，须在 `catalog.json` 中 |
| 蓝图/材料 `Ident`（`composition.py`） | `^[a-zA-Z0-9_-]+$`，1..**60** |
| 主机记录 ID（project/version/job/artifact/command 归属） | `uuid4().hex` = 32 位小写十六进制，无连字符 |
| 命令 ID `command_id` | 客户端提供，1..100 字符，`(id, project_id)` 主键 |
| MIDI 导入生成 | 音符 `m{track_index}_n{note_index}`，轨 `m{track_index}_{created}` + `_d`（鼓） |
| 段落编译生成 | 音符 `lf_{sha256(f"{section.id}\|{ident}").hexdigest()[:20]}_{counter}` |
| 迁移生成（v1） | `t{track_index}_e{event_index}_n{note_index}` |

### 1.8 鼓轨规则（逐条）

1. `Track.is_drum = true` ⇒ 该轨**每一个** `Note.drum` 必须是 6 类之一，不能为 `null`。
2. `Track.is_drum = false` ⇒ 该轨**任何** `Note.drum` 必须为 `null`。
3. 若 `instrument_id` 指向采样鼓，则该轨所有音符的 `drum` 必须等于该音色的 `drum` 字段：**一类鼓 = 一条轨**，混类必须拆分声部。
4. 鼓轨的 `pitch` 在数据层仍是 0..127 的软音高（渲染时采样器忽略 `pitch`，统一按 `target=60` 选采样，见 6.3）；UI 鼓轨显示为 6 行，行号与 `DRUM_CLASSES` 索引对应，新建音符固定 `pitch: 60`。
5. MIDI 导入时鼓通道（channel 9）的音符按 `_DRUM_MAP` 归入 6 类，未知音高 → `unknown_percussion`（见 7.2）。

### 1.9 迁移（`migrate(data: dict) -> Score`）

```text
version = data.get("schema_version")
version == 3            → Score.model_validate(data)（原样校验）
version not in (1,2,3)  → ValueError("只支持乐谱 v1/v2/v3")
version == 1 且 ppq != 960           → ValueError("旧乐谱 PPQ 必须为 960")
version == 2 且 len(tempo_map)>1 或 len(meter_map)>1 → ValueError("变速/变拍迁移尚未支持，原文件未改动")
```

逐轨逐事件转换：

| 项 | v1 | v2 |
| --- | --- | --- |
| 音高来源 | `event["notes"]`（数组，每个音高生成一个 `Note`） | `[event.get("note", 60)]`（单值） |
| 音符 ID | `f"t{ti}_e{ei}_n{ni}"` | `event["id"]` |
| start | `event["tick"] / 960` | `event["start_seconds"]` |
| duration | `event["duration"] / 960` | `event["duration_seconds"]` |
| velocity | `event["velocity"]` | 同 |
| drum | `event.get("drum_class") if track.is_drum else None` | 同 |
| 轨 name | `track.get("name", track.get("role", track["id"]))` | 同 |
| 丢弃字段 | Track 只重建 `id/name/synth/is_drum/gain/pan/events`：**`instrument_id`、`mute`、`solo` 一律不迁移**（回落到 `None`/`False`/`False`）；`synth` 为必填（`track["synth"]`，缺失即 KeyError） | 同 |

`Score` 级映射：

| 字段 | v1 | v2 |
| --- | --- | --- |
| `title` | `data.get("title", "导入乐谱")` | 同 |
| `timebase` | `"musical"` | `"absolute"` |
| `bpm` | `data.get("bpm", 120)` | 同 |
| `duration` | `data["bars"] * 4` | `data["duration_seconds"]` |
| `seed` | `data.get("seed", 1)` | 同 |
| `source_offset_seconds` | `data.get("source_offset_seconds", 0)` | 同 |
| `origin` | `"legacy"` | `"audio_transcription"` |
| `review_status` | `"not_applicable"` | `"needs_review"` |

`migrate()` 只返回新对象、**不写盘**；调用方（`api.create`）负责把原始 JSON 另存为 `assets/<uid>.json` 并登记 `kind="legacy-score"` 的 artifact，以此保留迁移前的元数据。

### 1.10 JSON 序列化格式

主机侧唯一规范序列化函数（`store.py:18-19`）：

```python
def encode(value) -> str:
    return json.dumps(value, ensure_ascii=False, allow_nan=False, sort_keys=True, separators=(",", ":"))
```

即：**UTF-8 原样中文、键名递归升序、无空格、NaN/Inf 直接报错**。这一函数用于：SQLite 的 `score`/`payload`/`result` 列、`/v1/events` 的 SSE `data:`、`manifest.json`、产物写入，以及 `score_hash` / `score_sha256` 的输入。

`Score.model_dump()` 的键顺序是 pydantic 字段声明顺序（`schema_version, title, timebase, bpm, duration, seed, source_offset_seconds, origin, review_status, tracks`），但经 `encode()` 后会被 `sort_keys=True` 重排，所以 **落盘与哈希内容与声明顺序无关**。

最小 v3 文档：

```json
{"schema_version":3,"title":"未命名作品","timebase":"musical","bpm":120,"duration":16,"seed":1,"source_offset_seconds":0,"origin":"composition","review_status":"not_applicable","tracks":[]}
```

`Score.model_json_schema()` 通过 `music_score_schema` 工具下发给 Agent，同时附带：

```json
"limits": {"seconds": 600, "tracks": 32, "notes": 50000, "polyphony": 128},
"time_units": "musical 使用四分音符拍；absolute 使用秒；4/4 一小节为 4 拍"
```

### 1.11 Sonic Pi 参考谱导出（`ruby_source`）

仅供阅读/交付，**不执行**、不承诺音色与离线 DSP 一致。结构固定：

```ruby
# Music Composer II: reference score, different renderer timbre
use_debug false
use_bpm 60
# sampled instrument: <instrument_id or 'builtin'>; approximation below
in_thread do
  use_synth :<track.synth>
  position = 0
  [[start,dur,pitch,vel], ...].each do |at, length, pitch, velocity|
    sleep at - position if at > position
    position = at
    play pitch, attack: 0.005, release: length, amp: velocity * <gain>, pan: <pan>
  end
end
...
sleep <duration|seconds>
```

- `factor = 60 / bpm`（musical）或 `1`（absolute），所有时间乘 `factor`
- 跳过 `mute` 轨；若存在任一 `solo`，跳过非 solo 轨
- 每个声部一个 `in_thread do ... end`，按 `(start,duration,pitch,velocity)` 排序后输出 JSON 数组字面量
- 末尾 `sleep` 用 `:g` 格式化（去掉多余零）

---

## 2. 作曲/编曲算法与音乐表

### 2.1 结论：没有“作曲算法”，只有五类确定性逻辑

| 类别 | 文件 | 是否移植 |
| --- | --- | --- |
| 音色候选选择（带种子随机） | `apps/host/src/music_agent/palette.py` | 是（可移植，但随机序列不保证一致） |
| 节奏骨架统计/复核 | `packages/music-core/src/music_core/rhythm.py` | 是 |
| 长曲蓝图校验 / 材料编译 / 结构报告 | `packages/music-core/src/music_core/composition.py` | 是（核心） |
| 指导库路由与装配 | `apps/host/src/music_agent/guidance.py` | 是 |
| 乐理与风格表 | `resources/music-knowledge/*.md`、`resources/composition/*.json` | 原样搬运数据 |

**没有**：和弦字典、音阶枚举、和弦进行表、旋律生成、节奏型生成、贝斯/伴奏生成、按风格的固定配器模板。`Track` 里也没有 `key`/`scale`/`chord` 字段（`docs/.../01-modes.md` 明确写：“现有 key 字段只是说明文字” —— 实际上**连 key 字段都没有**，只有 `title`/`bpm` 等）。

因此 Rust 侧“作曲”只能是：接外部 Agent 产出的 v3 乐谱 → 用第 1 章校验 → 用 2.4 的蓝图/段落编译器约束它 → 用 2.3 做节奏复核 → 渲染导出。若产品需要“内置生成式作曲”，那是**新增能力**，不在本源码范围内。

### 2.2 `palette.py`：音色候选选择（唯一的“按风格挑素材”算法）

#### 2.2.1 `DIRECTIONS`（11 条配方，逐字）

| key | aliases | tags | colors | rules |
| --- | --- | --- | --- | --- |
| `future_bounce` | `future bounce`, `future house`, `未来浩室`, `弹跳浩室` | `tight`, `bright`, `pluck`, `mallet` | `keys`, `mallet`, `guitar`, `wind` | ①`旋律hook优先，短促拨奏与弹跳贝斯用休止互相回应；主奏不默认锯齿墙。` ②`主歌用轻键盘或拨弦，高潮保留主题但换音区/应答层；第二次高潮加入局部变奏。` ③`底鼓保持清楚主体，拍手与军鼓可择一或轻叠；沙锤、开闭镲、边击分工而非同拍全响。` |
| `tropical_house` | `tropical house`, `tropical`, `热带浩室`, `热带舞曲` | `soft`, `tight`, `mallet` | `mallet`, `guitar`, `wind`, `keys` | ①`用柔底鼓、沙锤与合成手鼓建立轻盈舞步；不照搬强硬主舞台鼓墙。` ②`木槌、钢鼓、吉他或笛类择一成为辨识音色，另一种只在留白处回应。` ③`主奏有可唱句法，明亮不等于全曲高频密集；合成手鼓不冒称真实民族录音。` |
| `deep_house` | `deep house`, `深度浩室` | `soft`, `deep`, `tight` | `keys`, `guitar`, `mallet` | ①`暖键盘和切分和弦支撑低音律动，避免每段都用大型锯齿主奏。` ②`克制主奏密度，以边击、轻拍手和镲的开合形成小变化。` |
| `melodic_house` | `melodic house`, `progressive house`, `旋律浩室`, `渐进浩室` | `bright`, `wide`, `pluck` | `keys`, `mallet`, `strings` | ①`长线主题与分解动机错开音区，渐进增加进入层次。` ②`高潮和break共享主题材料，但改变节奏密度与音头，不固定全程同一大铺底。` |
| `future_bass` | `future bass`, `未来贝斯` | `wide`, `bright`, `deep` | `keys`, `mallet`, `guitar` | ①`可采用半拍重心、切分和弦与宽主奏；不要因电子舞曲标签自动四踩。` ②`用分段音长与力度组织和弦呼吸，不声称做了实时滤波或侧链。` |
| `garage` | `uk garage`, `2-step`, `2 step`, `英式车库`, `车库舞曲` | `tight`, `soft`, `bright` | `keys`, `guitar`, `mallet` | ①`底鼓让开部分正拍，军鼓与细镲形成两步切分；不要套House四踩。` ②`短音和弦、低音回答与镲的细分有对话，保持脉搏而非全体随机偏移。` |
| `techno` | `techno`, `铁克诺` | `rough`, `deep`, `tight` | `synth`, `pad` | ①`以短节奏细胞和金属/木质打击演变，鼓细节按段落替换。` ②`可没有流行式副歌；不要为了多样性强塞木槌旋律或民族乐器。` |
| `trance` | `trance`, `迷幻舞曲` | `bright`, `wide` | `synth`, `pad`, `keys` | ①`琶音、持续和弦和长线主题分工，break可换成柔键盘呈示相同主题。` ②`强鼓回归前保留动态空间，不全曲铺满失谐主奏。` |
| `dnb` | `drum and bass`, `drum & bass`, `dnb`, `d&b`, `liquid`, `jungle` | `tight`, `bright`, `rough` | `keys`, `pad`, `mallet` | ①`快速碎拍与清楚军鼓支点；Liquid让键盘与主题舒展，不能路由成四踩。` ②`句尾滚奏用不同音头与力度，不把每拍填满等强音符。` |
| `dubstep` | `dubstep`, `半拍电音` | `rough`, `deep`, `wide` | `synth`, `pad` | ①`半拍军鼓重心配合低音问答；留空比增加鼓轨更能增强落点。` ②`当前没有实时wobble调制，利用可用采样/音长变化并说明近似。` |
| `house` | `house`, `浩室` | `tight`, `bright`, `soft` | `keys`, `guitar`, `mallet` | ①`四拍骨架可以稳定，贝斯、反拍镲与和弦刺击需要独立起伏。` ②`主旋律可用键盘、拨奏或木槌，不把锯齿与五度主音作为必选。` |

#### 2.2.2 `EDM_COLORS`（23 个允许跨风格进入 EDM 的音色 ID）

```text
gm_acoustic_grand_piano, gm_bright_acoustic_piano, gm_electric_piano_1, gm_electric_piano_2,
gm_clavinet, gm_drawbar_organ, gm_marimba, gm_vibraphone, gm_steel_drums, gm_kalimba,
gm_celesta, gm_music_box, gm_glockenspiel, gm_acoustic_guitar_nylon, gm_acoustic_guitar_steel,
gm_electric_guitar_clean, gm_electric_guitar_muted, gm_guitar_harmonics, gm_flute, gm_pan_flute,
gm_ocarina, gm_alto_sax, gm_pizzicato_strings, gm_orchestral_harp
```

#### 2.2.3 `role_of(item)`：角色推断顺序

```text
1. item["role"] 存在 → 直接用
2. key = item["id"].lower()
3. 若 is_drum：
   "clap" in key                    → "clap"
   "hat" in key 或 drum == "hat"    → "hat_open" if "open" in key else "hat_closed"
   依次含 "shaker"/"rim"/"conga"/"ride"/"crash" → 对应角色
   否则 → item.get("drum", "unknown_percussion")
4. 若 item["vocal"] → "vocal"
5. 按顺序匹配（首个命中即返回）：
   bass     ← ["bass"]
   pad      ← ["pad_", "ensemble", "synth_strings"]
   lead     ← ["lead_"]
   guitar   ← ["guitar", "banjo"]
   mallet   ← ["marimba","vibraphone","xylophone","steel_drums","kalimba","celesta","music_box","glockenspiel"]
   keys     ← ["piano","organ","clavinet","harpsichord"]
   wind     ← ["flute","sax","trumpet","horn","oboe","clarinet","pan_flute","ocarina","whistle"]
   strings  ← ["violin","viola","cello","strings","harp"]
6. 否则 "color"
```

#### 2.2.4 `select_palette(entries, genre, brief, choices, work_mode, seed=None, *, direction_id=None, preferred_roles=())`

```text
1. work_mode == "mix" → 返回 ([], {"mode":"preserve","rules":["保留当前音色、音符和时序，只调整基础混音。"]})
2. seed = seed if seed is not None else secrets.token_hex(8)（16 位十六进制 ASCII）
3. rng = random.Random(seed)
4. direction = direction_id or ("edm_open" if genre == "edm" else genre)
   （注意：DIRECTIONS 里没有 "edm_open"，所以纯 "edm" 且未指定 direction 时 recipe = {}，
     tags 落到默认 ["soft","tight","bright"]，colors 落到默认 ["keys","mallet","guitar","wind"]）
5. tags = recipe.get("tags", ["soft","tight","bright"])
   energy == "gentle"  → tags = ["soft","tight"]
   energy == "intense" → tags = ["rough","bright","wide"]
6. rows = [{**t, "role": role_of(t)} for t in entries if not (vocals=="instrumental" and t["vocal"])]
7. compatible = [t for t in rows if genre in t["genres"]]
8. genre == "edm" → compatible += [t for t in rows if t not in compatible
                                  and t["id"] in EDM_COLORS and t["role"] in recipe.get("colors", 默认)]
9. vocals == "vowel" → compatible += [t for t in rows if t["vocal"] and t not in compatible]
10. selected = []
    text = brief + " " + choices["substyle"]
    requested = [t for t in rows if contains(text, t["name"]) or contains(text, t["id"])]
    selected.extend(requested[:12])          # 用户点名的音色优先，最多 12 个
11. pick(pool, count)：
      available = [t for t in pool if t not in selected]
      repeat min(count, len(available)) 次：
        weights = [1 + 2 * len(set(t.get("tags",[])) & set(tags)) for t in available]
        item = rng.choices(available, weights=weights, k=1)[0]
        selected.append(item); available.remove(item)
12. direction == "future_bounce"  → pick([t for t in compatible if t["id"].startswith("mc2_pluck_")], 2)
    direction == "tropical_house" → pick([t for t in compatible if t["id"] in
                                     {"gm_marimba","gm_steel_drums","gm_acoustic_guitar_nylon"}], 1)
13. roles = dedupe([*preferred_roles, "bass","lead","keys","mallet","pad","guitar","wind","strings","color","vocal"])
    对每个 role：pool = compatible 中 !is_drum 且 role 相等
      count = (3 if role in preferred_roles or role == "bass" else 1)  若 preferred_roles 非空
              (3 if role in ("lead","bass","keys","mallet") else 2)    否则
14. 鼓角色顺序：kick, snare, clap, hat_closed, hat_open, shaker, rim, tom, conga, ride, crash,
    impact, cymbal, unknown_percussion
    count = 2 若 role in (kick, snare, clap, hat_closed, hat_open) 否则 1
15. selected = selected[:56]
16. rng.shuffle(selected)     # 顺序不代表推荐强弱
17. design = {"mode":"choose","direction":direction,"selection_seed":seed,"version":"palette-3",
              "preferred_roles":[...],"candidate_count":len(selected),"rules":[5 条基则 + recipe.rules]}
```

`design["rules"]` 的 5 条基则原文：

```text
1. palette是可选候选而非必须全部使用的配方；按音头、尾长、音域和段落角色选择，禁止默认每首使用同一组GM锯齿/方波/五度主音。
2. 先确定一种主角音色，再用互补伴奏和低音构成身份；多样性不等于所有乐器同时发声。
3. 需要鼓组时考虑底鼓、军鼓或拍手、细分镲与辅助打击的分工；按风格和需求决定是否使用鼓，不为凑角色添加声部。
4. 段落变化通过入口、休止、音区、力度、音长及少量音色交接完成；同轨instrument_id整曲固定，换音色须独立轨且安排不同出现区间。
5. plan解释主奏/低音/鼓的选音理由和至少一个段落对比，finish说明实际选择；不虚构侧链、EQ、实时滤波或已试听。
```

移植注意：`rng.choices` 是**有放回加权抽样后再 remove**，等价于无放回加权；`random.Random(seed)` 是 MT19937 + Python 特定 `random()` 路径。**不要**试图在 Rust 复刻完全相同的序列；应把 `seed` 持久化（`design.selection_seed`），承认“同种子不同实现给不同候选”，或自行实现 Python 兼容的 MT19937 + `random.choices`（成本高、收益低）。

### 2.3 `rhythm.py`：节奏骨架与连续性复核

四个函数，全部是纯函数（输入 `score` dict 与 `plan`（`CompositionPlan`）），无随机。

#### 2.3.1 `work_capacity(bpm, beats_per_bar, tracks, phrase_bars) -> int`

```python
budget = min(64, bpm * 64 / 60, 128 / tracks)
bars   = max(1, int(budget // beats_per_bar))
if bars >= phrase_bars: bars = bars // phrase_bars * phrase_bars
return bars * beats_per_bar
```

含义：单次工作片段最多 64 拍、按 BPM 折算的 64 秒、以及按每轨 128 复音摊分的预算，取最小；再按小节对齐到 `phrase_bars` 的整数倍。

#### 2.3.2 `anchors(score, plan) -> list[Track]`

```text
ids = plan.rhythm.anchor_track_ids
若为空 → ids = [is_drum 轨的 id][:8]
solo = 任一轨 solo
返回：id ∈ ids 且 not mute 且 gain > 0 且（无 solo 或该轨 solo）
```

#### 2.3.3 `bars_for(track, start, end, beats_per_bar) -> list[{bar, onsets}]`

```text
first = floor(start / beats_per_bar); last = ceil(end / beats_per_bar)
bars = {i: set() for i in range(first, last)}
对每个音符：若 start <= n.start < end 且 velocity > 0：
    i = floor(n.start / beats_per_bar)
    bars[i].add(round((n.start - i*beats_per_bar) * 48) / 48)   # 48 格/拍，容纳三连音
返回 [{"bar": i+1, "onsets": sorted(v)}]     # bar 从 1 开始
```

**48 格/拍量化**（`≈ 1/48 拍 = 10.4 ms @120BPM`）是唯一允许的“人性化偏移”容差。

#### 2.3.4 `rhythm_context(score, plan, section) -> dict`

```python
beat   = plan.beats_per_bar
phrase = beat * plan.rhythm.phrase_bars
owner  = 第一个满足 s.start <= section.start < s.end 的段落
reference_start = owner.start if section.start > owner.start else max(0, section.start - phrase)
reference_end   = min(reference_start + phrase, section.start)
```

输出字段（逐字）：

```json
{
  "plan": {...RhythmPlan.model_dump()...},
  "beats_per_bar": <int>,
  "bar_position_beats": round(section.start % beat, 6),
  "phrase_position_beats": round(section.start % phrase, 6),
  "timebase": "global_quarter_note_beats; bar numbers start at 1",
  "previous_bars": [{"track_id": ..., "bars": bars_for(t, max(0, section.start-phrase), section.start, beat)}],
  "reference_bars": [{"track_id": ..., "bars": bars_for(t, reference_start, reference_end, beat)}],
  "instruction": "工作片段不是新乐句；按全曲小节相位延续骨架。留白、break、变拍感须服从蓝图，不在每次请求开头重置律动。"
}
```

#### 2.3.5 `rhythm_summary(score, plan) -> dict`

对每个段落 × 每个 anchor 轨：

```text
bars = bars_for(track, section.start, section.end, beats_per_bar)
patterns = 按出现顺序去重的 onsets 列表
sequence = 每个 bar 的 patterns 索引
输出 {"section_id","track_id","first_bar","patterns","bar_pattern_ids"}
```

warning 判定（仅当 `feel != "free"`、`rhythm_role not in ("break","free","variation")`、`section.rests` 为空）：

```text
length = plan.rhythm.phrase_bars
逐组（步长 length）取 bars，要求组的起点小节在段内且组尾不越段
signatures = [tuple(onsets) for 每组前 max(1, length-1) 个非空小节]
current    = 众数签名转 set（Counter(signatures).most_common(1)[0][0]）
若 previous 与 current 均非空且 Jaccard(previous, current) = |∩|/|∪| < 0.25
  → warning {section_id, track_id, bar: group[0].bar,
             message: "相邻乐句主要起音型变化较大，请核对是否为有意变奏；不要自动量化或抹去切分。"}
```

返回：

```json
{"plan": {...}, "tracks": [...], "warnings": [...],
 "listening_evaluated": false, "method": "symbolic onset comparison; advisory only"}
```

### 2.4 `composition.py`：长曲蓝图、材料、段落编译、结构报告

这是本次移植里**代码量最大、最需要逐条对齐**的模块（364 行）。它定义了一套“先声明蓝图 → 再交材料 → 逐段编译 → 结构复核”的脚手架，全部为纯校验/变换，无生成。

#### 2.4.1 数据类

`Span`（范围）

| 字段 | 类型 | 约束 |
| --- | --- | --- |
| `start` | float | `ge=0, le=2400` |
| `end` | float | `gt=0, le=2400` |

校验：`end <= start` → `范围结束必须晚于开始`

`Theme`（主题）

| 字段 | 类型 | 约束 |
| --- | --- | --- |
| `id` | Ident | 1..60，`^[a-zA-Z0-9_-]+$` |
| `track_id` | Ident | 必须是蓝图里的轨 |
| `description` | str | 1..400 |
| `length` | float | `gt=0, le=32`（拍） |

`Section`（段落，继承 `Span`）

| 字段 | 类型 | 默认 | 约束 |
| --- | --- | --- | --- |
| `id` | Ident | — | 段内唯一 |
| `name` | str | — | 1..100 |
| `role` | str | — | 1..300 |
| `harmony` | str | `""` | max 500 |
| `energy` | `gentle`\|`balanced`\|`intense` | `balanced` | |
| `track_ids` | list[Ident] | — | 1..32，不可重复 |
| `theme_ids` | list[Ident] | `[]` | max 16 |
| `rests` | list[Span] | `[]` | max 16，**段内相对拍** |
| `rhythm_role` | `continue`\|`variation`\|`break`\|`free` | `continue` | |

`RhythmPlan`

| 字段 | 类型 | 默认 | 约束 |
| --- | --- | --- | --- |
| `phrase_bars` | int | `4` | 1..16 |
| `feel` | `straight`\|`swing`\|`free` | `straight` | |
| `anchor_track_ids` | list[Ident] | `[]` | max 8 |
| `description` | str | `""` | max 500 |

`CompositionPlan`

| 字段 | 类型 | 默认 | 约束 |
| --- | --- | --- | --- |
| `title` | str | — | 1..200 |
| `bpm` | float | — | 30..240 |
| `beats_per_bar` | int | `4` | 1..12 |
| `duration_beats` | float | — | `gt=0, le=2400` |
| `tracks` | list[Track] | — | 1..32 |
| `themes` | list[Theme] | `[]` | max 16 |
| `sections` | list[Section] | — | 1..64 |
| `rhythm` | RhythmPlan | `RhythmPlan()` | |

#### 2.4.2 `CompositionPlan` 的方法与校验

`empty_score()`：返回 `Score(title, bpm, duration=duration_beats, tracks=tracks).model_dump()`（timebase 默认 musical）。

`check_target(seconds)`：

```python
if abs(duration_beats * 60 / bpm - seconds) > 0.05:
    raise ValueError(f"蓝图与目标时长不一致：{self.duration_beats:g}拍、BPM {self.bpm:g} 等于 {self.duration_beats * 60 / self.bpm:g} 秒；要求 {seconds:g} 秒")
```

`consistent()`（`model_validator`）按序：

1. 调 `empty_score()`（触发 Score 校验，含 600 秒/复音等）
2. 任轨有音符 → `蓝图只定义空音轨，音符在材料与段落阶段编写`
3. `set(rhythm.anchor_track_ids) ⊄ track_ids` → `节奏骨架引用未知音轨`
4. 主题 ID 重复或 `theme.track_id ∉ track_ids` → `主题 ID 重复或引用未知音轨`
5. 逐段（`position` 从 0.0）：
   - 段 ID 重复 → `重复段落 ID：{section.id}`
   - `abs(section.start - position) > 1e-6` → `段落 {section.id} 从 {section.start:g} 拍开始，应接在 {position:g} 拍，边界必须连续`
   - `track_ids`/`theme_ids` 有未知引用 → `段落引用未知音轨或主题`
   - 若段引用主题但其 `track_id ∉ section.track_ids` → `段落主题必须属于本段指定声部`
   - `track_ids` 有重复 → `段落声部重复`
   - 任一 `rest.end > section.end - section.start` → `计划休止必须使用段落内相对拍数`
   - `position = section.end`
6. `abs(position - duration_beats) > 1e-6` → `最后段落结束于 {position:g} 拍，必须等于总长 {self.duration_beats:g} 拍；请修正或补齐段落`

#### 2.4.3 材料与更新操作

`MaterialNote`：与 `Note` 同，但 `id: str | None = None, max_length=100`（编译时才分配 ID）。

`Pattern`

| 字段 | 类型 | 约束 |
| --- | --- | --- |
| `id` | Ident | 与主题一一对应 |
| `track_id` | Ident | |
| `length` | float | `gt=0, le=32` |
| `events` | list[MaterialNote] | 1..256 |

`contained()`：任一 `n.start + n.duration > length + 1e-6` → `材料音符越界`

`WriteNotes`：`op="notes"`, `track_id: Ident`, `events: 1..128`

`PatternTransform`（基类）

| 字段 | 类型 | 默认 | 约束 |
| --- | --- | --- | --- |
| `start` | float | — | 0..2400 |
| `repeats` | int | `1` | 1..64 |
| `transpose` | int | `0` | -24..24 |
| `time_scale` | float | `1` | 0.25..4 |
| `velocity_scale` | float | `1` | `gt=0, le=2` |

`PlacePattern(PatternTransform)`：`op="use_pattern"`, `pattern_id: Ident`
`RepeatNotes(PatternTransform)`：`op="repeat_notes"`, `track_id: Ident`, `length: gt 0 le 32`, `events: 1..128`

`SectionDraft`：`updates: list[WriteNotes|PlacePattern|RepeatNotes]`（`discriminator="op"`，max 512）、`explanation: max 2000`

#### 2.4.4 `validate_patterns(plan, values)`

```text
patterns = TypeAdapter(list[Pattern]).validate_python(values)
themes = {t.id: t for t in plan.themes}
若 {p.id} != set(themes) 或数量不等 →
  f"材料必须与蓝图主题一一对应；要求 ID {sorted(themes)}，实际 {[p.id for p in patterns]}"
逐 pattern：
  theme = themes[pattern.id]
  pattern.track_id != theme.track_id 或 abs(pattern.length - theme.length) > 1e-6 → "材料声部和长度必须与蓝图一致"
  音符越界 → "材料音符越界"
  用蓝图轨的深拷贝 + 该 pattern 的音符（id 重新编号为 p{i}）+ Score(bpm, duration=pattern.length, tracks=[probe]) 做一次真实校验
返回 [p.model_dump() for p in patterns]
```

注意：材料校验是把 pattern 当成“从 0 开始的独立小曲”跑一遍 `Score` 校验，因此**单 pattern 也必须满足 128 复音与音符不越界**。

#### 2.4.5 `score_hash(score)`

```python
sha256(json.dumps(score, sort_keys=True, separators=(",",":"), ensure_ascii=False).encode()).hexdigest()
```

与 `store.encode` 等价（`allow_nan` 未显式传，但已验证数据无 NaN）。

#### 2.4.6 `compile_section(plan, score, patterns, section_id, payload)`

原子替换“指定段落内的候选音符”，其余段落与轨参数逐项不变。

```text
1. 找 section；不存在 → "未知段落"
2. draft = SectionDraft.model_validate(payload)
3. materials = {p.id: p for p in list[Pattern].validate_python(patterns)}
4. candidate = deepcopy(score)
5. candidate["timebase"] != "musical" 或 candidate["bpm"] != plan.bpm → "段落时基与蓝图不一致"
6. 对 section.track_ids 每个轨：
     删除满足 section.start <= n.start < section.end 的音符（半开区间！）
7. counters = {track_id: 0}；count = 全曲现有音符数
8. append(ident, note)：
     若 ident ∉ counters → "音符试图修改段落以外声部"
     若 note.start + note.duration > section.end - section.start + 1e-6 →
        f"段落音符越界：结束于相对 {note['start'] + note['duration']:g} 拍，允许上限 {section.end - section.start:g} 拍"
     count += 1；若 count > 50000 → "最多 50000 个音符"
     prefix = sha256(f"{section.id}|{ident}".encode()).hexdigest()[:20]
     note.id = f"lf_{prefix}_{counters[ident]}"
     note.start += section.start        # 相对 → 全局
     tracks[ident].events.append(note)
9. 遍历 draft.updates：
   - WriteNotes：每个 note → append(update.track_id, note.model_dump(exclude={"id"}))
   - RepeatNotes：临时构造 Pattern(id="local", track_id=update.track_id, length=update.length, events=update.events)
   - PlacePattern：pattern = materials[update.pattern_id]；不存在或 pattern.id ∉ section.theme_ids →
        "只能使用本段蓝图引用的已保存材料"
   - 展开前边界检查：
       update.start + pattern.length * update.time_scale * update.repeats > (section.end - section.start) + 1e-6 →
        f"材料展开越过段落边界：相对终点 {update.start + pattern.length * update.time_scale * update.repeats:g} 拍，本次允许上限 {section.end - section.start:g} 拍；请减少repeats、time_scale或起点start"
   - 展开（repeat 从 0 到 repeats-1，对 pattern.events 每个 note）：
       start    = update.start + (repeat * pattern.length + note.start) * update.time_scale
       duration = note.duration * update.time_scale
       pitch    = note.pitch + update.transpose
       velocity = min(1, note.velocity * update.velocity_scale)
       append(pattern.track_id, values)
10. return Score.model_validate(candidate).model_dump()
```

语义要点：

- 段落内音符按 `[start, end)` 清除，**结束边界上的音符不被清**。
- `repeat` 的展开公式是 `update.start + (repeat * pattern.length + note.start) * update.time_scale`：**括号内的部分整体乘 `time_scale`，而 `update.start` 不乘**。即“材料内偏移（含重复间距）”会缩放，“段落内起点”不缩放。移植时若写成 `(update.start + repeat*len + note.start) * scale` 会改变输出。
- 音高转置后可越界（>127 或 <0）会由最终 `Score` 校验拒绝。
- 生成的 ID 只保证段内唯一（`counter` 按轨、前缀按 `section|track`），跨段靠前缀区分。

#### 2.4.7 `structural_report(score, target_seconds=None, plan=None, section_id=None)`

返回结构（逐字键名）：

```json
{
  "status": "needs_revision" | "passed",
  "issues": [...],
  "warnings": [...],
  "scope": "sections" | "duration_and_gaps",
  "listening_evaluated": false,
  "score_sha256": "<hex>"
}
```

算法：

```text
document = Score.model_validate(score)
factor   = 60 / bpm if musical else 1
audible  = {t.id: [n for n in t.events if n.velocity > 0] for t in tracks
            if not t.mute and (not solo or t.solo) and t.gain > 0}
sections = [s for s in plan.sections if section_id is None or s.id == section_id] if plan else [None]
```

当 `target_seconds` 给出且 `abs(document.seconds - target_seconds) > 0.05` → issue `{"code":"duration_mismatch","message":"实际曲长与明确目标时长不一致"}`

对每个 section（或整曲）：

```text
(start, end) = (section.start, section.end) 或 (0, document.duration)
intervals = 每个 audible 音符与 [start,end) 的交集区间；present = 出现的轨 id
若 section：intervals += [(start + r.start, start + r.end) for r in section.rests]
   full_rest 判定：按 r.start 排序，从 0 起贪心合并，若合并终点 >= (end-start)-1e-6 则全段休止
   非全段休止时：对 set(section.track_ids) - present 每个轨 →
     issue {"code":"missing_track","section_id","track_id","message":"本段缺少蓝图指定声部"}
gap 计算：按 (left,right) 排序扫描，left > position 记缺口，position = max(position, right)；末尾未覆盖补 (position,end)
max_gap = min(8.0, max(2.0, (end-start) * factor * 0.4))        # 秒
缺口换算后 (right-left)*factor > max_gap →
  issue {"code":"unplanned_silence","section_id","start_seconds":round(...,3),"end_seconds":round(...,3),
         "local_start":round(left-start,6),"local_end":round(right-start,6),"timebase":...,
         "message": f"本段相对 {left-start:g} 至 {right-start:g} {'拍'或'秒'} 存在未计划的长空白，请补写该范围，保持蓝图与曲长不变"}
若 plan 且 section_id is None：
  signature = tuple((ident, tuple(sorted((round(n.start-start,6), round(n.duration,6), n.pitch, n.velocity, n.drum or "")))) for ident 排序)
  若与上一段 signature 完全相同 → warning {"code":"identical_section","section_id","previous_section_id",
        "message":"相邻段落的可听音符完全相同，请结合曲式试听重复是否合适"}
```

最后：`section_id is None` 且无任何可听音符 → issue `{"code":"no_audible_notes","message":"没有可听声部"}`。

四个 issue code：`duration_mismatch`、`missing_track`、`unplanned_silence`、`no_audible_notes`；一个 warning code：`identical_section`。

### 2.5 乐理与风格表（来自 `resources/`，为数据而非代码）

#### 2.5.1 七种自然调式（`resources/music-knowledge/01-modes.md`，半音相对主音）

| 调式 | 半音位置 | 与大小调差异 |
| --- | --- | --- |
| Ionian | `0, 2, 4, 5, 7, 9, 11` | 自然大调 |
| Dorian | `0, 2, 3, 5, 7, 9, 10` | 自然小调升高第六级 |
| Phrygian | `0, 1, 3, 5, 7, 8, 10` | 自然小调降低第二级 |
| Lydian | `0, 2, 4, 6, 7, 9, 11` | 大调升高第四级 |
| Mixolydian | `0, 2, 4, 5, 7, 9, 10` | 大调降低第七级 |
| Aeolian | `0, 2, 3, 5, 7, 8, 10` | 自然小调 |
| Locrian | `0, 1, 3, 5, 6, 8, 10` | 小二度、减五度等共同改变稳定性 |

“这七张表是**音高结构**，不是情绪标签”；文档还强调写 `key: D Dorian` 不能自动建立 D 主音。除七调式外，同一文档提到“自然、和声、旋律小调是不同组织方式”，但**没有给半音表**；五声音阶只在风格规则里以文字出现（`folk`/`chinese`），**没有音级数值表**。

#### 2.5.2 和弦配置示范（`02-melody-harmony.md`，非强制循环）

| 和弦 | 低音 | 中高声部（MIDI 音名） |
| --- | --- | --- |
| Am | A2 | A3 C4 E4 |
| F | F2 | A3 C4 F4 |
| C | C3 | G3 C4 E4 |
| G | G2 | G3 B3 D4 |

同一文档的原创动机表（A 小调、4/4、单一拨弦音色，起点按拍）：

| 起点（拍） | 音名 / MIDI | 长度（拍） |
| --- | --- | --- |
| 0.50 | A4 / 69 | 0.25 |
| 0.75 | C5 / 72 | 0.25 |
| 1.50 | E5 / 76 | 0.50 |
| 2.75 | C5 / 72 | 0.25 |
| 3.50 | B4 / 71 | 0.25 |
| 4.50 | A4 / 69 | 0.25 |
| 4.75 | C5 / 72 | 0.25 |
| 5.50 | E5 / 76 | 0.50 |
| 6.75 | C5 / 72 | 0.25 |
| 7.00 | A4 / 69 | 0.50 |

#### 2.5.3 节奏/律动网格（`06-drums-bass-groove.md`）

4/4 起步网格（`X` 主重音、`x` 轻触发、`.` 空），每组四格为一拍：

| 声部 | 第 1 拍 | 第 2 拍 | 第 3 拍 | 第 4 拍 |
| --- | --- | --- | --- | --- |
| 底鼓 | `X...` | `X...` | `X...` | `X...` |
| clap／snare | `....` | `X...` | `....` | `X...` |
| open hat | `..X.` | `..x.` | `..X.` | `..x.` |
| 可选 closed hat | `x..x` | `x..x` | `x..x` | `x..x` |

主/弱触发幅度比建议 `约 1:0.6`（明确标注“仅是比较起点，amp 与感知响度不线性”）。
反拍低音练习：底鼓在 `0, 1, 2, 3`，低音在 `0.5, 1.5, 2.5, 3.5`，低音有效长度先试 `0.30` 拍。

Swing 定义（Roger Linn）：

```text
一对十六分音符占 0.5 个四分音符拍；比例为 s 时，第二个音位置 = 0.5s
相对直拍的延迟 = 0.5(s - 0.5) 拍
例：s=0.58 → 延迟 0.04 拍 → @128BPM ≈ 18.75 ms；PPQ 960 时 ≈ 38 tick（需确定性取整）
只移动每对中的第二个（从 0 编号为奇数格）
```

#### 2.5.4 `resources/composition/examples.json`（8 条，逐字）

| id | title | genres | sources | example | caution |
| --- | --- | --- | --- | --- | --- |
| `time_conversion` | 精确时长与拍数 | `all` | — | `120秒、128 BPM：120×128/60=256拍；4/4为64小节。187秒、120 BPM则为374拍，不应四舍五入成384拍。` | `算例不是默认BPM或强制长度；以用户要求为准。` |
| `a_major` | A大调音高映射 | `all` | `omt_scales` | `A大调音级1..7为A B C# D E F# G#；以A4=MIDI69为起点是69,71,73,74,76,78,80。微型动机可取1—2—3—5，回答回到3—2—1并改变句尾时值。` | `原创微型示意，不默认所有任务都用A大调；F自然音不属于其基本音阶，使用时要有借用或经过意图。` |
| `house_grid` | 4/4四踩与反拍 | `edm` | `ableton_linear` | `小节起点0、四分音符=1拍：kick起音[0,1,2,3]，hat可在[0.5,1.5,2.5,3.5]；下一小节从4开始。各鼓分别建轨，类别与采样一致。` | `House入门骨架，不强制覆盖DnB、半拍或用户指定鼓点。` |
| `halftime_grid` | 半拍与局部滚奏 | `hiphop`, `edm` | `ni_trap`, `ni_electronic` | `4/4小节以0开始时第三拍为start=2，可作半拍snare重心。三连八分可取一拍内0、1/3、2/3偏移；三十二分间隔为0.125拍。` | `只在风格匹配时采用，滚奏不等于全曲持续碎音，所有音符必须留在曲尾内。` |
| `swing_grid` | 非等分八分 | `jazz`, `hiphop` | `omt_syncopation` | `一拍内两个八分起音为0和0.6，下一拍仍从1开始，可作温和不等分示意；2:1三连式第二音约0.6667。` | `两者都不是所有速度的固定答案，不以全体随机时序偏移替代摇摆。` |
| `guide_tones` | ii–V–I性质音连接 | `jazz`, `pop`, `latin` | `yamaha_jazz`, `omt_function` | `Dm7→G7→Cmaj7，先跟踪F/C→F/B→E/B这一对内声部，低音另给D→G→C；再按需要补颜色音。` | `功能和声示意，不要求调式或循环音乐都用ii–V–I，也不直接套用固定音高。` |
| `son_clave` | 两小节son clave坐标 | `latin` | `yamaha_latin` | `两小节4/4、起点0：3–2方向可用[0,1.5,3,5,6]；2–3方向可用[1,2,4,5.5,7]。这五击描述两小节关系，不是五连音。` | `只解释son clave，不强制bossa/samba使用；先明确方向，不每小节任意翻转。` |
| `compound_meter` | 复合拍与奇数分组 | `folk`, `rock`, `orchestral` | `omt_syncopation` | `以四分音符为拍：6/8小节长3拍，两组附点四分重心为0、1.5；7/8按2+2+3个八分分组，小节长3.5拍，组起点为0、1、2。` | `BPM也是四分音符基准，用户给附点四分速度时先换算；没有独立time_signature字段。` |

#### 2.5.5 结构模板（`03-arrangement.md`，明确“是方案不是定律”）

模板 A（4/4、128 BPM、64 小节、主体约 120 秒）：

| 小节 | 功能 | 主要听觉任务 |
| --- | --- | --- |
| 1–8 | 核心律动与预告 | 提早让人知道节奏身份，透露部分 hook |
| 9–24 | 主题成立 | 主角完整出现，伴奏留出空间 |
| 25–32 | 对比 | 减少低频或密度，保留可辨认线索 |
| 33–40 | 准备返回 | 一个明确的变化方向，安排落点前空间 |
| 41–56 | 返回与发展 | 恢复低频；主题有一项有意义的变化 |
| 57–64 | 收束 | 减少材料、保留句尾和尾音的结束逻辑 |

模板 B（4/4、128 BPM、128 小节、主体约 240 秒）：

| 小节 | 功能 | 可选择的变化 |
| --- | --- | --- |
| 1–16 | 引入 | 鼓的身份与空间逐步建立 |
| 17–48 | 核心循环 | 每次只把一个声部推到注意力前方 |
| 49–64 | 织体对比 | 缩窄频带、替换一类打击或改变尾音 |
| 65–96 | 核心返回 | 让熟悉材料以新关系出现 |
| 97–112 | 拆解 | 撤去主角、回应或空间层 |
| 113–128 | 退出 | 留出有意的衔接或明确终止 |

三尺度表：`1–2 小节`（核心循环推动力）/ `4–8 小节`（反复的呼吸、预期与回应）/ `8–32 小节及以上`（声部角色与能量发展）。时间实例：`4/4、128 BPM 时一小节为 1.875 秒，8 小节为 15 秒，16 小节为 30 秒`。

注意文档中的一句硬限制（与代码 `duration le=2400` 一致，但表述不同）：`现有结构化乐谱上限为 128 小节`（128×4=512 拍，远小于 2400 拍；说明风格文档面向短曲实践，代码上限更宽）。

#### 2.5.6 10 个风格（`styles.json`）的 `modules`/`mix`/`rules`

风格 key 集合：`edm, hiphop, pop, rock, jazz, orchestral, ambient, folk, latin, game`。每项字段：`title, sources, modules, mix, rules`。

| 风格 | title | modules | mix（逐字） |
| --- | --- | --- | --- |
| `edm` | 电子舞曲 | `transitions`, `humanize`, `corpus` | `不改鼓点与音色，优先协调底鼓、sub和主奏电平；铺底退后，检查高潮是否因全轨同增而拥挤。` |
| `hiphop` | Hip-Hop与节拍 | `humanize`, `transitions`, `corpus` | `不改音符和音色，保留底鼓/军鼓身份与贝斯重心，背景旋律电平不要遮盖用户预留的人声空间。` |
| `pop` | 流行与R&B | `phrase`, `voice_leading`, `transitions`, `corpus` | `不改乐谱，让主旋律或人声元音处于前景，伴奏适度后退，副歌层次保留动态余量。` |
| `rock` | 摇滚乐队 | `humanize`, `phrase`, `transitions`, `corpus` | `不重写riff，协调鼓、贝斯、吉他与主奏的电平和声像；不能靠复制同一采样宣称真实双录吉他。` |
| `jazz` | 爵士与融合 | `voice_leading`, `phrase`, `humanize` | `保留和声与音符，协调独奏前景、comping与低音；声像适度，避免鼓镲持续盖住独奏。` |
| `orchestral` | 管弦与影视 | `voice_leading`, `phrase`, `transitions` | `不修改配器，仅协调已有弦乐、木管、铜管与打击层次；参考传统座位只作声像起点，不伪称真实厅堂空间。` |
| `ambient` | 氛围与极简空间 | `loop`, `transitions` | `不增加音符或效果，平衡持续纹理与点状前景，避免低频常驻堆积；声像调整不等于生成混响空间。` |
| `folk` | 民谣与地域色彩 | `cultural`, `phrase`, `humanize` | `不换乐器或调式，让旋律与拨弦伴奏保持自然主次；对不准确的地域音色只说明近似，不能靠混音宣称修复。` |
| `latin` | 拉丁律动 | `cultural`, `humanize`, `voice_leading` | `保留节奏关系，只平衡低音、钢琴/吉他和各打击声部；不能通过随机声像或增益宣称纠正clave方向。` |
| `game` | 游戏主题与场景音乐 | `loop`, `transitions`, `phrase`, `corpus` | `不改主题和循环结构，让背景层退后、关键动机清楚；当前没有交互引擎或动态混音状态，不声称已交付互动音乐系统。` |

每风格 8 条 `rules`（共 80 条，原文在 `styles.json`，Rust 侧应原样打包；下面给 `edm` 的 8 条作为结构样例）：

```text
1 先区分四踩、碎拍、半拍与极简脉冲，再选择节奏骨架；EDM不等于永远四踩加锯齿。
2 写一个能单独识别的节奏或旋律hook，低音与主奏可问答，不需要每层都连续十六分音符。
3 舞曲段落常以乐句组推进，可用8/16小节作起点；若目标时长较短，缩短铺垫，不能为凑模板超时。
4 让底鼓与低音起音、音长形成关系，低区避免长音重叠成团；sub保持克制的音高运动。
5 build可用节奏缩短、音区上移与暂时减法；当前不能生成滤波或侧链自动化，不把口头描述当成实际效果。
6 drop先确保节奏重心和主题辨认度，再添对位或打击。两个drop至少在旋律回答、低音节奏或配器中有一项区别。
7 break可以保留主题骨架或共同音，回到主段时让同一动机重新获得能量，避免像切换到另一首歌。
8 收尾按用途选择完整落点或适于继续混接的节拍材料；没有用户要求时不制造很长DJ头尾。
```

即：`rules` 每条都是“可执行约束 + 能力边界声明”，不含具体音符数值。

#### 2.5.7 47 个细分风格（`substyles.json`）

字段：`genre, title, aliases, sources, rules, featured, option_label, instrument_roles`。`featured=true` 的进入 `production_options()` 的 `directions`。

| id | genre | option_label | featured | instrument_roles |
| --- | --- | --- | --- | --- |
| `future_bounce` | edm | Future Bounce | ✔ | lead,bass,mallet |
| `tropical_house` | edm | Tropical House | ✔ | mallet,guitar,wind |
| `deep_house` | edm | Deep House | — | lead,bass,keys |
| `melodic_house` | edm | Melodic / Progressive House | — | lead,bass,keys |
| `future_bass` | edm | Future Bass | — | lead,bass,keys |
| `garage` | edm | UK Garage / 2-Step | — | lead,bass,keys |
| `house` | edm | House | — | lead,bass,keys |
| `techno` | edm | Techno | ✔ | bass,lead,pad |
| `trance` | edm | Trance旋律取向 | — | lead,bass,keys |
| `dnb` | edm | Drum and Bass | ✔ | bass,keys,pad |
| `dubstep` | edm | Dubstep半拍 | — | lead,bass,keys |
| `boombap` | hiphop | Boom Bap | ✔ | bass,keys,pad |
| `trap` | hiphop | Trap | ✔ | bass,lead,pad |
| `lofi` | hiphop | Lo-fi | ✔ | keys,guitar,mallet |
| `ballad` | pop | 抒情流行 | ✔ | keys,strings,guitar |
| `rnb` | pop | R&B / Neo-soul | ✔ | keys,guitar,bass |
| `synthpop` | pop | Synth-pop | ✔ | lead,pad,bass |
| `hardrock` | rock | Hard Rock / Metal | ✔ | guitar,bass,keys |
| `punk` | rock | Punk | ✔ | guitar,bass,keys |
| `progressive` | rock | Progressive Rock | ✔ | guitar,bass,keys |
| `swing` | jazz | Swing | ✔ | keys,wind,bass |
| `bebop` | jazz | Bebop | ✔ | wind,keys,bass |
| `modal` | jazz | Modal Jazz | ✔ | keys,wind,pad |
| `fusion` | jazz | Fusion | ✔ | guitar,keys,bass |
| `chamber` | orchestral | 室内乐 | ✔ | strings,wind,bass |
| `epic` | orchestral | 史诗管弦 | ✔ | strings,wind,bass |
| `underscore` | orchestral | 对白衬底 | ✔ | strings,pad,keys |
| `minimal` | ambient | 极简氛围 | ✔ | pad,keys,mallet |
| `drone` | ambient | Drone持续音 | ✔ | pad,strings,bass |
| `chinese` | folk | 国风五声 | ✔ | wind,strings,color |
| `celtic` | folk | 凯尔特民谣 | ✔ | guitar,wind,strings |
| `acoustic` | folk | 原声民谣 | ✔ | guitar,bass,keys |
| `bossa` | latin | Bossa Nova | ✔ | keys,guitar,bass |
| `salsa` | latin | Salsa | ✔ | keys,guitar,bass |
| `samba` | latin | Samba | ✔ | keys,guitar,bass |
| `chiptune` | game | Chiptune / 8-bit | ✔ | lead,bass,pad |
| `exploration` | game | 探索场景 | ✔ | lead,keys,mallet |
| `battle` | game | 战斗主题 | ✔ | strings,lead,bass |
| `instrumental_hiphop` | hiphop | 器乐 Hip-Hop | ✔ | bass,keys,pad |
| `dancepop` | pop | Dance-pop | ✔ | keys,guitar,bass |
| `bluesrock` | rock | Blues Rock | ✔ | guitar,keys,bass |
| `lyrical` | orchestral | 抒情管弦 | ✔ | strings,wind,bass |
| `soundscape` | ambient | 空间纹理 | ✔ | pad,mallet,wind |
| `meditative` | ambient | 冥想氛围 | ✔ | keys,pad,wind |
| `fingerstyle` | folk | 指弹民谣 | ✔ | guitar,bass,strings |
| `tango` | latin | Tango | ✔ | keys,strings,bass |
| `puzzle` | game | 解谜场景 | ✔ | mallet,keys,wind |

别名（`aliases`）示例：

- `future_bounce`: `future house / future bounce / 未来浩室 / 弹跳浩室`
- `tropical_house`: `tropical house / tropical / 热带浩室 / 热带舞曲`
- `dnb`: `drum and bass / drum & bass / dnb / d&b / jungle / liquid`
- `chinese`: `国风 / 中国风 / 古风 / 国风五声`
- `chiptune`: `chiptune / 8-bit / 8bit / 芯片`
- `progressive`: `progressive rock / prog rock / 前卫摇滚 / 奇数拍`

每个细分 2–3 条 `rules`（共 47 组；实测分布：**9 组 2 条、38 组 3 条**），结构与 `palette.DIRECTIONS.rules` 同源但**内容独立、更长**。例如 `future_bounce`：

```text
1 以原创、可哼唱的hook为核心，短拨奏与低音切分形成弹跳；不默认锯齿/五度音色叠满。
2 轻键盘或拨弦呈示主题，高潮通过主题回归、音区与回应层改变；第二次高潮须有有意的变奏而非原样复制。
3 底鼓、拍手或军鼓、开闭镲、辅助打击分工，鼓句尾和撤拍服从旋律呼吸。
```

**注意**：`palette.py` 的 `DIRECTIONS` 与 `substyles.json` 是**两套并存的规则文本**（前者 11 条、供音色选择，后者 47 条、供手册），id 有交叉但内容不同。移植时两份都要带。

#### 2.5.8 19 个指导模块（`modules.json`）

| id | title | rules 数 | sources |
| --- | --- | --- | --- |
| `capabilities` | 需求优先级与可实现边界 | 6 | — |
| `blueprint` | 时间预算与结构蓝图 | 6 | ableton_arc, ableton_forms |
| `motif` | 主题动机与旋律轮廓 | 6 | berklee_motif, ableton_contour |
| `phrase` | 乐句、问答与呼吸 | 6 | omt_sentence, omt_period, omt_cadence |
| `harmony` | 调性、和声节奏与色彩 | 6 | omt_function, omt_pop, omt_scales |
| `voice_leading` | 声部连接与对位分工 | 6 | omt_function, omt_cadence, yamaha_jazz |
| `rhythm` | 节拍、切分与鼓组语法 | 6 | omt_syncopation, ableton_linear, ni_electronic |
| `bass` | 低音与底鼓关系 | 6 | ni_electronic, yamaha_latin, yamaha_jazz |
| `texture` | 配器、音区与主次层次 | 6 | vsl_violin, vsl_flute, vsl_oboe, ableton_subtractive |
| `development` | 发展、重复与段落身份 | 6 | ableton_mutation, ableton_unique, berklee_motif |
| `transitions` | 连接、高潮与收尾 | 6 | ableton_arc, ableton_unique, ableton_silence |
| `humanize` | 力度、时值与演奏近似 | 6 | ableton_linear, berklee_motif |
| `mixing` | 受控基础混音 | 6 | ni_electronic, vsl_flute |
| `delivery` | 完成前乐谱检查 | 6 | — |
| `mix_review` | 辅助混音专用验收 | 6 | — |
| `loop` | 循环与场景背景 | 6 | ableton_mutation, ableton_silence |
| `cultural` | 地域线索与混合风格边界 | 6 | omt_scales, yamaha_latin |
| `rhythm_continuity` | 跨小节与跨段节奏连续性 | **7** | omt_hypermeter, omt_sentence, ableton_bars, ableton_swing |
| `corpus` | 本机语料的律动与时值参照 | **9** | — |

`rhythm_continuity` 的 7 条是长曲移植的关键约束，逐字：

```text
1 先建立脉冲、拍内细分与一至两小节骨架，再组织为四或八小节乐句；四小节是常见选择，不是自由节奏、奇数拍或乐句扩展的硬门槛。
2 鼓、低音与伴奏至少保留一个可辨识的节奏支点。旋律、音高、力度与配器可以发展，不要求每个声部同时换节奏；稳定鼓型重复不是错误。
3 常规律动乐句中先确立重复或对应关系，句尾可用短fill、休止或反拍引入下一句；fill服务于段落，不能每小节自动加花，结束后确认接回预定拍位。
4 切分、swing与微时值偏移保持一致的细分参照和重音关系，不把随机错位当人性化。不要强制量化自由节奏，也不要抹掉已建立的切分。
5 技术分片只控制请求大小，不是新乐句。用全曲小节位置和已写完整小节起音型续写，分片中途不得重新从第一个小节开始节奏循环。
6 长曲蓝图rhythm标明phrase_bars、feel与anchor_track_ids；段落rhythm_role标明延续、变奏、间奏或自由节奏。主体沿用骨架，break和有意节奏切换要在蓝图内明确。
7 复核比较乐句内部与接缝的起音型、重音、低音与鼓的配合，以及fill后的回拍；符号相似度只提供疑点，不是听感验收。
```

`capabilities` 的 6 条（能力边界，直接影响 API 允许字段）：

```text
1 用户明确指定的调性、时长、保留声部和编曲模式优先；本手册是可选方法，不能用风格惯例覆盖需求。相互冲突时说明所作取舍。
2 只输出符号乐谱与受控操作。可用参数为音高、起音、音长、力度、音色ID及声部gain/pan/mute/solo；不能声称实现了EQ、压缩、侧链、混响、滤波自动化或音高弯曲。
3 采样音色ID必须来自当前palette；鼓一轨一个采样类别。有音高贝斯用乐器轨，不能靠改变鼓轨pitch模拟808旋律。
4 人声采样仅为固定元音/合唱，不演唱歌词；用户要求纯器乐时不选vocal音色。相同采样复制和左右分置不等于真实双轨录音。
5 只输出可审阅的音乐决策与结果摘要，不输出隐含推理。不声称已听过作品；乐谱自查、工程测量和人工听感必须区分。
6 辅助混音不改写音符、音色、时序、曲式和轨数；续写不重置已有轨。发现需重编问题应在说明中列建议，不越权执行。
```

`delivery` 的第 4 条给出写谱批次上限，与 API 无关但影响 Agent 行为：`每批4至16音符适合可视化`。

#### 2.5.9 资料来源（`sources.json`，29 个）

`Open Music Theory`（8：sentence/period/function/cadence/syncopation/popRockHarmony/scales2/hypermeter）、`Ableton / Dennis DeSantis`（8：contour/arc/subtractive/mutation/unique/linear/forms/silence + bars/swing）、`Native Instruments`（6：future_house/tropical_house/electronic/dnb/trap + 2）、`Berklee Online / Andrea Stolpe`（motif）、`VSL`（violin/flute/oboe）、`Yamaha`（latin/jazz）。每项含 `name, publisher, url`（`name` 字段在本地多数为空，仅 `publisher`/`url` 有值）。

### 2.6 随机与种子

| 位置 | 用法 |
| --- | --- |
| `Score.seed`（0..2^31-1，默认 1） | 只用于渲染时鼓噪声：`rng = np.random.default_rng(score.seed)`，`rng.uniform(-1,1,len(t))`（`offline.py:111,78`） |
| `palette.py` | `secrets.token_hex(8)` 或调用方传入 `palette_seed`；`random.Random(seed)`；种子写回 `design.selection_seed` |
| 作曲/编曲 | **无随机**。没有任何“按种子生成音符”的代码 |
| MIDI 导入 | 无随机 |
| `scheduler` | 先到先执行，无随机 |

Rust 侧要复现渲染结果，只需复现“以 seed 初始化的 PCG64 噪声序列”；若放弃字节级一致，可退化为任意确定性 PRNG，但必须在 `analysis.json` 或 manifest 里记录实现版本。

---
## 3. 指导系统（`guidance.py` + `docs/composition-guidance.md`）

### 3.1 常量与文件

```python
VERSION = "2026.09.25.1"
FILES   = ("sources.json", "modules.json", "styles.json", "substyles.json", "examples.json")
BASE_MODULES = ("capabilities", "blueprint", "motif", "harmony", "rhythm",
                "rhythm_continuity", "bass", "texture", "development", "delivery")
```

数据根：`Path(os.environ.get("MUSIC_AGENT_RESOURCES", <repo>/resources)) / "composition"`（`MUSIC_AGENT_RESOURCES` 由桌面/插件在启动时注入，值形如 `<resources>/resources`）。

### 3.2 `library()`

```text
root = ... / "composition"
stamps = tuple((root / name).stat().st_mtime_ns for name in FILES)
return deepcopy(_load(str(root), stamps))
```

- `_load` 有 `lru_cache(maxsize=4)`，缓存键 `(root, mtime 元组)` ⇒ **文件改动会自动失效**
- 内容哈希：`digest = sha256(); for name: digest.update(name.encode() + b"\0" + raw)` → `result["sha256"]`
- 任一文件缺失/损坏 → `ValueError("编曲指导库缺失或损坏，请重新安装完整应用包")`
- 返回结构：`{"version", "sources", "modules", "styles", "substyles", "examples", "sha256"}`

### 3.3 `contains(text, alias)`：别名匹配（含否定词规避）

```python
text  = unicodedata.normalize("NFKC", text).casefold()
alias = unicodedata.normalize("NFKC", alias).casefold()
pattern = re.escape(alias)
if re.search(r"[a-z]", alias):                       # 仅当别名含拉丁字母时加词边界
    pattern = r"(?<![a-z0-9])" + pattern + r"(?![a-z0-9])"
for match in re.finditer(pattern, text):
    if not re.search(r"(?:不要|不想要|避免|不是|别用|非|not\s+|no\s+|without\s+)\s*$",
                     text[max(0, match.start()-16): match.start()]):
        return True
return False
```

- 中文别名不加边界（`housekeeping` 不会被 `house` 命中，是因为拉丁别名有边界；中文靠“前 16 字符内不得以否定词结尾”）
- 否定词表：`不要`、`不想要`、`避免`、`不是`、`别用`、`非`、`not\s+`、`no\s+`、`without\s+`

### 3.4 `route_genre(brief, choices, profiles) -> str`

```text
choices["genre"] != "auto" → 直接返回
data = library()
for text in (choices["substyle"], brief):          # 细分优先于原始文本
    for variant in data["substyles"].values():
        if any(contains(text, alias) for alias in variant["aliases"]): return variant["genre"]
    for genre, profile in profiles.items():
        if any(contains(text, word) for word in profile["keywords"]): return genre
return "pop"                                        # 保守默认
```

### 3.5 `matching_substyles(genre, text) -> list[str]`

```text
对每个 (ident, variant)：
   aliases = [alias for alias in variant["aliases"] if contains(text, alias)]
   若 variant["genre"] == genre 且 aliases 非空 → matches.append((max(map(len, aliases)), ident))
sorted(matches, reverse=True) → 取前 2 个 ident
```

排序键是 `(最长命中别名长度, ident)` **降序**，注释原文：`长名称优先，避免 Future House 被通用 House 路线遮盖。`

### 3.6 `handbook(genre, brief, choices, work_mode="arrange", *, substyle_ids=None) -> dict`

```text
work_mode not in ("arrange","mix","legacy") → ValueError("未知编曲指导模式")
data = library(); profile = data["styles"][genre]

若 work_mode == "mix"：
    ids   = ["capabilities", "mixing", "mix_review"]
    style = {"title": profile["title"], "rules": [profile["mix"]], "sources": profile["sources"]}
否则：
    ids = dedupe([*BASE_MODULES, *profile["modules"], "mixing"])      # 13 条左右
    if choices["focus"] == "melody" and "phrase" not in ids: ids.append("phrase")
    style = {k: profile[k] for k in ("title","rules","sources")}
    selected_ids = matching_substyles(genre, choices["substyle"] or brief) if substyle_ids is None else substyle_ids
    selected = [{id, title, rules, sources} for 匹配 ident 且 genre 相同][:2]

modules  = [{"id": ident, **data["modules"][ident]} for ident in ids]
examples = [] if mix else [{id, title, example, caution, sources} for 该 example 的 genres 含 "all" 或 genre]
source_ids = sorted({source for group in [*modules, style, *selected, *examples] for source in group["sources"]})
```

返回（逐字键）：

```json
{
  "version": "2026.09.25.1",
  "sha256": "<五个 JSON 的合并哈希>",
  "mode": "arrange|mix|legacy",
  "policy": "用户明确需求与操作权限优先；指南为条件性方法，不是所有风格必须遵守的硬规则。未匹配细分保留原要求，不声称已经有专门路线。",
  "modules": [...], "style": {...}, "substyles": [...], "examples": [...],
  "sources": {"<source_id>": {...}},
  "provenance": "资料概念经独立归纳；具体参数建议、协议限制和检查流程为本应用的工程化设计，不是资料原文或音质保证。原资料检索2026-09-23；节奏连续性资料检索2026-09-25。"
}
```

**长度上限**：`len(json.dumps(result, ensure_ascii=False)) > 18000` → `ValueError("编曲指导超过上下文预算，请精简已选择模块")`（按字符数，非字节数）。

### 3.7 `production.py`：偏好 → 制作计划

`ProductionBrief` 即“偏好 schema”（第 1.10 节已列字段；完整枚举见该节）。`production_options()`：

```json
{"version": "<guidance version>",
 "genres": [{"id": "<genre>", "directions": [{"id": "<substyle id>", "label": "<option_label>"}]}]}
```

只列 `featured=true` 的细分，`genres` 顺序 = `PROFILES` 的插入顺序（edm, hiphop, pop, rock, jazz, orchestral, ambient, folk, latin, game）。

`PROFILES`（10 条，`name` / `keywords` / `guidance` 逐字）：

| genre | name | keywords | guidance |
| --- | --- | --- | --- |
| `edm` | 电子舞曲制作 | 电音, 电子舞曲, edm, techno, house, trance, dubstep | 先明确细分方向、主角音色和律动，不把EDM等同锯齿主奏加四拍底鼓。旋律型弹跳、热带、半拍、车库、Techno与碎拍需要不同音头和配器。按目标时长设计段落，常见16/32小节不是硬规则。高潮靠主题、留白、鼓密度和音区变化，底鼓与贝斯互补；不把更多声部等同更强能量，不伪称有压缩侧链或实时滤波。 |
| `hiphop` | Hip-Hop / 节拍制作 | hiphop, hip-hop, 嘻哈, 说唱, trap, lofi, lo-fi | 先定鼓点、摇摆或半拍律动，底鼓与低音相互留空，军鼓形成重心。2/4/8小节循环每轮加入有限变化，主歌给人声或主旋律留空间，副歌通过密度和音域对比突出。不能声称采样包含歌词；需要说唱歌词时说明当前只支持伴奏和元音。 |
| `pop` | 流行歌曲编配 | 流行, pop, r&b, rnb | 明确可记忆的hook，主歌与副歌有和声/配器对比，旋律按句呼吸而非等长网格堆叠。贝斯支持根音与连接音，键盘/吉他伴奏错开音区；第二遍副歌增加对位而不是整体加音量。 |
| `rock` | 摇滚乐队编配 | 摇滚, rock, metal, 金属, 朋克, punk | 围绕riff与乐队问答构建段落，吉他与贝斯节奏一致处突出重音、不同处形成推进。鼓组需有过门与乐句结尾，失真吉他避免低音区密集三度。采样不能模拟真实扫弦、弯音与完整吉他箱体链，不夸大真实性。 |
| `jazz` | 爵士与融合编配 | 爵士, jazz, swing, fusion | 先确定swing或straight八分，和声考虑七和弦/延伸音与顺畅声部连接。低音可walking或稀疏根音，键盘comping不压住独奏；旋律有弱起、切分、停顿与动机发展。铜管/萨克斯写自然换气，避免所有乐器同时长句。 |
| `orchestral` | 管弦与影视配器 | 管弦, 交响, 古典, 电影, 影视, orchestral, cinematic | 按弦乐/木管/铜管/打击分工，主题、对位与低音必须清晰。用音区、织体、配器与力度塑造弧线，高潮前保留动态空间。避免所有声部同度铺满；长句考虑换弓换气，采样不支持复杂奏法时不要冒称真实演奏。 |
| `ambient` | 氛围与空间编配 | 氛围, ambient, 冥想, 治愈, 空间, 轻音乐 | 减少事件密度，以缓慢和声、延音纹理和局部动机演变构成；留出空白，低频保持克制。使用软音头铺底与钟琴点缀，避免无意义的长静音；段落间用音域与纹理变化，不声称已添加未实现的混响插件。 |
| `folk` | 民谣与民族色彩编配 | 民谣, 民族, 国风, 中国风, folk, world, 古风 | 先明确文化地域线索，不把不同民族音色随意混成同一种风格。旋律按演奏音域与呼吸发展，拨弦与木管负责不同层次。根据要求选择五声音阶或其他音阶，不能把班卓、筝、西塔琴视为可互换。 |
| `latin` | 拉丁与律动编配 | 拉丁, latin, bossa, salsa, 桑巴, 波萨 | 根据用户细分风格确定clave或bossa型节奏，不混淆不同节奏传统。贝斯、钢琴与打击错位协作，主旋律保持句法；鼓点数量服从律动，不全程四踩。为每个打击声部设置独立采样和力度变化。 |
| `game` | 游戏与主题音乐制作 | 游戏, game, 8bit, 8-bit, 芯片, chiptune | 先确定场景和主题动机，循环段的和声与尾部衔接要自然，重要事件前给音频留空间。电子主音与管弦色彩按场景选，不默认所有游戏都是8bit；节奏、低音与主题分层，尾声按用户是否循环决定。 |

`production_plan(brief, preferences=None, work_mode="arrange", *, palette_seed=None)`：

```text
choices = ProductionBrief.model_validate(preferences or {}).model_dump()
若 choices["direction"] != "auto"：
    variant = library()["substyles"].get(direction)；不存在 → "未知风格方向，请重新选择"
    choices["genre"] not in ("auto", variant["genre"]) → "风格方向与主要曲风不一致，请重新选择"
    genre = variant["genre"]; substyle_ids = [direction]; source = "selection"
否则：
    genre = route_genre(brief, choices, PROFILES)
    substyle_ids = matching_substyles(genre, choices["substyle"] or brief)
    source = "custom" if choices["substyle"] else "brief"
direction_id = substyle_ids[0] or None
direction = variants.get(direction_id, {})
selected, sound_design = select_palette(entries, genre, brief, choices, work_mode, palette_seed,
                                        direction_id=direction_id,
                                        preferred_roles=direction.get("instrument_roles", []))
```

返回字段：

| 字段 | 说明 |
| --- | --- |
| `genre` | 解析后的 10 大风格之一 |
| `direction` | `{"id": direction_id, "source": selection\|custom\|brief, "label": option_label 或 title 或 "自定义 / 自动"}` |
| `sound_design` | `palette.select_palette` 的 `design`（含 `mode:"choose"`/`"preserve"`、`selection_seed`、`version:"palette-3"`、`candidate_count`、`rules`） |
| `specialist` | `PROFILES[genre]["name"]` |
| `guidance` | `work_mode=="mix"` 时固定为 `仅调整现有声部基础混音，不改乐谱与音色。`，否则 `PROFILES[genre]["guidance"]` |
| `handbook` | 第 3.6 节结构 |
| `preferences` | 规范化后的 `ProductionBrief.model_dump()`（所有默认值已填入） |
| `catalog_version` | `public_catalog()["version"]`，当前为 `2026.11.22.corpus.1` |
| `palette` | 每个候选只保留 `id, name, description, caution, is_drum, drum, recommended_range, vocal, role, tags` |
| `stages` | `mix`：`["核对保留范围","调整主次电平与声像","检查静音独奏与变化说明"]`；否则：`["确认简报和曲式","建立节奏与低音","和声与主题发展","段落对比与过渡","音域/力度/基础混音检查"]` |

### 3.8 选择优先级（`docs/composition-guidance.md` 原文要点）

1. 明确选择的主要曲风优先。自动模式先识别填写的细分风格，再识别原始需求，未识别时以流行为保守默认。
2. 英文词使用边界匹配（避免 `housekeeping` 误判成 House）；识别相邻常见否定词，但不宣称完全理解复合否定。
3. 只发送当前曲风的模块、风格规则和最多两个相关细分；每份手册上限 18000 字符。
4. 用户明确需求与模式权限高于指南惯例；细分自由文本保留。
5. 辅助混音只收到三个安全模块（`capabilities`/`mixing`/`mix_review`）与风格的混音建议。
6. 新任务保存完整 `production_plan.handbook`、版本与 SHA-256；重试与续写不随之后更新改变。

---

## 4. 主机 API（`apps/host/src/music_agent/api.py` + `midi_imports.py` + `audio_imports.py`）

### 4.1 进程、监听与令牌

| 项 | 值 |
| --- | --- |
| FastAPI 应用 | `FastAPI(title="Music Composer II", docs_url=None, redoc_url=None, lifespan=...)` |
| 绑定地址 | `127.0.0.1`，端口 `0`（内核分配随机空闲端口），`listen(128)` |
| 启动握手 | 父进程向 stdin 写一行 JSON（含 `token`），子进程读；`len(token) < 32` → `ValueError("缺少有效启动凭据")` |
| 输出 | stdout 一行 `{"port": <int>, "agent_port": <int>, "agent_token": "<64 hex>"}` |
| API 令牌 | 来自握手 `token`（桌面主进程生成） |
| Agent 令牌 | `secrets.token_hex(32)`（64 字符） |
| 资料库锁 | `with exclusive(root / "host.lock")` 包住整个服务生命周期 |
| uvicorn | `log_level="warning"`, `access_log=False`, `lifespan="off"`，手动 `app.router.lifespan_context(app)` |
| 版本串 | `/v1/health.version = "0.3.0-alpha.1"`，`engine = "offline-dsp-v1"` |

### 4.2 认证与体积限制中间件

```python
supplied = request.headers.get("authorization", "")
if not secrets.compare_digest(supplied, f"Bearer {token}"):     # 常量时间比较
    return JSONResponse({"error": "认证失败"}, status_code=401)

limit = {
  "/v1/audio-imports": MAX_AUDIO_BYTES,        # 256 MiB
  "/v1/score-imports": MAX_SCORE_UPLOAD,       # 32 MiB
  <其他>:              16 * 1024**2,            # 16 MiB
}
if content-length 非数字 或 > limit: 413 {"error": "请求超过大小限制"}
```

### 4.3 错误映射（全局异常处理器）

| 异常 | 状态码 | 响应体 |
| --- | --- | --- |
| `KeyError` | 404 | `{"error": "记录或文件不存在"}` |
| `Conflict`（`store.Conflict(ValueError)`） | 409 | `{"error": "<原文>", "code": "VERSION_CONFLICT"}` |
| `ValueError`（含 pydantic `ValidationError`） | 422 | `{"error": "<原文>"}`；`ValidationError` 时统一替换为 `"乐谱或请求校验失败"` |
| FastAPI `HTTPException`（上传路径显式抛出） | 413/422 | `{"detail": "<原文>"}`（FastAPI 默认形状，**注意不是 `error`**） |
| 请求体 schema 不符（`RequestValidationError`） | 422 | `{"detail": [ ... ]}`（FastAPI 默认） |

### 4.4 端点总表

所有路径前缀 `/v1`。**认证中间件覆盖全部路由（含 `/v1/health`）**，即主机 API 每个端点都需要 `Authorization: Bearer <token>`；无需鉴权的 `/health` 只存在于插件的 Node HTTP 网关（8.5）。

| 方法 | 路径 | 请求体/参数 | 成功码 | 响应 |
| --- | --- | --- | --- | --- |
| GET | `/v1/health` | — | 200 | `{"status":"ready","version":"0.3.0-alpha.1","engine":"offline-dsp-v1","arbitrary_code_execution":false,"autoplay":false,"data_directory":"<abs path>"}` |
| GET | `/v1/projects` | — | 200 | `[{id,title,current_version_id,archived,created,updated}]`，`ORDER BY updated DESC` |
| GET | `/v1/timbres` | — | 200 | `{"version":"2026.11.22.corpus.1","instruments":[{...不含 samples}]}` |
| GET | `/v1/timbres/{ident}/preview` | `pitch` float 0..127 默认 60 | 200 | MP3 字节流，`media_type="audio/mpeg"`，`ETag: "<sha256>"` |
| GET | `/v1/timbres/{ident}/sample-info` | `pitch` 同上 | 200 | `{"sample_pitch","is_drum","envelope","sha256"}` |
| POST | `/v1/projects` | `{title?: str="未命名作品" 1..200, score?: object}` | 201 | 项目行 |
| PATCH | `/v1/projects/{ident}` | `{title: str 1..200, archived: bool=false}` | 200 | 项目行 |
| GET | `/v1/projects/{ident}` | — | 200 | 项目行 + `"version": {完整版本行，score 已解析}` |
| GET | `/v1/projects/{ident}/versions` | — | 200 | `[版本行]`，`ORDER BY created DESC` |
| POST | `/v1/projects/{ident}/commands` | `{base_version_id, command_id 1..100, score: Score, label?: "编辑乐谱" ≤100}` | 200 | 新版本行 |
| POST | `/v1/projects/{ident}/transcription-cleanup` | `{base_version_id, command_id, track_id, mode: "melody"\|"polyphony"="melody", action: "cleanup"\|"recover_high"="cleanup", preserve_high_notes: bool=true}` | 200 | `{"version": <版本行>, "report": {...}}` |
| POST | `/v1/projects/{ident}/restore` | `{version_id, base_version_id}` | 200 | 新版本行（`label="采用 / 恢复版本"`，`command_id=uid()`） |
| POST | `/v1/jobs` | `{project_id, version_id, kind: "render"="render"}`；头 `Idempotency-Key`（缺省用 `uid()`） | 202 | 任务行（`payload`/`result` 已解析） |
| GET | `/v1/jobs` | — | 200 | `[任务行]`，`ORDER BY created DESC LIMIT 200` |
| GET | `/v1/jobs/{ident}` | — | 200 | 任务行 |
| POST | `/v1/jobs/{ident}/cancel` | — | 200 | 任务行（终态见 4.6） |
| POST | `/v1/jobs/{ident}/retry` | — | 200 | 任务行；`kind not in ("render","audio_import")` → 422 `此历史任务的工具已移除，已有作品仍可编辑` |
| GET | `/v1/events` | `after: int=0`, `stream: bool=false` | 200 | 非流式：`[{seq,type,entity_id,payload,created}]`（`WHERE seq>? ORDER BY seq LIMIT 500`）；`stream=true`：SSE |
| GET | `/v1/artifacts/{ident}` | — | 200 | 文件字节；`.mp3` → `audio/mpeg`，否则 `application/zip`；`ETag: "<sha256>"`；若 artifact 有 `job_id`，要求该任务 `status=="succeeded"` 且 `result.audio_id == ident`，否则 404 |
| POST | `/v1/projects/{ident}/exports` | `{job_id?: str, version_id?: str}` | 200 | `{"artifact_id","title","version_id"}` |
| GET | `/v1/projects/{ident}/midi` | `version_id?: str` | 200 | MIDI 字节流，`audio/midi`，`Content-Disposition` 见 7.5 |
| POST | `/v1/midi-imports` | multipart `{file: .mid/.midi, title?: str}`，≤8 MiB | 201 | `{"project_id","version_id","tracks","notes","bpm","ppq","warnings"(≤8)}` |
| GET | `/v1/audio-imports/status` | — | 200 | `transcription_status()`（引擎可用性） |
| POST | `/v1/audio-imports` | multipart `{file: .mp3, engine: auto\|piano\|dsp="auto", max_seconds: "10".."600" 默认 "600", title?, mode: melody\|polyphony="melody", preserve_high_notes: "true"\|"false"="true"}`，≤256 MiB | 202 | `{"project_id","job_id","version_id","source_audio_id"}` |
| POST | `/v1/score-imports` | multipart `{file: .json/.zip}`，≤32 MiB | 201 | `{"project_id","version_id"}` |

固定字段校验（`NewProject`/`ProjectUpdate` 共用 `NamedProject.clean_title`）：

```python
value = value.strip()
if not value: raise ValueError("曲目名称不能为空")
```

即 `"   "` 会被拒；`title` 保存的是 strip 后的值。

上传表单额外约束（`audio_imports.bounded_form`）：

- 必须 `content-type` 以 `multipart/form-data;` 开头，否则 422 `请选择文件上传，不接受本地路径或任意请求`
- `max_files=1, max_fields=5, max_part_size=4096`
- 字段名重复或超出白名单 → 422 `仅接受一个文件和已声明的识别选项，字段不能重复`
- 音频必须是 MP3（扩展名 + 魔术字节 `ID3` 或 `0xFF 0xEx`），否则 `文件为空或不是MP3；请选择普通音频后重新导入`
- 乐谱 ZIP：成员 ≤200、拒绝绝对路径 / `..` / 含 `:` / 重名 / 加密成员、压缩比 >300 视为异常、必须**恰好一个根级 `score.json`**
- `score.json` ≤16 MiB（`MAX_SCORE_BYTES`）

### 4.5 版本与基线语义（不可变版本 + 冲突）

- `versions` 表只 INSERT，不 UPDATE（除 `projects.current_version_id` 指针）。**所有编辑产生新版本**。
- 提交编辑必须带 `base_version_id`（读取时看到的版本）与 `command_id`（客户端唯一编号）。
- 冲突判定顺序（`store.edit`，单个 `BEGIN IMMEDIATE` 事务内）：

```text
1. 若 (command_id, project_id) 已存在：
       fingerprint 相同 → 幂等返回原版本（不新建）
       fingerprint 不同 → Conflict("相同命令编号不能用于不同编辑") → 409
2. 若 base_id 不属于该项目或不存在 → KeyError("基线版本不存在") → 404
3. 若 adopt and project["current_version_id"] != base_id
       → Conflict("版本冲突：项目已经改变，请刷新后保留或合并修改") → 409
4. INSERT versions(id, project_id, parent_id=base_id, score, label, created)
5. 若 adopt：UPDATE projects SET current_version_id=<new>, updated=now
6. INSERT commands(command_id, project_id, fingerprint, new_version_id)
7. event("version.created", project_id, {"version_id": id, "adopted": adopt})
```

- `fingerprint = sha256(encode([base_id, document, label, adopt]).encode()).hexdigest()`，其中 `document = Score.model_validate(score).model_dump()`。**先规范化再哈希**，所以键顺序不影响；`adopt` 参与哈希（`/restore` 走默认 `adopt=True`）。
- 识别谱特殊规则：`document["origin"] == "audio_transcription"` 且 `label != "标记已复核"` ⇒ 强制 `document["review_status"] = "needs_review"`（人工复核标记不能被普通编辑洗掉）。
- `restore` 不删除任何版本，只是“取旧版乐谱 → 以当前基线再提交一次”，因此历史线性可回溯。

### 4.6 任务模型（job）

状态集合（`jobs.status` 实际出现的值）：`queued`、`running`、`cancel_requested`、`succeeded`、`failed`、`cancelled`、`interrupted`。

```text
创建            → queued（attempt=1）
scheduler.claim → running
用户 cancel：
   queued   → cancelled（立即终态）
   running  → cancel_requested（等待执行器收尾）
执行器 finish：
   cancel_requested → cancelled
   有 error         → failed
   否则             → succeeded
主机重启 recover()：running / cancel_requested → interrupted（error="主机执行中断，已保留版本；可重试"）
retry：仅 failed / cancelled / interrupted → queued，attempt+1，result=NULL，error=NULL
```

- 幂等键：`jobs.idempotency_key TEXT UNIQUE`。`POST /v1/jobs` 用 `Idempotency-Key` 头（dsh 侧固定为 `"dsh-render:" + request_id`）。命中已有键时逐项比较 `(project_id, version_id, kind, encode(payload))`，不一致 → `Conflict("幂等键已用于另一个请求")` → 409；一致则返回原任务。
- `POST /v1/jobs` 先 `store.version(version_id, project_id)` 校验版本归属，再入队。
- `payload`：`render` 为空对象 `{}`；`audio_import` 为 `{source_audio_id, engine, max_seconds, mode, preserve_high_notes}`。
- `result`（render，由 `worker.execute` 返回）：`{"audio_id","analysis": {...},"version_id","engine":"offline-dsp-v1"}`。
- `result`（audio_import）：转录响应 + `{"source_audio_id","awaiting_user":true}`；`finish` 时另建 `"音频识别候选"` 版本，并写回 `result["version_id"]`；若含 `raw_score` 且与整理版不同，再建 `"原始识别（未整理）"` 版本并写 `result["raw_version_id"]`。
- 列表上限 200 条，事件表 500 条/次，均无分页游标。

### 4.7 事件与 SSE

| 事件类型 | 触发点 | payload |
| --- | --- | --- |
| `project.created` | 创建项目 / 音频导入 / 乐谱导入 | `{"version_id": ...}` |
| `project.updated` | PATCH 项目 | `{}` |
| `version.created` | 编辑 / 恢复 / 识别候选 / 原始识别 | `{"version_id","adopted"}` |
| `job.queued` | 入队 / 音频导入 | `{"kind"}` |
| `job.running` | claim | `{"attempt"}` |
| `job.succeeded` / `job.failed` / `job.cancelled` / `job.cancel_requested` | finish / cancel | `{"attempt"}` 或 `{}` |
| `job.retried` | retry | `{}` |
| `job.interrupted` | recover | `{}` |

SSE 帧格式（`text/event-stream`）：

```text
id: <seq>
data: <encode(event)>

: heartbeat
```

- 轮询间隔 1 秒；无新事件时只发注释心跳
- `cursor` 从 `after` 开始，每发一条更新为 `event["seq"]`
- 客户端重连应用 `Last-Event-ID`/`after` 游标去重

### 4.8 导出（exports.py + api.export）

`export_source(store, project_id, version_id, job_id)` 的匹配条件（**全部满足**才算“可用于导出的渲染”）：

```text
job["project_id"] == project_id
job["kind"] in ("render", "agent")          # "agent" 为历史兼容，当前不再产生
job["status"] == "succeeded"
job["result"]["audio_id"] 存在
job["result"]["analysis"]["passed"] is True
result["version_id"] 存在，且该版本属于该项目
artifact = store.artifact(audio_id)：
    artifact.project_id == project_id
    artifact.version_id == audio_version
    artifact.job_id == job["id"]
    artifact.kind == "audio"
    artifact 后缀 == ".mp3"
    文件实际 sha256 == artifact.sha256
若指定了目标版本：Score.model_validate(target.score) == Score.model_validate(rendered.score)
```

找不到时 → `ValueError("此版本没有可用的试听音频，请先生成试听；如需导出 LLM 候选，请使用任务中的“导出候选作品”")` → 422。

导出产物：`exports/<uid>.zip`（先写 `.tmp`，`replace` 原子改名，`finally` 删临时文件），并登记 `artifact.kind="export"`。

ZIP 成员（固定 8 个，顺序即写入顺序）：

| 成员 | 内容 |
| --- | --- |
| `preview.mp3` | 上面的渲染音频 |
| `score.json` | `encode(version.score)`（本次渲染数据） |
| `composition.rb` | `ruby_source(Score.model_validate(version.score))` |
| `analysis.json` | `encode(job.result.analysis)`（工程报告） |
| `quality.json` | `{"engineering": analysis, "structural": job.result.structural 或 {"status":"not_evaluated"}, "listening": {"status":"not_evaluated"}, "rhythm": job.result.rhythm 或 {"status":"not_evaluated"}}` |
| `composition-plan.json` | 仅当 `job.result.composition_plan` 存在 |
| `manifest.json` | 见下 |
| `SAMPLE_CREDITS.json` | `manifest["sample_credits"]` |

`manifest.json` 字段（逐字）：

```json
{
 "project_id": "<id>", "title": "<title>", "version_id": "<version>",
 "audio_version_id": "<渲染所用版本>", "job_id": "<job>",
 "engine": "offline-dsp-v1", "listening_evaluated": false,
 "review_status": "<score.review_status>",
 "source_note": "Ruby 为 Sonic Pi 参考谱，音色不同于离线 DSP；score.json 为本次渲染数据",
 "score_sha256": "<sha256(encode(version.score))>",
 "sample_credits": [{"id","name","attribution","license","license_url","source_url","modifications"}]
}
```

`compression=zipfile.ZIP_DEFLATED`。

---
## 5. 存储（`apps/host/src/music_agent/store.py`）

### 5.1 目录布局（`Store.root`）

```text
<data>/
  library.db                      SQLite（WAL）唯一权威记录
  host.lock                      跨进程独占锁文件（不删除）
  assets/
    <uid>.json                   旧版（v1/v2）原始乐谱备份，artifact kind="legacy-score"
    <uid>.json                   导入乐谱原始 JSON，artifact kind="imported-score"
    <uid>.mp3                    上传源音频，artifact kind="source_audio"
  runs/<job_id>/<attempt>/       渲染/识别工作目录
    temporary.wav                渲染中临时 WAV（终态后被删除）
    preview.mp3                  渲染产物（登记为 artifact kind="audio"）
    score.json  composition.rb  analysis.json
  exports/<uid>.zip              作品包（artifact kind="export"）
  cache/note-cleanup-*/          转录整理的临时目录
  backups/before-v2-<time_ns>.db user_version 1→2 时的一次性备份
```

`Store.root = Path(root).resolve()`，构造时 `mkdir(parents=True, exist_ok=True)`。

### 5.2 SQLite schema（逐字）

初始化时先取 `PRAGMA user_version`：

```python
version = db.execute("PRAGMA user_version").fetchone()[0]
if version > 2: raise RuntimeError("数据库来自更新版本，请升级应用")
if version == 1:
    # 备份到 backups/before-v2-<time.time_ns()>.db（sqlite3 backup API）
```

然后：

```sql
PRAGMA journal_mode=WAL;

CREATE TABLE IF NOT EXISTS projects(id TEXT PRIMARY KEY,title TEXT NOT NULL,
  current_version_id TEXT,archived INTEGER NOT NULL DEFAULT 0,created REAL,updated REAL);
CREATE TABLE IF NOT EXISTS versions(id TEXT PRIMARY KEY,project_id TEXT NOT NULL,
  parent_id TEXT,score TEXT NOT NULL,label TEXT,created REAL,
  FOREIGN KEY(project_id) REFERENCES projects(id));
CREATE TABLE IF NOT EXISTS commands(id TEXT,project_id TEXT,hash TEXT,version_id TEXT,
  PRIMARY KEY(id,project_id));
CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY,project_id TEXT,version_id TEXT,
  kind TEXT,status TEXT,attempt INTEGER,payload TEXT,result TEXT,error TEXT,
  idempotency_key TEXT UNIQUE,created REAL,updated REAL);
CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT,
  type TEXT,entity_id TEXT,payload TEXT,created REAL);
CREATE TABLE IF NOT EXISTS artifacts(id TEXT PRIMARY KEY,project_id TEXT,
  version_id TEXT,job_id TEXT,path TEXT,kind TEXT,sha256 TEXT,created REAL);
CREATE INDEX IF NOT EXISTS jobs_queue ON jobs(status,created);
CREATE INDEX IF NOT EXISTS project_versions ON versions(project_id,created);
PRAGMA user_version=2;
```

要点：

- 全部 `CREATE ... IF NOT EXISTS`，**没有迁移脚本机制**，只有 `user_version` 闸门
- `created`/`updated` 是 `time.time()` 浮点秒（不是 ISO 字符串）
- `archived` 是 `INTEGER`（0/1），API 返回时仍是 `0/1` 数字（`desktop/types.ts` 也建模为 `number`）
- `score`、`payload`、`result`、`events.payload` 都是 `encode()` 过的 JSON 文本；`result` 在非 succeeded 时为 `NULL`
- `parent_id` 构成版本链；`commands` 主键是 `(id, project_id)`，因此同一 `command_id` 可被复用到不同项目

### 5.3 连接与事务

```python
@contextmanager
def connect(self, write=False):
    db = sqlite3.connect(self.database, timeout=10)
    db.row_factory = sqlite3.Row
    db.execute("PRAGMA foreign_keys=ON")
    try:
        if write: db.execute("BEGIN IMMEDIATE")
        yield db
        db.commit()
    except BaseException:
        db.rollback(); raise
    finally:
        db.close()
```

- 每次调用新开连接（无连接池）；`timeout=10` 秒
- 写事务用 `BEGIN IMMEDIATE`（立即拿写锁，避免升级死锁）
- `PRAGMA foreign_keys=ON` 每连接设置

### 5.4 `uid()` / `encode()`

```python
def uid() -> str:  return uuid.uuid4().hex          # 32 位小写十六进制
def encode(value) -> str:  return json.dumps(value, ensure_ascii=False, allow_nan=False,
                                              sort_keys=True, separators=(",", ":"))
```

`row(row, *json_fields)` 把指定列 `json.loads`；`row is None` → `KeyError("记录不存在")`。

### 5.5 读取/写入方法一览

| 方法 | 行为 |
| --- | --- |
| `projects()` | `SELECT * FROM projects ORDER BY updated DESC` |
| `project(ident)` | 单行；缺失 → `KeyError("记录不存在")` → 404 |
| `create_project(title, score=None)` | `Score.model_validate(score or {"title": title})`；建项目 + 初始版本（label `"初始版本"`）+ `project.created` 事件，单事务 |
| `create_audio_import(title, path, digest, engine, max_seconds, *, mode="melody", preserve_high_notes=True)` | 路径必须是 `<root>/assets` 直属 `.mp3`，否则 `音频来源必须是受控上传资产`；建项目 + 版本（`timebase="absolute"`, `duration=1`, `origin="audio_transcription"`, `review_status="needs_review"`, label `"音频识别输入"`）+ `source_audio` artifact + `audio_import` 任务 + 两个事件，单事务；`mode` 非 `melody/polyphony` → `未知乐谱整理模式`；`preserve_high_notes` 非 bool → `高音保护选项必须为布尔值` |
| `import_score(title, score, original)` | 写 `assets/<uid>.json`（`encode(original)` UTF-8）+ 项目 + 版本（label `"导入乐谱"`）+ `imported-score` artifact + 事件；DB 失败时删文件 |
| `update_project(ident, title, archived)` | `UPDATE ... SET title,archived,updated`；`project.updated` 事件 |
| `version(ident, project_id=None)` | 单行 + `score` 解析；`project_id` 不匹配 → `KeyError("版本不属于当前项目")` |
| `versions(project_id)` | `ORDER BY created DESC` |
| `edit(...)` | 见 4.5 |
| `enqueue(project_id, version_id, kind, payload, key)` | 见 4.6 |
| `job/jobs` | `jobs` 限 200 条 |
| `claim()` | 取 `status='queued'` 最旧一条 → `running`，`job.running` 事件 |
| `finish(ident, attempt, result, error)` | 校验 `attempt` 一致且状态 ∈ {running, cancel_requested}，否则直接返回（防旧 attempt 写入）；见 4.6 |
| `cancel(ident)` | 见 4.6 |
| `retry(ident)` | 仅失败/取消/中断 |
| `recover()` | 启动时把 running/cancel_requested → interrupted |
| `events(after)` | `WHERE seq>? ORDER BY seq LIMIT 500` |
| `add_artifact(path, project_id, version_id, kind, job_id=None)` | 路径必须位于 `root` 内（`relative_to`），读取文件算 `sha256`，插入行 |
| `artifact(ident)` | 行 + 路径；`not is_relative_to(root)` 或文件不存在 → `KeyError("文件不存在或路径无效")` |

### 5.6 `host.lock` 语义（`packages/legacy-workbench/src/music_workbench/storage.py`）

```python
class LockBusyError(PermissionError): ...

@contextmanager
def exclusive(path: Path):
    """锁文件不删除，避免不同进程锁到不同文件。"""
    path.parent.mkdir(parents=True, exist_ok=True)
    stream = path.open("a+b")
    if stream.tell() == 0:
        stream.write(b"0"); stream.flush()
    stream.seek(0)
    try:
        if os.name == "nt": msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
        else:               fcntl.flock(stream.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    except (PermissionError, BlockingIOError) as error:
        raise LockBusyError("资料库正在使用中") from error
    ...
```

- **1 字节非阻塞字节锁**（Windows `msvcrt.locking`，POSIX `flock`）
- 锁文件内容固定为 `b"0"`，**永不删除**（否则不同进程会锁到不同的新 inode）
- 占用时抛 `LockBusyError`（`PermissionError` 子类）→ `__main__` 转成 `library_busy`
- 同一资料库只能有一个主机进程；桌面用 `%APPDATA%/music-composer-ii/library`，dsh 用 `%APPDATA%/music-composer-ii/dsh-library`

启动失败输出（`--dsh-stdio` 模式，stdout 一行）：

```json
{"protocol":"music-composer-dsh/1","ready":false,"error":{"code":"library_busy"|"startup_failed","message":"<固定文案>"}}
```

固定文案：

- `library_busy`：`音乐资料库正由另一个 dsh 进程使用；请正常关闭该音乐会话，或为另一个 profile 配置独立 dataDirectory。无需删除 host.lock。`
- `startup_failed`：`音乐主机无法初始化资料库，请检查 dataDirectory 配置及目录写权限`

### 5.7 资料库位置守卫（`dsh_bridge.validate_data_directory`）

```python
desktop_library = Path(os.environ.get("APPDATA", Path.home()/"AppData"/"Roaming")) / "music-composer-ii" / "library"
if root.resolve().is_relative_to(desktop_library.resolve()) or \
   root.resolve().is_relative_to(Path("D:/Music Composer").resolve()):
    raise ValueError("dsh 只能使用独立资料库，不能写入桌面资料库或旧工作区")
```

注意第二个路径是**旧工作区 `D:/Music Composer`（无罗马数字 Ⅱ）**，不是本仓库。

---

## 6. 制作 / 渲染 / 导出（`production.py`、`worker.py`、`music_runtime/offline.py`、`sampler.py`、`exports.py`、`scheduler.py`、ADR 0001）

### 6.1 任务执行路径（`worker.execute`）

```text
directory = <root>/runs/<job_id>/<attempt>/     （mkdir parents=True）
version   = store.version(job.version_id, job.project_id)
score     = Score.model_validate(version["score"])

kind == "audio_import":
    校验 source artifact：kind=="source_audio"、project 一致、version 一致、
        文件父目录 == <root>/assets、后缀 == ".mp3"、文件 sha256 == 记录值
    否则 ValueError("识别源资产不属于当前任务") / ValueError("原音文件哈希已变化，拒绝识别")
    response = transcribe_audio(source, directory, engine=..., max_seconds=...,
                                mode=payload.get("mode","polyphony"),
                                preserve_high_notes=payload.get("preserve_high_notes", False),
                                title=<project title>)
    return {**response, "source_audio_id": source_id, "awaiting_user": True}

kind == "render":
    report = render(score, directory)
    写 directory/score.json        = encode(score.model_dump())
    写 directory/composition.rb    = ruby_source(score)
    写 directory/analysis.json     = encode(report)
    audio = store.add_artifact(directory/"preview.mp3", project_id, version_id, "audio", job_id)
    return {"audio_id": audio, "analysis": report, "version_id": version_id, "engine": "offline-dsp-v1"}

否则 ValueError("未知工具类型")
```

### 6.2 振荡器合成（`offline.voice`）

全局常量：

```python
RATE = 32000
LOUDNESS_TARGET_LUFS = -16.0
TRUE_PEAK_CEILING_DBTP = -2.0
LOUDNESS_RANGE_LU = 11.0
PEAK_FALLBACK_CEILING = 0.8
```

```python
t = np.arange(max(2, int(length * RATE)), dtype=np.float32) / RATE
freq = 440 * 2 ** ((pitch - 69) / 12)
```

| 分支 | 公式 |
| --- | --- |
| `drum == "kick"` | `phase = 2π(46t + 80*0.025*(1 - exp(-t/0.025)))`；`signal = sin(phase) * exp(-10t)` |
| 其他 `drum`（`snare`/`hat`/`tom`/`cymbal`/`unknown_percussion`） | `noise = uniform(-1,1)`；`high = concat([0], diff(noise))/2`；`signal = high * exp(-t * (35 if hat else 12))`；若 `drum in ("snare","tom")` 再 `signal = signal*0.6 + 0.4*sin(2π*180*t)*exp(-15t)` |
| `synth == "noise"` | `uniform(-1,1) * exp(-t / max(length, 0.01))` |
| `synth in ("fm","pretty_bell")` | `ratio = 2`（fm）或 `2.76`（pretty_bell）；`sin(2π f t + 1.5 sin(2π f ratio t) exp(-4t)) * exp(-3t)` |
| 其余（含 `sine`、`beep`） | `sin(2πft)`；若 `synth in ("tri","saw","pulse","hollow")`：叠加 2..min(16, RATE/2/freq)-1 次谐波，`tri/pulse/hollow` 跳过偶次，幅度 `1/h**(2 if tri else 1)`，再 `*= 0.5` |
| 公共包络 | `attack = min(t/0.005, 1)`；`release = min((length - t)/min(0.08, length/2), 1)`；`signal * attack * clip(release, 0, 1)` |

要点：`beep` 落到默认正弦；`pulse` 与 `tri` 的谐波规则相同（不是真正的脉宽调制）；`hollow` 也走同一奇数谐波分支；`saw` 用全部谐波、幅度 `1/h`。

### 6.3 采样音色（`sampler.py`）

```python
RATE = 32000
```

`_decode(path, digest, modified)`（`lru_cache(maxsize=24)`）：

```text
校验文件 sha256 == catalog 中的 digest，否则 ValueError("采样文件校验失败，请修复音色库")
sf.read(dtype="float32", always_2d=True)；空或含非有限值 → ValueError("采样无法解码")
单声道 → 复制为双声道
去掉首尾静音：阈值 max(abs)>0.0001，起点前留 3ms（int(rate*0.003)）
只保留前 2 声道
```

`select_sample(ident, pitch=60)`：

```text
pitch 必须有限且 0..127，否则 ValueError("音高必须为 0..127 的有限实数")
usable = [s for s in item["samples"] if s.get("peak", 1) > 0.0001]
空 → ValueError("音色没有可用的非静音采样")
target = 60 if item["is_drum"] else pitch
chosen = min(usable, key=lambda s: (abs(s["pitch"] - target), s["pitch"]))   # 等距取较低音高
```

`sample_voice(ident, pitch, seconds)`：

```text
original, rate = decode(...)
ratio = 1 if is_drum else 2 ** ((pitch - chosen["pitch"]) / 12)
positions = arange(0, len(original)-1, rate / RATE * ratio)
sound = 线性插值（np.interp）双声道，float32
target = len(sound) if is_drum else max(2, int(seconds*RATE))
若 envelope == "sustain" 且 len(sound) > 128 且 target > len(sound)：
    start, end = len//4, len*3//4；segment = sound[start:end]
    overlap = min(int(RATE*0.025), len(segment)//4)         # 25 ms 交叉淡化
    output[:end] = sound[:end]；position = end
    while position < target:
        output[position-overlap:position] *= (1-fade)
        output[position-overlap:position] += segment[:overlap] * fade
        count = min(len(segment)-overlap, target-position)
        output[position:position+count] = segment[overlap:overlap+count]
        position += count
否则：零数组，前 min(target,len) 拷贝
attack  = min(int(RATE*0.003), len//2)                      # 3 ms
release = min(int(RATE*(0.015 if is_drum else 0.07)), len//2)  # 15 / 70 ms
sound[:attack] *= linspace(0,1,attack)；sound[-release:] *= linspace(1,0,release)
```

### 6.4 混音与母带（`offline.render`）

```text
factor = 60 / bpm if musical else 1
total  = score.seconds + 0.15
output = zeros((ceil(total*RATE), 2), float32)
solo   = any(track.solo)
rng    = np.random.default_rng(score.seed)
对每个非静音轨（mute 跳过；有 solo 时只留 solo）：
    left  = sqrt((1 - pan)/2)；right = sqrt((1 + pan)/2)
    对每个音符：
        start = int(note.start * factor * RATE)
        sound = sample_voice(instrument_id, pitch, duration*factor)   若有 instrument_id
                否则 np.repeat(voice(synth, pitch, duration*factor, drum, rng)[:,None], 2, axis=1)
        length = min(len(sound), len(output) - start)
        output[start:start+length,0] += sound[:length,0] * gain * velocity * left
        output[start:start+length,1] += sound[:length,1] * gain * velocity * right
若无可听音符（count == 0 或 max(abs) < 1e-5）：
    ValueError("没有可听音符：请添加音符或检查静音、独奏与音量")
```

母带流程：

```text
1. sf.write(temporary.wav, output, RATE, subtype="PCM_24")
2. measured = _measure_level(wav)
   若无有限测量值：
        output *= PEAK_FALLBACK_CEILING / peak                 # 0.8 / peak
        重写 WAV；export_preview(wav, mp3)                      # libmp3lame -b:a 192k
        normalization = {"mode":"peak","ceiling":0.8}
   否则：
        _export_mastered(wav, mp3, measured)
          loudnorm=I=-16.0:TP=-2.0:LRA=11 + measured_I/TP/LRA/thresh/offset:linear=true
          -codec:a libmp3lame -b:a 192k
        normalization = {"mode":"loudnorm","target_lufs":-16.0,"true_peak_dbtp":-2.0,
                         "input_lufs":round(measured["input_i"],2)}
3. report = analyze_audio(mp3, total)
   not report["passed"] → ValueError("最终 MP3 工程检查未通过：" + ", ".join(report["issues"]))
4. report["engine"] = "offline-dsp-v1"
   report["normalization"] = {**normalization, "input_peak": round(peak,6),
                              "gain_db": round(20*log10(max(report["peak"],1e-9)/max(peak,1e-9)),2)}
   report["monitor_opened"] = False
   report["sample_instruments"] = sorted({instrument_id})
5. finally: 删除 temporary.wav（只保留 preview.mp3）
```

响度测量用的 `loudnorm` 参数是 `I=-16:TP=-1:LRA=11`（`analyze_audio`），与导出用的 `TP=-2` 不同——移植时两者都要保留。

### 6.5 工程报告字段（`analyze_audio`）

上限：`frames == 0` 或 `duration > 1800` 或 `channels > 8` → `ValueError("音频为空或超过分析上限（30 分钟、8 声道）")`。

| 字段 | 含义 |
| --- | --- |
| `path` | 绝对路径 |
| `duration_seconds` | 容器时长 |
| `sample_rate` / `channels` / `subtype` | soundfile 信息 |
| `peak` | `max(abs)` |
| `rms` | 全局 RMS |
| `clipped_fraction` | `mean(abs >= 1 - 1/32768)` |
| `integrated_lufs` / `true_peak_dbtp` / `loudness_range_lu` | FFmpeg EBU R128（非有限值 → `None`） |
| `rms_per_second` | 按秒切块的 RMS，保留 6 位小数 |
| `issues` | 见下 |
| `passed` | `not issues` |
| `listening_evaluated` | 恒 `false` |
| `evaluation_method` | `"PCM statistics + FFmpeg EBU R128; no learned model"` |

issue 代码：`silent_audio`（peak < 1e-5）、`clipping`（clipped_fraction > 1e-5）、`duration_mismatch`（`|时长-期望| > 1` 秒）、`true_peak_exceeds_target`（true peak > -1 dBTP）。

### 6.6 调度器（`scheduler.py`）

| 项 | 值 / 行为 |
| --- | --- |
| 线程 | `threading.Thread(target=loop, daemon=True, name="music-scheduler")` |
| 轮询间隔 | `stop_event.wait(0.15)` 秒 |
| 启动 | 先 `store.recover()`（running → interrupted），再起线程 |
| 关闭 | `stop_event.set()`；`thread.join(timeout=10)` |
| 执行隔离 | `multiprocessing.get_context("spawn").Process(target=execute_job, args=(root, job, queue))` |
| 进程守护 | `ProcessGuard(pid)`（Windows Job Object，`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`，见 6.8） |
| 取消检测 | 每 0.1 秒查一次 job 状态；`cancel_requested` 或主机停止 → `stop_process()` 杀进程树 |
| 结果读取 | `result_queue.get(timeout=0.1)`；进程已死再等 0.5 秒；仍无结果 → `执行进程异常退出（{exitcode}）` |
| 异常文案 | 子进程异常 → `f"{type(error).__name__}: {str(error)[:1000]}"`；监督器异常 → `监督器异常：{type(error).__name__}` |
| 收尾 | `process.join(timeout=3)`；`stop_process()`（psutil 递归杀子进程后杀父）；`guard.close()`；`queue.close()` |
| 临时文件清理 | 删除 `runs/<job>/<attempt>/*.wav`；失败 → `临时文件清理失败，请在诊断中处理后重试：<Type,...>` |
| 终态提交 | `store.finish(job_id, attempt, **(result or {"error": "缺少执行结果"}))` |

`stop_process()`：`psutil.Process(pid).children(recursive=True)` 逆序 `kill()`，再 `parent.kill()`，`process.join(timeout=3)`。

### 6.7 ADR 0001（离线渲染器）要点

- 放弃 Sonic Pi 作为默认渲染器：其主输出 bus 无法保证“只录不放”，且 Ruby 具备任意代码执行能力
- 首版链路固定为：JSON 乐谱 → Pydantic 校验 → NumPy 振荡器/噪声鼓 → 临时 WAV → FFmpeg MP3 → 最终 MP3 工程分析
- **默认不打开音频设备**；用户点击后才播放（`monitor_opened: false`）
- 上限：10 分钟 / 32 声部 / 50,000 音符 / 128 同时发声
- 明确“不是音乐生成模型”；音色为有限枚举；音色不等于 Sonic Pi；未完成人工听感验收
- 旧 Ruby 只保留为来源，不执行不覆盖；导出 Ruby 仅为参考谱
- Windows Job Object 只用于进程树回收，**不是文件/网络沙箱**

### 6.8 与 Rust 相关的平台细节

- `ProcessGuard` 用 `CreateJobObjectW` + `SetInformationJobObject(JobObjectExtendedLimitInformation=9)` + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE=0x2000` + `OpenProcess(0x0101)` + `AssignProcessToJobObject`；**只保证父进程死亡时子进程被回收**
- `run_ffmpeg` 使用 `imageio_ffmpeg.get_ffmpeg_exe()`，Windows 加 `CREATE_NO_WINDOW`，`timeout=120`，`check=True`，`encoding="utf-8", errors="replace"`
- 采样 MP3 用 `soundfile`（libsndfile），WAV 写 `PCM_24`

---

## 7. MIDI（`packages/music-core/src/music_core/midi.py` + `midi_imports.py`）

### 7.1 常量

```python
MAX_TRACKS = 32
MAX_NOTES = 50000
MAX_SMF_TRACKS = MAX_TRACKS + 1      # 33：format 1 允许 conductor + 32 声部
MAX_BEATS = 2400
MAX_SECONDS = 600.0
DEFAULT_BPM = 120.0
DEFAULT_PPQ = 480
MIN_VELOCITY = 0.05
DRUM_CHANNEL = 9
PITCHED_CHANNELS = (0, 1, 2, 3, 4, 5, 6, 7)
_MAX_VLQ = 0x0FFFFFFF
_META_END_OF_TRACK = 0x2F
_META_TEMPO = 0x51
_META_TIME_SIGNATURE = 0x58
_META_TRACK_NAME = 0x03
```

### 7.2 鼓音高映射（`_DRUM_MAP`，逐条）

| MIDI 音高 | 类别 |
| --- | --- |
| 36 | `kick` |
| 38 | `snare` |
| 42, 44 | `hat` |
| 41, 43, 45, 47, 48, 50 | `tom` |
| 49, 51, 52, 53, 55, 57, 59 | `cymbal` |
| 其他 | `unknown_percussion` |

查表用 `int(math.floor(pitch + 0.5))`（四舍五入到最近整数，`.5` 向上）。

### 7.3 `parse_midi(data) -> dict`

头解析：

```text
bytes(data)；len < 4 或前 4 字节 != b"MThd" → "不是标准 MIDI 文件：缺少 MThd 头"
len < 14 → "MIDI 数据截断：文件头不完整"
header_length = u32be(4:8)；< 6 → "MIDI 头长度非法"
8 + header_length > len → "MIDI 数据截断：头声明长度超出文件"
fmt = u16be(8:10)          # 0/1/2
declared_tracks = u16be(10:12)
division = u16be(12:14)
fmt == 2 → "不支持 SMF format 2"
fmt not in (0,1) → f"不支持的 SMF format {fmt}"
division & 0x8000 → "不支持 SMPTE 时间码"
ppq = division；<= 0 → "MIDI PPQ 必须大于 0"
declared_tracks <= 0 → "MIDI 轨道数非法"
declared_tracks > 33 → "MIDI 轨道超过 32 条"
```

块遍历：`pos = 8 + header_length`；每块 8 字节头（4 字节 `MTrk` + u32be 长度），越界即 `MIDI 数据截断：轨道声明长度超出文件`；`len(chunks) < declared_tracks` → `MIDI 数据截断：轨道块少于头部声明`；`>` 则 warning + 截断到声明数。

单轨解析（`_parse_track`）：

- 支持 running status；无 status 且无 running → `MIDI 轨道事件缺少状态字节（running status 无效）`
- VLQ 最多 4 字节；不足 → `MIDI 数据截断：变长整数不完整`；超过 4 字节 → `MIDI 变长整数超过 4 字节`
- meta：`0x03` 轨名（只取第一个非空）、`0x51` tempo（长度必须 3，值 >0 才收）、`0x58` 拍号（长度 ≥2，`meters.append((payload[0], 1 << payload[1]))`）、`0x2F` EOT（置 `saw_end` 并 break）
- sysex `0xF0`/`0xF7`：读 VLQ 长度后跳过
- 通道事件：`0x80..0xEF`；`0xC0`/`0xD0` 是 1 字节数据，其余 2 字节；数据字节 ≥0x80 → `MIDI 轨道事件数据字节非法或截断`
- `0x90` 且 velocity == 0 → 视为 note-off；同音高已在 `open_notes` 中 → 先关闭旧的再开新的
- 音符计数 `state["notes"]` 超过 50000 → `MIDI 音符超过 50000 个`
- `0xC0` 音色号 `programs.setdefault(channel, values[0])`
- 其他状态（如 `0xF1`..`0xFE`）→ `f"不支持的 MIDI 状态字节 0x{status:02X}"`
- 轨道结束仍有未关闭音符 → 在 `tick` 处强制关闭
- 结束时：无 EOT → `轨道 {index} 缺少 End of Track 事件`；`pos < end` → `轨道 {index} 在 End of Track 后仍有 {n} 字节数据`
- tempo 事件长度异常 → `轨道 {index} 的 tempo 事件长度异常，已忽略`；拍号同理

按通道分组输出：

```json
{"name": "<轨名或 ''>", "channel": <0..15>, "program": <0 默认>,
 "is_drum": channel == 9,
 "notes": [{"start": tick/ppq, "duration": ticks/ppq, "pitch": <float>, "velocity": <0.05..1>}]}
```

排序：`rows.sort(key=(start_tick, pitch))`；velocity 归一化 `max(0.05, min(1.0, raw/127))`。

全局结果：

| 字段 | 规则 |
| --- | --- |
| `format` | 0 或 1 |
| `ppq` | division |
| `bpm` | `60000000.0 / tempos[0]`，无 tempo → `120.0`；多 tempo → warning `检测到多个 tempo/速度事件，仅使用第一个（不做 tempo map 换算）` |
| `time_signature` | `[meters[0][0], meters[0][1]]`，默认 `[4,4]`；多个 → warning `检测到多个拍号事件，仅使用第一个` |
| `tracks` | 上面的分组列表（可能超过 32 时抛错） |
| `note_count` | 累计 note-on 数 |
| `warnings` | 字符串数组 |

其他 warning：`头部声明 {n} 轨，实际 {m} 轨，多余轨道已忽略`、`SMF format 0 通常只包含 1 条轨道`。

conductor 判定：`not parsed["groups"] and bool(parsed["tempos"] or parsed["meters"])`；非 conductor 块数 > 32 → `MIDI 轨道超过 32 条`（允许 conductor + 32 个声部块）。

### 7.4 `score_from_midi(parsed, title="MIDI 导入") -> dict`

```text
bpm = _clamp_bpm(parsed["bpm"])           # 非有限/<=0 → 120；再 max(30, min(240))
source_tracks 数量 > 32 → "最多 32 轨"
total_notes = sum(len(t["notes"]))；> 50000 → "最多 50000 个音符"
max_end = max(start + (length if length > 0 else 0.001))          # 零时值按 0.001 拍计
duration = max(1, ceil(max_end - 1e-9)) if max_end > 0 else 1
duration = min(duration, 2400, _max_beats_for_seconds(bpm))
```

`_max_beats_for_seconds(bpm)`：

```python
limit = int(600.0 * bpm / 60.0)
while limit > 1 and limit * (60.0 / bpm) > 600.0: limit -= 1
return max(1, min(2400, limit))
```

逐轨（跳过无音符的轨）：

```text
start    = max(0, finite(note.start, 0))
remaining = duration - start；<= 1e-6 → 丢弃
length   = min(max(finite(note.duration, 0), 0.001), remaining)
pitch    = clamp(finite(note.pitch, 60), 0, 127)                  # 保持浮点
velocity = clamp(finite(note.velocity, 0.65), 0.05, 1.0)
event    = {"id": f"m{track_index}_n{note_index}", "start","duration","pitch","velocity"}
若 is_drum：event["drum"] = _drum_class(pitch)
轨 id    = f"m{track_index}_{created}" + ("_d" if is_drum else "")
轨 name  = str(source.name or f"MIDI 声部 {created}")[:100]
其余轨字段：synth="tri", instrument_id=None, is_drum, gain=0.3, pan=0.0, mute=False, solo=False
```

最后 `_trim_polyphony(tracks)`（见 7.6），返回：

```json
{"schema_version":3,"title":"<≤200>","timebase":"musical","bpm":<30..240>,"duration":<int 拍>,
 "seed":1,"origin":"legacy","review_status":"needs_review","tracks":[...]}
```

注意：**不写 `source_offset_seconds`**（走默认 0）；`origin` 固定 `"legacy"`（不是 `audio_transcription`）。

### 7.5 导出（`encode_midi_report(score, ppq=480)`）

```text
ppq 必须是 int（且非 bool）且 1..32767，否则 "PPQ 必须为 1..32767 的整数"
model = Score.model_validate(score)
beats_per_second = 1.0 if timebase == "musical" else bpm / 60.0
tracks = [conductor]
pitched = 0
对每个声部：
    is_drum → channel = 9
    否则    → channel = PITCHED_CHANNELS[pitched % 8]; pitched += 1
    tracks.append(_encode_track(...))
header = b"MThd" + u32be(6) + u16be(1) + u16be(len(tracks)) + u16be(ppq)
```

conductor 轨（`_conductor_track`）：

```text
meta 0x03 "Conductor"
meta 0x51 tempo（3 字节大端，microseconds = round(60_000_000 / bpm)，clamp 1..0xFFFFFF）
meta 0x58 [4, 2, 24, 8]         # 4/4，24 clocks/quarter，8 thirty-seconds
meta 0x2F
```

声部轨（`_encode_track`）：

```text
meta 0x03 轨名（track.name or track.id，UTF-8）
每个音符：
    rounded = floor(pitch + 0.5)；|pitch - rounded| > 1e-9 →
        warning f"轨 {id} 的音符 {nid} 音高 {pitch} 不是半音，已取整为 {rounded}"
    pitch      = clamp(rounded, 0, 127)
    start_tick = round(start * beats_per_second * ppq)
    dur_tick   = max(1, round(duration * beats_per_second * ppq))
    velocity   = max(1, min(127, round(clamp(velocity, 0.05, 1.0) * 127)))
    events += [(start_tick, 1, pitch, velocity), (start_tick + dur_tick, 0, pitch, velocity)]
events.sort()                     # 同一 tick：kind=0（off）先于 kind=1（on）
逐事件写 VLQ 增量 + (0x80|ch 或 0x90|ch, pitch, velocity)
meta 0x2F
```

导出通道分配规则（移植必须照抄）：有音高轨按出现顺序轮转 0..7（第 9 条有音高轨回到 0），鼓轨**全部**用 9，因此 32 条鼓轨会在同一通道上重叠。

### 7.6 复音削减 `_trim_polyphony`

```python
events = [(start, start+duration, id) for 所有轨的所有音符]
events.sort()                                  # (start, end, id)
active: min-heap of (end, id)
dropped = set()
for start, end, note_id in events:
    while active and active[0][0] <= start: heappop(active)     # 先释放到期
    if len(active) >= 128:
        dropped.add(note_id); continue                          # 丢弃新音符
    heappush(active, (end, note_id))
若 dropped：所有轨过滤掉这些 id
```

语义：**保留先开始的音符**，超出 128 的新音符被丢弃；结束时间等于当前起点的音符先出栈（首尾相接不算重叠）。这与 `Score` 校验的边界扫描一致。

### 7.7 主机 MIDI 接口

`midi_imports.py`：

| 项 | 值 |
| --- | --- |
| 上传上限 | `MAX_MIDI_BYTES = 8 * 1024**2` |
| 表单字段 | `{"file", "title"}`，`bounded_form(request, 8MiB, ...)` |
| 扩展名 | `.mid` / `.midi`（casefold），否则 `请选择标准 MIDI 文件（.mid / .midi）` |
| 标题回退 | 上传文件 stem 前 200 字符，或 `"MIDI 导入"`；`clean_title` 要求 1..200 非空 |
| 响应 | `{"project_id","version_id","tracks","notes","bpm","ppq","warnings"[:8]}`，状态 201 |
| 导出 | `GET /v1/projects/{id}/midi?version_id=` → `audio/midi` |
| 文件名 | 去掉 `\ / : * ? " < > \|`，截断 80 字符，加 `.mid`，空则 `Music Composer` |
| Content-Disposition | `attachment; filename="music-composer.mid"; filename*=UTF-8''<percent-encoded UTF-8>` |

### 7.8 已知限制（`docs/plugin-gateway.md` §7 原文）

- `MIDI 不做 tempo map、pitch bend 与微分音输入解析；导入超过 600 秒或同时发声超过 128 时按规则截断/稀疏化，并可能改变听感。`
- 多 tempo 只取第一个；多拍号只取第一个；`format 2` 与 SMPTE 时间码直接拒绝
- 导入端不解析 pitch bend、aftertouch、controller（除 program change 记录但未使用）
- 导出端不写 tempo map、marker、port、bank select

---
## 8. 插件网关（`plugins/dsh-music-composer/`）

### 8.1 文件职责

| 文件 | 职责 |
| --- | --- |
| `tools.mjs` | **唯一工具规格来源**：13 个 `music_*` 工具的名称、描述、参数、`inputSchema`、`readOnly` |
| `router.mjs` | `McRouter`：模式（`bypass`/`llm`）、参数校验、调用日志（≤50）、OpenAI 兼容 tool-call 循环 |
| `http-gateway.mjs` | 回环 HTTP 网关（`127.0.0.1`），除 `/health` 外要求 Bearer |
| `mcp.mjs` | MCP stdio 服务端（协议 `2024-11-05`） |
| `daemon.mjs` | 独立进程入口，拉起冻结主机 + 网关（+ 可选 MCP） |
| `bridge-client.mjs` | 以 `--dsh-stdio` 子进程方式启动主机，JSON 行协议，按资料库路径池化 |
| `index.mjs` | dsh 插件注册：注入 systemPrompt 段、注册 13 个工具 |
| `skills/music-composer/SKILL.md` | Agent 的系统提示正文（同时是 `McRouter.guide`） |

### 8.2 13 个工具（`TOOL_SPECS`，逐字）

| # | 名称 | 描述 | 参数（`required` 标注） | readOnly |
| --- | --- | --- | --- | --- |
| 1 | `music_status` | 检查 Music Composer Ⅱ 主机、真实引擎与独立资料库位置。首次使用先调用。 | — | ✔ |
| 2 | `music_guide` | 根据创作要求读取本工作区的曲风策略、作曲手册和音色建议；不调用任何模型。 | `brief`（text，可选）：用户原始创作要求；`preferences`（json，可选）：`可选偏好；genre 仅 auto/edm/hiphop/pop/rock/jazz/orchestral/ambient/folk/latin/game，energy 仅 auto/gentle/balanced/intense。自由风格写 brief 或 substyle。完整枚举见 music_score_schema.preferences_schema` | ✔ |
| 3 | `music_timbres` | 查询实际安装的音色与授权信息，返回分页目录。采样音色只能使用返回的 ID。 | `query`（text，可选）；`offset`（integer，`分页偏移，默认 0`）；`limit`（integer，`每页 1..50，默认 20`）；`is_drum`（boolean，`只查询鼓或有音高音色；省略时查询全部`） | ✔ |
| 4 | `music_score_schema` | 读取严格 v3 乐谱与音轨 JSON Schema、单位和资源上限。写谱前读取。 | — | ✔ |
| 5 | `music_validate_score` | 校验符号乐谱的音符、时序、音色、复音与时长，不渲染；通过不等于听感验收。 | `score`（json，必填）：`v3 JSON 乐谱对象，不是代码或文件路径` | ✔ |
| 6 | `music_projects` | 读取独立资料库中的项目；传 project_id 返回含完整当前乐谱与版本的项目。 | `project_id`（text，可选）：`可选项目 ID；省略列出项目` | ✔ |
| 7 | `music_create_project` | 创建新项目与初始不可变版本，保留已有作品；可带完整 v3 乐谱或创建空项目。 | `title`（text，必填）：`曲名，1..200 字符`；`score`（json，可选） | — |
| 8 | `music_save_score` | 在指定基线之上保存完整 v3 乐谱为新版本；乐谱是数据，不执行任意代码。 | `project_id`、`base_version_id`、`command_id`、`score` 全部必填 | — |
| 9 | `music_put_track` | 逐轨新增或替换声部并保存新版本，保留其他声部；适合分段创作和局部修改。 | `project_id`、`base_version_id`、`command_id`、`track`（json，必填）：`完整 Track 对象；同 ID 替换整轨，其他 ID 新增；乐曲长度由 music_save_score 预先设置` | — |
| 10 | `music_render` | 提交现有版本进行传统 DSP 离线 MP3 渲染，立即返回真实排队状态。用 music_job 查结果；不自动播放。 | `project_id`、`version_id`、`request_id`（`渲染请求唯一编号，1..100 字符；重复提交沿用以避免重复任务`） | — |
| 11 | `music_job` | 查询真实任务状态、错误和工程报告。只有 succeeded 才返回经过哈希验证的 MP3 路径；人工听感独立记录。 | `job_id` | ✔ |
| 12 | `music_cancel_job` | 请求取消渲染任务；再用 music_job 确认终态与临时 WAV 清理。 | `job_id` | — |
| 13 | `music_export` | 导出已成功渲染的指定项目/任务，返回 MP3 和包含乐谱、质量与采样来源的 ZIP；校验实际文件及 SHA-256。 | `project_id`、`job_id` | — |

共享参数文案（逐字）：

```text
projectId    = "music_create_project / music_projects 返回的项目 ID"
baseVersion  = "读取的基线版本 ID；冲突时重新读取项目，保留其他编辑后再提交"
commandId    = "本次编辑的唯一编号；重发相同编辑必须沿用，内容改变使用新编号"
jobId        = "music_render 返回的任务 ID"
```

`READ_ONLY_TOOLS = {music_status, music_guide, music_timbres, music_score_schema, music_validate_score, music_projects, music_job}`（7 个）。

`toInputSchema(parameters)`：逐字段去掉 `required` 标志、`type: "json"` 改成 `"object"`，产出标准 JSON Schema：

```json
{"type":"object","properties":{...},"required":["..."]}
```

`toolCatalog()` 返回 `[{name, description, inputSchema, readOnly}]`（**不含**原始 `parameters` 形状）。

### 8.3 每个工具的宿主返回（`dsh_bridge.Bridge.dispatch`）

| 方法 | 宿主处理 | 返回 |
| --- | --- | --- |
| `music_status` | `GET /v1/health` | health 全部字段 + `{"protocol":"music-composer-dsh/1","composition_model":"external-agent-via-plugin","model_requests":false}` |
| `music_guide` | `production_plan(brief, preferences, "arrange")` | 第 3.7 节结构；`brief` 非 str 或 >12000 字符 → `创作要求最长 12000 字符` |
| `music_timbres` | 内存过滤 `public_catalog()` | `{"version","total","offset","instruments":[≤limit]}`；`limit` 非 1..50、`offset` 负数、`query` 非 str、`is_drum` 非 bool → `音色查询需要文本、非负 offset、1..50 的 limit 与布尔 is_drum` |
| `music_score_schema` | `Score.model_json_schema()` + `Track.model_json_schema()` + `ProductionBrief.model_json_schema()` | `{"schema","track_schema","preferences_schema","limits","time_units"}`（见 1.10） |
| `music_validate_score` | `Score.model_validate(score)` | `{"valid":true,"seconds","tracks","notes","score_sha256","listening":{"status":"not_evaluated"}}` |
| `music_projects` | `GET /v1/projects` 或 `/v1/projects/{id}` | 项目行（含 `version`） |
| `music_create_project` | `NewProject(title, score)` + `POST /v1/projects` | 项目行 |
| `music_save_score` | `POST /v1/projects/{id}/commands`，`label` 固定 `"dsh 乐谱编辑"` | 版本行 |
| `music_put_track` | 读基线版本 → 按 `track.id` 替换或追加 → 调 `save_score` | 版本行（**整轨替换；新增轨不改变 `duration`**） |
| `music_render` | `POST /v1/jobs`，头 `Idempotency-Key: dsh-render:<request_id>` | 任务行（202） |
| `music_job` | `GET /v1/jobs/{id}`；成功时附 `audio` | 任务行 + `{"audio":{"artifact_id","path","sha256"}}` + `{"listening":{"status":"not_evaluated"}}` |
| `music_cancel_job` | `POST /v1/jobs/{id}/cancel` | 任务行 |
| `music_export` | `POST /v1/projects/{id}/exports {job_id}`，再查 job | `{"artifact_id","title","version_id","bundle":{artifact_id,path,sha256},"audio":{...},"engineering":<analysis>,"listening":{"status":"not_evaluated"}}` |

宿主侧统一校验（`dispatch` / `dispatch_line`）：

- `method` 必须在白名单，否则 `不支持的工具；不能执行脚本、任意 API 或模型请求`
- `params` 必须是对象，否则 `params 必须为对象`
- 所有记录 ID 必须是 **32 位小写十六进制**，否则 `记录 ID 必须为主机返回的 32 位十六进制编号`
- 请求行必须是**恰好三个键** `{"id","method","params"}`，否则 `请求仅接受 id、method、params`
- `id` 必须是正整数（`type(id) is int`，排除 bool），否则 `请求编号必须为正整数`
- 行长 > `16 * 1024**2` → `请求超过 16 MiB 字符限制`
- `{"method":"shutdown","params":{}}` → 返回 `None`，服务端回 `{"id":1,"result":{"closed":true}}` 后退出

### 8.4 `McRouter`：`bypass` 与 `llm` 两种模式

#### 8.4.1 状态与配置

```js
const LLM_TIMEOUT = 120_000;   // 毫秒
const MAX_RECENT  = 50;

#mode = "bypass"                     // 默认旁路
#llm  = { endpoint: "", model: "", apiKey: "" }
#recent = []                         // 每次调用 push，超过 50 条 shift
#calls  = 0
#closed = false
```

| 方法 | 行为 |
| --- | --- |
| `setMode(mode)` | 只接受 `"bypass"`/`"llm"`，否则 `mode 只能是 bypass 或 llm`；返回新值 |
| `configureLlm({endpoint, model, apiKey})` | `endpoint` 必须字符串，trim 后非空时校验 `http(s)` URL（`大模型 endpoint 必须是 http(s) URL` / `大模型 endpoint 只支持 http 或 https`）；`model` 必须字符串（`大模型 model 必须是字符串`）；`apiKey` 可为 `null`/字符串（`大模型 apiKey 必须是字符串`）；返回 `llmReady()` |
| `llmReady()` | `Boolean(endpoint && model)` |
| `status()` | `{"mode","tools": 13,"calls","recent":[...]}` |
| `call(name, params, {signal, source})` | 工具调用（两种模式共用） |
| `route(instruction, {signal, maxSteps=10, source="router"})` | LLM 工具循环 |
| `close()` | 关闭 client（幂等） |

#### 8.4.2 `call()`

```text
未知工具（name 非字符串或 findTool 未命中）→ Error(`未知工具: ${name}`)
params 非普通对象 → Error("params 必须是普通对象")
entry = {time: new Date().toISOString(), source: source || "agent", tool: name}
成功：entry.ok = true,  entry.ms = Date.now() - started；返回原始结果
失败：entry.ok = false, entry.ms, entry.error = messageOf(error).slice(0, 400)
      抛 new Error(`工具 ${name} 执行失败: ${entry.error}`, {cause}) 并设 code = "TOOL_ERROR"
每次调用 #record：calls += 1、recent.push、>50 shift、调用 logger（logger 抛错被吞）
```

**调用日志不含乐谱正文**，只记工具名、来源、耗时、错误前 400 字符。

#### 8.4.3 `route()`：LLM tool-call 循环

```text
1. mode != "llm" → code="BYPASS"，message="路由器处于 bypass 模式，未启用大模型路由"
2. !llmReady() → code="LLM_NOT_CONFIGURED"，message="尚未配置大模型 endpoint 与 model"
3. instruction 非字符串或空 → Error("route 需要非空的 instruction")
4. maxSteps 非正整数 → Error("maxSteps 必须为正整数")
5. messages = [{role:"system", content: systemPrompt()}, {role:"user", content: instruction}]
6. tools = toolCatalog().map(t => ({type:"function",
             function:{name, description, parameters: t.inputSchema}}))
7. steps = []; model = this.#llm.model
8. for round in 0..maxSteps-1:
     signal?.throwIfAborted()
     data = await #completion({messages, tools, signal})
     if (typeof data.model === "string" && data.model) model = data.model
     message = data.choices?.[0]?.message
     无 message → code="LLM_ERROR"，"大模型返回缺少 choices[0].message"
     toolCalls = Array.isArray(message.tool_calls) ? message.tool_calls : []
     若 toolCalls 为空 → return {final: assistantText(message.content), steps, model}
     messages.push({role:"assistant", content: message.content ?? null, tool_calls: toolCalls})
     对每个 call：
        toolName = call?.function?.name
        args = 解析 call?.function?.arguments：
              undefined/null/"" → {}
              string → JSON.parse，失败 → "工具参数不是合法 JSON"
              结果非普通对象 → "工具参数必须是 JSON 对象"
        toolCallId = String(call?.id ?? `call_${steps.length + 1}`)
        若解析失败：steps.push({tool: toolName || "(未命名)", args: {}, error})
                    messages.push({role:"tool", tool_call_id, content: JSON.stringify({error})})
                    continue
        成功：result = await this.call(toolName, args, {signal, source})
              steps.push({tool, args, result})
              messages.push({role:"tool", tool_call_id, content: jsonText(result)})
        失败：若 signal.aborted 直接抛
              steps.push({tool, args, error: messageOf})
              messages.push({role:"tool", tool_call_id, content: jsonText({error})})
9. 循环耗尽 → code="MAX_STEPS"，Error(`路由超过最大工具轮数（${maxSteps}）`)
```

`assistantText(content)`：字符串直接用；数组按项取 `text` 拼接；`null` → `""`。
`jsonText(value)`：`JSON.stringify(value ?? null)`，序列化失败 → `{"error":"工具结果无法序列化"}`。

返回值：`{final: string, steps: [{tool, args, result} | {tool, args, error}], model}`（HTTP 网关再包一层 `{ok:true, ...}`）。

#### 8.4.4 系统提示装配

```js
#systemPrompt() {
  const routing = [
    "你是 Music Composer Ⅱ 的外部 Agent 路由器。",
    "只能通过提供的 music_* 工具完成用户要求；不要编造渲染、导出或听感结果。",
    "工具结果会以 JSON 回填；最终用中文简要说明实际完成的工作。",
  ].join("");
  const guide = this.guide.trim();
  return guide ? `${guide}\n\n${routing}` : routing;
}
```

即：**SKILL.md 全文（作为 `guide` 传入）+ 空行 + 三句路由约束**。dsh 插件里 `guide = readFileSync("skills/music-composer/SKILL.md")`；`daemon.mjs` 同样读取该文件。

#### 8.4.5 `#completion()`：OpenAI 兼容调用

```js
endpoint = this.#llm.endpoint.replace(/\/+$/, "");
url = endpoint.endsWith("/chat/completions") ? endpoint : `${endpoint}/chat/completions`;
headers = {"content-type": "application/json", ...(apiKey ? {authorization: `Bearer ${apiKey}`} : {})};
timeout  = AbortSignal.timeout(120_000);
combined = signal ? AbortSignal.any([signal, timeout]) : timeout;
body = {model, messages, tools, tool_choice: "auto", stream: false};
```

错误映射：超时 → `大模型请求超时（120 秒）`；外部取消 → `大模型请求已取消`；网络失败 → `大模型请求失败: <msg>`；`!response.ok` → `大模型接口返回 HTTP ${status}${detail ? `：${detail}` : ""}`（detail 截 400 字符）；非 JSON → `大模型接口返回的不是 JSON`；非对象 → `大模型接口返回格式不正确`。全部错误 `code="LLM_ERROR"`，且经 `#redact()` 把 `apiKey` 原文替换为 `[已隐藏]`。

### 8.5 HTTP 网关（`http-gateway.mjs`）

```js
GATEWAY_VERSION = "0.3.0"
GATEWAY_NAME    = "music-composer-ii-router"
MAX_BODY        = 24 * 1024 * 1024
监听            127.0.0.1:<port>（port 默认 0；必须是 0..65535 整数）
```

| 方法 | 路径 | 鉴权 | 请求 | 成功响应 | 失败 |
| --- | --- | --- | --- | --- | --- |
| GET | `/health` | **免鉴权** | — | 200 `{"ok":true,"name":"music-composer-ii-router","version":"0.3.0","mode":"bypass"\|"llm","tools":13}` | 405 `仅支持 GET /health` |
| GET | `/v1/tools` | Bearer | — | 200 `{"tools":[{name,description,inputSchema,readOnly}]}` | 405 `仅支持 GET /v1/tools` |
| POST | `/v1/tools/<name>` | Bearer | JSON 对象（空体视为 `{}`） | 200 `{"ok":true,"tool":name,"result":...}` | 404 `未知工具: <name>`；400 `工具名编码不正确` / `请求体不是合法 JSON` / `请求体必须是 JSON 对象`；405 `仅支持 POST /v1/tools/<name>`；500 工具错误 |
| POST | `/v1/route` | Bearer | `{"instruction": "<非空>"}` | 200 `{"ok":true,"final","steps","model"}` | 400 `缺少 instruction`；**409** `{"ok":false,"code":"BYPASS"\|"LLM_NOT_CONFIGURED","error":...}`；500 其他 |
| GET | `/v1/status` | Bearer | — | 200 `{"ok":true,"mode","tools","calls","recent"}` | 405 |
| POST | `/v1/mode` | Bearer | `{"mode":"bypass"\|"llm"}` | 200 `{"ok":true,"mode":...}` | 400 `mode 只能是 bypass 或 llm`；405 |
| POST | `/v1/llm` | Bearer | `{"endpoint"?,"model"?,"apiKey"?}`（三者都必须是字符串） | 200 `{"ok":true,"llmReady":bool,"mode":...}` | 400 `llm <key> 必须是字符串` / endpoint 校验错误；405 |
| * | 其他 | — | — | — | 404 `未知接口` |

细节：

- 鉴权：`authorization` 头与 `Bearer <token>` **全等**（`timingSafeEqual`，长度不同直接 false）；失败 401 `未授权：需要 Authorization: Bearer <token>`
- 请求体：`content-length > MAX_BODY` 或累计超限 → 413 `请求体超过 24 MiB 上限`
- 响应头：`content-type: application/json; charset=utf-8`、`content-length`、`cache-control: no-store`
- 错误体：`{"ok":false,"error":"<message>"}`，若 `error.code` 存在则附 `"code"`
- `handleRequest` 内部用 `AbortController` 绑定 `req.aborted` / `res.close`，透传到 `router.call/route` 的 `signal`
- `listenGateway` 返回 `{server, port, url: "http://127.0.0.1:<port>", close()}`；`close()` 同时 `closeIdleConnections()`

### 8.6 MCP stdio（`mcp.mjs`）

```js
PROTOCOL_VERSION = "2024-11-05"
SERVER_NAME      = "music-composer-ii"
默认 serverInfo.version = "0.3.0"
传输：逐行 JSON-RPC 2.0（`readline`，crlfDelay: Infinity）；空行跳过
```

| 请求 | 响应 |
| --- | --- |
| 无 `id`（通知，含 `notifications/initialized`） | **不回包**（`null`） |
| 非对象 / 数组 | `{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Invalid Request"}}` |
| `jsonrpc !== "2.0"` 或 `method` 非字符串 | -32600 `Invalid Request` |
| `initialize` | `result: {"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"music-composer-ii","version":"0.3.0"}}` |
| `notifications/initialized` | `null` |
| `ping` | `result: {}` |
| `tools/list` | `result: {"tools":[{name,description,inputSchema}]}`（**注意：MCP 输出不带 `readOnly`**） |
| `tools/call` | `params` 必须是对象且含 `name`；`arguments` 默认 `{}`；成功 `{"content":[{"type":"text","text":JSON.stringify(result ?? null)}],"isError":false}` |
| 未知方法 | -32601 `Method not found` |
| 内部异常 | -32603 `Internal error` |
| JSON 解析失败 | `{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}` |

`tools/call` 失败**不抛协议错误**，而是 `{"content":[{"type":"text","text":"<error message>"}],"isError":true}`（文档 §7 明确“失败用 isError 返回”）。缺参数错误文案：`tools/call 需要 name 与 arguments`、`tools/call 缺少工具名`。

`source` 标记：MCP 调用 `router.call(..., {source:"mcp"})`；HTTP 调用 `source:"http"`；dsh 插件调用 `source:"dsh"`；直连 `agent`/`router`。

### 8.7 `daemon.mjs` CLI

```text
用法: node plugins/dsh-music-composer/daemon.mjs [选项]

  --host-exe <path>      冻结音乐主机路径
  --data <dir>           独立资料库目录
  --workspace <dir>      工作区根目录，默认当前目录
  --mcp                  启用 stdio MCP（stdout 只输出 MCP 帧）
  --http-port <n>        HTTP 端口，默认 0（随机）
  --token <str>          HTTP Bearer token，默认随机生成
  --mode bypass|llm      路由模式，默认 bypass
  --llm-endpoint <url>   OpenAI 兼容 endpoint
  --llm-model <name>     模型名称
  --llm-key-env <ENV>    从环境变量读取 API key
```

- 布尔标志：`mcp`, `help`；其余需要值（支持 `--k=v` 与 `--k v`）
- `--host-exe` 必须等于 `<workspace>/release/win-unpacked/resources/host/music-agent-host.exe`（Windows 路径大小写不敏感），否则报 `BridgeClient 只启动 <workspace>/release/...；请同时用 --workspace 指定冻结包所在工作区`
- 资料库默认 `%APPDATA%/music-composer-ii/dsh-library`；token 默认 `randomBytes(32).toString("hex")`
- `--mode llm` 且缺 endpoint/model → `--mode llm 需要 --llm-endpoint 与 --llm-model`
- 启动顺序：先 `client.call("music_status", {})` 真正拉起主机，**再**输出就绪帧 `{"ready":true,"http":"http://127.0.0.1:<port>","token":"<hex>","mode":"<mode>"}`
- `--mcp` 时就绪帧写 **stderr**（stdout 只留给 MCP 帧）
- 信号：`SIGINT`/`SIGTERM` → 关 client、关 gateway、`process.exit(0)`

### 8.8 dsh 插件注册（`index.mjs`）

```js
export const name = "music-composer-ii";
export const inject = ["tools", "systemPrompt"];
export const Config = z.object({
  workspaceRoot: z.string().required(),
  dataDirectory: z.string(),
  mode: z.string(),
  llmEndpoint: z.string(),
  llmModel: z.string(),
  apiKeyEnv: z.string(),
});

apply(ctx, config):
  client = new BridgeClient(config); ctx.effect(() => () => client.close());
  guide  = readFileSync("./skills/music-composer/SKILL.md", "utf8");
  router = new McRouter({client, guide});
  if (config.mode !== undefined) router.setMode(config.mode);
  if (任一 llm* 配置存在) router.configureLlm({endpoint, model, apiKey: env[apiKeyEnv]});
  ctx.systemPrompt.section({name: "music-composer-ii", order: 2700, text: guide, interpolate: false});
  for ([toolName, description, parameters] of TOOL_SPECS)
      ctx.tools.register(defineTool({
        name: toolName, description, parameters,
        output: {schema: {type: "json"}, render: (_args, value) => [{type: "text", text: JSON.stringify(value)}]},
        execute: (args, exec) => router.call(toolName, args, {signal: exec.signal, source: "dsh"}),
      }));
```

`order: 2700`、`interpolate: false` 是硬编码，移植时保持一致（决定 SKILL.md 在系统提示中的位置）。

### 8.9 SKILL.md（系统提示正文，22 行，要点）

1. 作曲由当前 dsh Agent 完成，插件**不代调**桌面语言模型、不使用音乐生成模型
2. 先 `music_status`，再读 `music_score_schema` 与 `music_guide`（携带用户原始要求）
3. 需要真实乐器时用 `music_timbres` 搜索；不编造下载/安装状态
4. `music_guide.preferences` 受枚举约束；自由风格写 `brief`/`substyle`
5. `library_busy` 表示另一进程占用资料库；不要删锁、不要改安全策略、不要杀进程
6. v3 语义：`musical` 下 `duration`/`start`/`duration` 均为四分音符拍，秒=拍×60/BPM；4/4 每小节 4 拍
7. 音高 MIDI 0..127；`velocity`/`gain` 0..1；`pan` -1..1；声部 ID 与音符 ID 全曲唯一
8. 鼓轨 `is_drum=true` 每个音符必须带 `drum`；采样鼓一类一轨；有音高轨不带 `drum`
9. **只提交 JSON 数据**，不写/执行 shell、Python、Ruby、自定义 DSP、下载命令
10. 长曲按段落规划；不能用“增加 duration”把短循环冒充长曲
11. `music_put_track` 替换同 ID 整轨并保留其他轨；新增长度需先在完整乐谱中改
12. 每次保存用返回的新版本 ID 作为后续 `base_version_id`；冲突先读实际版本再合并
13. 相同编辑重发沿用 `command_id`；`request_id` 同理
14. 成功后 `music_export` 交付实际 MP3 与 ZIP；默认不自动播放；临时 WAV 由主机清理
15. 工程检查 / 结构检查 / 转录复核 / 听感是**不同字段**；没有实际检查就写未验收
16. 资料库默认 `%APPDATA%/music-composer-ii/dsh-library`，与桌面 `library` 分开；旧 `D:/Music Composer` 只读

---

## 9. Agent 网关面板与桥（`AgentGateway.tsx`、`agent_gateway.py`、`dsh_bridge.py`、`bridge-client.mjs`）

### 9.1 桌面面板（`apps/desktop/src/AgentGateway.tsx`）

组件 props：`{project?, score?, track?, busy=false, settingsOnly=false, onNotice(text), onAdopted?(versionId)}`。

本地状态：`info`、`error`、`instruction`、`working`、`log[{tool, ok, detail}]`、`answer`、`endpoint`、`model`、`apiKey`、`showToken`。

数据来源：`window.music.agentInfo()`，**每 5 秒轮询一次**（`setInterval(..., 5000)`）；`configure` 走 `window.music.agentConfigure(patch)` 并用返回值刷新。

布局与显示内容：

| 区块 | 内容 |
| --- | --- |
| 标题栏 | `编曲 Agent 网关` + 徽标：`mode==="llm"` → `模型路由`（class `pill`），否则 `旁路 BYPASS`（`pill neutral`） |
| 主机 | `info.host`，未加载时 `连接中…` |
| HTTP 工具接口 | `info.http`（为空时 `启动中…`）+ 复制按钮 |
| 访问令牌 | `showToken ? info.token : "••••••••••••••••"`；未加载 `—`；切换显示 + 复制 |
| MCP 命令 | 显示固定文案 `daemon.mjs --mcp（复制完整命令）`，`title` 属性放完整命令；复制按钮复制 `info.mcpCommand` |
| 说明 | `本机 Agent 通过 MCP 或 HTTP 调用 {tools.length} 个 music_* 工具完成编曲；乐谱、版本、渲染与导出由插件工具写入本应用。旁路模式不调用任何模型。` |
| 模式切换 | 两个按钮：`旁路` / `模型路由`，`onClick` → `configure({mode})`；`working` 时禁用 |
| 模型接口（`<details>`，`settingsOnly` 时默认展开） | 摘要：`模型接口（OpenAI 兼容）` + ` · 已就绪` / ` · 未配置`；三个输入：`服务地址`（placeholder `https://api.example.com/v1`）、`模型名`（placeholder `deepseek-v4.1-flash`）、`密钥（仅保存在本机内存）`（`type=password`，placeholder `留空则沿用已保存密钥`）；按钮 `保存并启用模型路由` → `configure({mode:"llm", endpoint, model, ...(apiKey ? {apiKey} : {})})` |
| 路由区（非 `settingsOnly`） | 文本域 `交给本机 Agent`（placeholder `例如：保留旋律，加一条八分音符的贝斯和轻鼓，结尾留白一小节`）；提示文案三态；发送按钮 `交给 Agent 编曲` |
| 步骤日志 | `<ol class="gateway-steps">`，失败项加 `failed`，显示 `<b>tool</b><span>detail</span>` |
| 最终回答 | `answer` 段落 |
| 工具清单（`<details>`） | `工具清单 · {tools.length}`，每项 `<code>name</code><span>description</span>` |
| 最近调用（`<details open>`） | `{recent}` 倒序：`HH:MM:SS`、`tool`、`{ms} ms` 或 `error`；失败项 `failed` |

`canRoute = mode === "llm" && llm.ready && !busy && !working`。

提示文案（逐字）：

```text
mode === "llm" && llm.ready  → "路由器会调用工具写谱并渲染"
mode === "llm" && !llm.ready → "先填写模型接口，或切换到旁路模式"
mode === "bypass"            → "旁路模式：请在外部 Agent 中直接调用工具"
```

`route()` 拼装的指令上下文（\n 连接）：

```text
项目 ID：{project.id}
当前版本 ID：{project.current_version_id}
曲名：{project.title}
当前选中声部：{track?.name ?? "无"}（ID {track?.id ?? "无"}）
总拍数：{score?.duration ?? 0}，BPM：{score?.bpm ?? 120}，时基：{score?.timebase ?? "musical"}
用户要求：{instruction.trim()}
```

返回处理：`answer = result.final`；`log = result.steps.map(s => ({tool, ok, detail: s.error ?? s.summary}))`；若 `result.latest_version_id` 存在且 != 当前版本 → `await onAdopted(latest)` + 提示 `外部 Agent 已写入新版本，已载入编辑器`，否则 `外部 Agent 已完成本轮编曲`。`finally` 里重新 `load()` 并 `setWorking(false)`。

### 9.2 渲染进程 IPC 契约（`types.ts` 的 `window.music`）

```ts
agentInfo(): Promise<AgentGatewayInfo>
agentConfigure(patch: {mode?: "bypass"|"llm"; endpoint?: string; model?: string; apiKey?: string}): Promise<AgentGatewayInfo>
agentRoute(instruction: string): Promise<AgentRouteResult>
```

```ts
AgentGatewayInfo = {
  http: string; token: string; mode: "bypass"|"llm";
  llm: {endpoint: string; model: string; ready: boolean};
  tools: {name: string; description: string}[];
  recent: {time: number; tool: string; ok: boolean; ms: number; error?: string}[];
  mcpCommand: string; library: string; host: string;
}
AgentRouteResult = {final: string; steps: {tool: string; ok: boolean; summary: string; error?: string}[]; latest_version_id?: string | null}
```

`recent[].time` 在面板里用 `new Date(value)` 渲染，而 router 内部记录的是 ISO 字符串——**IPC 层做了 `time` 数值化**（Electron 主进程实现，不在本工作区源码内）。

同一 IPC 契约还包含（与本轮渲染/音频相关）：

```ts
openAudioFile(): Promise<LocalAudioFile | null>
closeAudioFile(id): Promise<void>
cancelAudioOpen(): Promise<void>
openScoreFile(): Promise<{project_id, version_id} | null>
importMidi(): Promise<{project_id, version_id, tracks, notes, warnings} | null>
exportMidi(projectId, versionId): Promise<string | null>
importAudioNotes(id, {engine: "auto"|"piano"|"dsp", max_seconds, mode?: "melody"|"polyphony", preserve_high_notes?: boolean}): Promise<{project_id, job_id, version_id, source_audio_id}>
request<T>(method, path, body?): Promise<T>
saveArtifact(id, extension): Promise<string | null>
```

### 9.3 宿主 Agent 网关（`agent_gateway.py`）

回环 TCP 上的**受控 JSON 行协议**，端口在启动时随机分配并随握手输出。

| 项 | 值 |
| --- | --- |
| 监听 | `asyncio.start_server(handle, sock=sock)`，socket 来自 `listen()`（`127.0.0.1:0`） |
| 首行 | 客户端发 `{"token":"<agent_token>"}`；服务端用 `hmac.compare_digest` 常量时间比较 |
| 失败 | `{"ready":false,"error":"网关令牌无效"}` 后关闭连接 |
| 成功 | `{"ready":true,"protocol":"music-composer-dsh/1","transport":"tcp"}` |
| 单行上限 | `MAX_LINE = 16 * 1024**2`；超限 → `{"id":null,"error":{"type":"ValueError","message":"请求过大"}}` 后关闭 |
| 请求分发 | `dispatch_line(bridge, line)`，与 stdio 模式完全同一套方法（13 个） |
| `shutdown` | `dispatch_line` 返回 `None` → 回 `{"id":1,"result":{"closed":true}}` 后关闭 |
| 异常 | 只关闭当前连接；回 `{"id":null,"error":{"type":"<Exc>","message":"网关处理失败"}}` |
| 内部 HTTP 客户端 | `httpx.ASGITransport(app=app)`，`base_url="http://music.internal"`，`Authorization: Bearer <api_token>`，`timeout=httpx.Timeout(60, read=600)` |

`MAX_MESSAGE = 12000` 在该模块中定义但**未被引用**（实际长度校验写在 `guide()` 里、用的是字面量 `12000`），也不是传输上限（传输上限是 `MAX_LINE = 16 MiB`）。

### 9.4 `dsh_bridge.py`（stdio 模式）

| 项 | 值 |
| --- | --- |
| 协议串 | `PROTOCOL = "music-composer-dsh/1"` |
| 单行上限 | `MAX_LINE = 16 * 1024**2`（字符数检查用 `len(line) > MAX_LINE`） |
| stdout | 只输出协议帧：`{"protocol":"music-composer-dsh/1","ready":true}` 然后逐行 `{"id","result"}` 或 `{"id","error"}` |
| 编码 | `sys.stdin/stdout.reconfigure(encoding="utf-8")` |
| 读取 | `asyncio.to_thread(sys.stdin.readline, MAX_LINE + 1)` |
| 资料库 | `validate_data_directory(root)`（见 5.7），`root.mkdir(parents=True, exist_ok=True)`，`with exclusive(root/"host.lock")` |
| 令牌 | `secrets.token_hex(32)` 仅进程内使用，不输出 |
| 生命周期 | `async with app.router.lifespan_context(app), httpx.AsyncClient(ASGITransport...)` |
| 关闭 | 收到 `shutdown` → 回 `{"id":1,"result":{"closed":true}}` 并 break |

`dispatch_line` 错误形状：

```json
{"id": <原 id 或 null>,
 "error": {"type": "<ExceptionClassName>",
           "message": "<≤1200 字符>"}}
```

`message` 生成规则：

- `pydantic.ValidationError` → 取前 8 条，拼 `".".join(loc) + ": " + msg`，用 `"; "` 连接（且 `include_input=False, include_url=False`，避免回传大乐谱）
- `type(error) is ValueError` → `str(error)` 原文
- 其他异常 → 固定文案 `工具或乐谱校验失败，请检查字段与记录编号`

`Bridge.api()` 对 HTTP 错误统一转成 `ValueError(f"HTTP {status}: {detail}")`，其中 `detail = body["error"] or "请求校验失败，请按 music_score_schema 检查字段"`。

`Bridge.artifact()`：读文件、比对 `sha256`，不符 → `产物 SHA-256 不匹配，不能交付已变化的文件`。

### 9.5 `BridgeClient` / `HostConnection`（插件侧如何连主机）

```js
PROTOCOL = "music-composer-dsh/1"
默认 dataDirectory = APPDATA/music-composer-ii/dsh-library
spawn: <workspace>/release/win-unpacked/resources/host/music-agent-host.exe
args : ["--dsh-stdio", "--data", dataDirectory]
cwd  : <workspace>/release/win-unpacked/resources
env  : {...process.env, PYTHONUTF8: "1", MUSIC_AGENT_RESOURCES: <resources>/resources}
stdio: ["pipe","pipe","pipe"]，windowsHide: true，shell: false
```

| 行为 | 细节 |
| --- | --- |
| 池化 | `globalThis[Symbol.for("music-composer-ii.hosts.v2")]` 上的 `Map<canonicalDataDir, {connection, references}>`；热重载复用同一主机 |
| 同库不同工作区 | 直接报错 `同一资料库已由另一工作区的音乐主机占用，请使用独立 dataDirectory` |
| 路径规范化 | `realpath`（ENOENT 时退回 `resolve`），Windows 转小写后再比较 |
| 禁止桌面库 | 与 `APPDATA/music-composer-ii/library` 相同 → `dsh 必须使用独立资料库，不能占用桌面应用的 library` |
| 启动超时 | `60000 ms` → `音乐主机启动超时，请检查完整桌面包` |
| 首次就绪 | 第一行必须是 `{protocol:"music-composer-dsh/1", ready:true}`；`ready:false` 时用 `error.code`（如 `library_busy`） |
| 占锁重试 | 仅 `code === "library_busy"` 时最多重试 **8** 次，每次间隔 `500 ms`；其他错误不重试 |
| 请求超时 | `60000 ms` → 关闭 stdin，并报 `音乐工具响应超时，结果未知；请先查询项目/任务，不要盲目重发编辑` |
| 单请求大小 | `JSON.stringify({id,method,params}) + "\n"` 长度 > `16 * 1024**2` → `乐谱请求超过 16 MiB 字符限制，请按轨编辑` |
| 行上限 | 主机返回单行 > `32 * 1024**2` → `音乐主机返回超过协议限制` |
| 失败即整条连接报废 | `fail()` 会 reject 所有 pending 并清空；已写入管道的内容不自动重发（保留幂等语义） |
| 关闭 | 先发 `shutdown`（超时 `min(60000, 15000)`），再 `retire()`：`stdin.end()`，等 `15000 ms`，未退则 `kill()`，再等 `5000 ms` |
| 诊断 | 保留 stderr 最后 **2000** 字符；若匹配 `/in exclusive[\s\S]*PermissionError/`，归类为 `library_busy` 并给固定中文提示（兼容旧冻结主机） |

请求序号：`this.sequence` 自增整数（从 1 开始），每个 `HostConnection` 独立；响应按 `id` 匹配 pending。

### 9.6 连接全图

```text
DSH Agent (LLM)
  │  ① systemPrompt 注入 SKILL.md（order 2700）
  │  ② 原生工具调用 music_*（source="dsh"）
  ▼
McRouter (plugins/.../router.mjs)  ──日志≤50 / mode bypass|llm / maxSteps 10 / 120s──┐
  │  ③ BridgeClient.call → JSON 行                                            │
  ▼                                                                           │
music-agent-host.exe --dsh-stdio --data <dsh-library>                          │
  │  stdout: {"protocol":"music-composer-dsh/1","ready":true}                   │
  │  逐行 {"id","method","params"} → {"id","result"|"error"}                    │
  ▼                                                                           │
Bridge.dispatch → 13 方法 → httpx ASGITransport → FastAPI /v1/*  ───────────────┘
  │
  ├─ SQLite library.db（WAL）
  ├─ Scheduler（0.15s 轮询）→ spawn worker → render / audio_import
  └─ artifacts / exports

桌面 Electron 主进程 ──(IPC)── React 面板 AgentGateway.tsx
  │  另起一个 HostConnection（HTTP 端口 + agent_port）
  ├─ HTTP：Bearer token，/v1/*（渲染、编辑、导出、MIDI）
  └─ Agent 网关端口：{"token":"<agent_token>"} 握手后同一 13 方法
        └─ 桌面内嵌 McRouter + http-gateway（127.0.0.1，供外部 Agent）
```

---
## 10. 桌面数据模型（`types.ts`、`piano-roll-model.ts`、`AgentGateway.tsx`、`audition-model.ts`）

### 10.1 UI 侧类型（`types.ts`，逐字）

```ts
export interface Note {
  id: string; start: number; duration: number; pitch: number;
  velocity: number; drum: string | null;
}
export interface Track {
  id: string; name: string; synth: string; instrument_id?: string | null;
  gain: number; pan: number; is_drum: boolean; mute: boolean; solo: boolean;
  events: Note[];
}
export interface Score {
  schema_version: 3; title: string; timebase: "musical" | "absolute";
  bpm: number; duration: number; seed: number; source_offset_seconds: number;
  origin: string; review_status: string; tracks: Track[];
}
export interface Version { id: string; parent_id: string | null; score: Score; label: string; created: number }
export interface Project {
  id: string; title: string; current_version_id: string;
  archived: number; updated: number; version?: Version;
}
```

注意 `origin` / `review_status` 在 TS 侧是宽 `string`（没有枚举），`archived` 是 `number`（0/1），`created`/`updated` 是数值秒。

`Job`（字段比后端多几个可选项）：

```ts
interface Job {
  can_resume?: boolean | number;
  id: string; project_id: string; version_id: string; kind: string;
  status: string; attempt: number; error: string | null;
  payload: {
    source_audio_id?: string; brief?: string;
    work_mode?: "legacy" | "arrange" | "mix";
    production_plan?: { specialist: string; genre: string };
  };
  result: {
    raw_version_id?: string; source_audio_id?: string;
    transcription?: { engine?: string; bpm?: number; key?: string; tempo_confidence?: number;
      warnings?: string[]; notes?: number; raw_notes?: number;
      mode?: "melody" | "polyphony";
      cleanup?: { input_notes: number; output_notes: number; removed_notes: number;
        merged_notes: number; recovered_high_notes?: number; protected_high_notes?: number;
        mode: string; warnings: string[] } };
    version_id?: string; audio_id?: string; explanation?: string; plan?: string[];
    structural?: StructuralReport;
    rhythm?: { warnings: { section_id: string; track_id: string; bar: number; message: string }[] };
    listening?: { status: "not_evaluated" };
    analysis?: { passed: boolean; integrated_lufs: number; true_peak_dbtp: number;
      duration_seconds: number;
      section_diagnostics?: { warnings: { message: string; section_id: string }[] } };
    awaiting_user?: boolean;
  } | null;
}
```

`LivePreview` / `StructuralReport` / `Timbre` / `AgentToolInfo` / `AgentGatewayInfo` / `AgentRouteResult` / `LocalAudioFile` 见 9.2 与源码；其中 `StructuralReport` 是 issue/warning 的**弱化视图**（只保留 `message`）：

```ts
interface StructuralReport {
  status: "passed" | "needs_revision";
  issues: { message: string }[]; warnings: { message: string }[];
  listening_evaluated: boolean;
}
```

`Timbre`（目录的 UI 视图）：`{id, name, category, description, caution, is_drum, drum?, genres[], license, vocal}`。

统一请求助手：

```ts
export const api = <T>(path: string, body?: unknown, method = body === undefined ? "GET" : "POST") =>
  window.music.request<T>(method, path, body);
```

### 10.2 钢琴卷帘常量（`piano-roll-model.ts`）

```ts
export const KEY_WIDTH = 78;          // 左侧琴键宽度
export const RULER_HEIGHT = 26;
export const STAFF_TOP = 28;
export const STAFF_BOTTOM = 142;
export const STAFF_GAP = 16;          // 五线谱线间距基准（半间距 = 8）
export const GRID_TOP = 148;
export const VELOCITY_HEIGHT = 56;
export const ROLL_HEIGHT = 566;
export const GRID_BOTTOM = ROLL_HEIGHT - VELOCITY_HEIGHT;   // = 510
export const PIANO_MIN = 21;          // A0
export const PIANO_MAX = 108;         // C8
export const DRUM_CLASSES = ["kick","snare","hat","tom","cymbal","unknown_percussion"] as const;
export type PitchGrid = 1 | 0.5 | 0.25;           // 半音 / 50 音分 / 25 音分
export const SNAP_STEPS = [4, 2, 1, 0.5, 0.25, 0.125, 1/3, 1/6, 0.05] as const;
export const DEFAULT_NOTE_LENGTH = 1;
export const STAFF_BOTTOM_LINE = { treble: 37, bass: 18 } as const;
```

吸附标签（`snapLabel`，逐字）：`1/1 全音符`、`1/2 二分`、`1/4 四分`、`1/8 八分`、`1/16 十六分`、`1/32 三十二分`、`三连音 1/3`、`三连音 1/6`、`自由微调`（0.05）。

### 10.3 坐标与音高换算

```ts
clamp(v,min,max) = max(min, min(max, v))
snap(v,step)     = Math.round(v / step) * step      // JS：四舍五入远离零（正数即 half-up）
```

| 函数 | 公式 |
| --- | --- |
| `pitchBounds(notes)` | 初始 `{min:21, max:108}`；对每个有限 `pitch`：`min=min(min,floor(p))`、`max=max(max,ceil(p))`；再 `clamp(...,0,127)` |
| `pitchViewport(center, zoom, step, bounds)` | `height = 510-148 = 362`；`wanted = max(12, round(24 / (clamp(zoom,0.5,6) * step)))`；`rows = min(floor((max-min)/step)+1, wanted)`；`distance=(rows-1)*step`；`min=clamp(snap(center-distance/2, step), bounds.min, bounds.max-distance)`；`max=min+distance`；`rowHeight=height/rows` |
| `pitchAtY(y, vp)` | `y < 148 \|\| y >= 510` → `null`；否则 `vp.max - floor((y-148)/vp.rowHeight) * vp.step` |
| `yForPitch(p, vp)` | `148 + ((vp.max - p)/vp.step) * vp.rowHeight` |
| `pitchLabel(p)` | `base=floor(p+1e-8)`；`cents=round((p-base)*100)`；名=`names[base%12] + (floor(base/12)-1)`；`cents ? 名+" +"+cents+"¢" : 名`；names 用 `C,C♯,D,D♯,E,F,F♯,G,G♯,A,A♯,B` |
| `isBlackKey(p)` | `[1,3,6,8,10].includes(floor(p)%12)` |
| `pitchClass(p)` | `((round(p)%12)+12)%12` |
| `diatonicIndex(p)` | `octave=floor(p/12)`；`step=[0,0,1,1,2,3,3,4,4,5,5,6][pc]`；返回 `octave*7+step` |
| `staffClef(notes)` | 空→`treble`；中位数 `< 57` → `bass`，否则 `treble` |
| `staffY(p, clef)` | `bottom = 142-28 = 114`；`bottom - (diatonicIndex(p) - STAFF_BOTTOM_LINE[clef]) * (16/2)` |
| `timeViewport(duration, zoom, offset)` | `span = duration / clamp(zoom,1,64)`；`offset = clamp(offset, 0, max(0, duration-span))` |
| `zoomTimeAt(vp, duration, zoom, anchor)` | `fraction=clamp(anchor,0,1)`；`under=vp.offset+vp.span*fraction`；`next=timeViewport(duration,zoom,0)`；返回 `timeViewport(duration, zoom, under-next.span*fraction)` |
| `followTime(vp, position, duration)` | `position < offset` → `offset = position - span*0.1`；`position >= offset+span` → `offset = position - span*0.9`；再 clamp |
| `seekSeconds(sec, dir, measure, bpm, total)` | `clamp(sec + dir*(60/bpm)*(measure?4:1), 0, total)` |
| `panPitch(vp, dir, octave, bounds)` | `half=(max-min)/2`；`clamp((min+max)/2 + dir*(octave?12:1), bounds.min+half, bounds.max-half)` |
| `beatToX(beat, time, width)` | `78 + ((beat-time.offset)/time.span) * (width-78)` |
| `xToBeat(x, time, width)` | `time.offset + ((x-78)/max(1,width-78)) * time.span` |
| `noteRect(note, time, pitches, width)` | `px = max(1,width-78)/time.span`；`x=beatToX(start)`；`y=148+((max-pitch)/step)*rowHeight`；`width=max(4, duration*px)`；`height=rowHeight` |
| `velocityAtY(y)` | `top=520, bottom=556`；`clamp(1-(y-top)/(bottom-top), 0.02, 1)` |
| `velocityY(v)` | `top + (1-clamp(v,0.02,1))*(bottom-top)` |
| `formatBarBeat(beat)` | `bar=floor(beat/4)+1`；`within = beat-floor(beat/4)*4+1`；`` `${bar}.${Number(within.toFixed(2))}` `` |

`seekSeconds` 的 `measure=true` 恒按 **4 拍**（与 4/4 假设一致；谱面没有 time_signature 字段）。

### 10.4 命中测试

```ts
hitTestDetailed(notes, x, y, time, pitches, width):
  x < 78 || x > width || y < 148 || y >= 510 → null
  从最后一个音符往前遍历（后绘制者优先）：
      rect = noteRect(note)
      x >= rect.x-2 && x <= rect.x+rect.width+2 && y >= rect.y && y < rect.y+rect.height
  edge = x <= rect.x + min(6, rect.width/3)                     → "left"
         x >= rect.x + rect.width - min(6, rect.width/3)        → "right"
         否则                                                    → "body"
```

容差：横向 ±2 px；边缘抓取宽度 `min(6, width/3)`；`notesInBox` 用矩形相交（`rect.x+width >= left && rect.x <= right && rect.y+height >= top && rect.y <= bottom`）。

### 10.5 编辑函数（纯函数，输入输出都是 `Note[]`）

`clampNote(note, duration)`（所有编辑的最终归一层）：

```ts
start    = clamp(note.start, 0, max(0, duration - 0.05))
start    = Number(start.toFixed(4))
duration = Number(clamp(note.duration, 0.05, max(0.05, duration - start)).toFixed(4))
pitch    = Number(clamp(note.pitch, 0, 127).toFixed(4))
velocity = Number(clamp(note.velocity, 0.02, 1).toFixed(4))
```

即 UI 保证：`start ≥ 0`、`duration ≥ 0.05`、`velocity ≥ 0.02`、4 位小数；比后端（`duration > 0`、`velocity ≥ 0`）更严。

| 函数 | 语义 |
| --- | --- |
| `moveNotes(notes, ids, deltaBeats, deltaPitch, duration)` | 空选择原样返回。`beats = clamp(deltaBeats, -minStart, duration-maxEnd)`；`pitch = clamp(deltaPitch, -lowest, 127-highest)`；逐音符加偏移后 `clampNote` |
| `resizeNote(notes, id, edge, beat, grid, duration)` | `right`：`duration = max(grid/2, snap(beat-start, grid))`；`left`：`start = clamp(snap(beat,grid), 0, end-grid/2)`，`duration = end-start`；再 `clampNote` |
| `quantizeNotes(notes, ids, grid, duration)` | `start = snap(start, grid)`；`duration = max(grid, snap(duration, grid))`；再 `clampNote` |
| `copyNotes(notes, ids)` | 选中项按 `(start, pitch)` 排序，`start` 归一到最早者（4 位小数），只保留 `start,duration,pitch,velocity,drum` |
| `pasteNotes(notes, clip, at, duration, makeId)` | 新 id = `makeId()`；`start = at + item.start`；过滤 `start >= duration`；`clampNote`；返回 `{events, ids}` |

### 10.6 手势 → 单轨编辑 → 新版本

编辑画布是**单个 `<canvas>`**，指针事件在 `PianoRoll.tsx` 内处理；`DragState` 联合类型：

```ts
{kind:"create", base: Note[], id: string, start: number, moved: boolean}
| {kind:"move", base: Note[], ids: string[], anchorX, anchorY, beats, pitch, moved}
| {kind:"resize", base: Note[], ids: string[], edge: "left"|"right", beat: number}
| {kind:"marquee", x1,y1,x2,y2}
| {kind:"velocity", base: Note[], ids: string[]}
```

手势表：

| 手势 | 起始条件 | 过程 | 结束（提交规则） |
| --- | --- | --- | --- |
| 新建音符 | 空白处左键（非 Shift/Alt）；鼓轨要求命中行 == 该轨 `drumClass`，否则提示 `此采样鼓轨只在对应鼓行添加音符；其他鼓件请另建声部。`；有音高轨要求 `21 ≤ pitch ≤ 108`，否则 `新音符范围为 A0–C8；历史音域外音符仍可选中和编辑时值。` | 水平拖动改 `duration`：`end = clamp(snap(unitAtX(x)), start+timeSnap/2, duration)`，`duration = max(timeSnap/2, end-start)` | 未拖动 → 用默认短音符（`min(max(timeSnap, 0.5), duration-start)`）提交；拖动过 → 提交当前值 |
| 移动 | 命中音符 `body` | `beats = snap(Δx, timeSnap)`；`rows = track.is_drum ? 0 : round((anchorY-y)/rowHeight)`；调 `moveNotes`；`moved` 标记是否真移动 | `moved=false`（纯点击）→ **不提交**，只选中+试听；`true` → 提交 |
| 改长（右边缘） | 命中 `right` | 每次移动对每个 id 调 `resizeNote` | pointerup 提交 |
| 改长（左边缘） | 命中 `left` | 同上 | pointerup 提交 |
| 框选 | 空白处 Shift 或 Alt | 更新 `marquee` 矩形 | `notesInBox` → 设选中，**不提交** |
| 力度 | 力度区（`y > 510`）拖动 | `velocity = velocityAtY(y)` | pointerup 提交 |
| 选中切换 | 音符上 Shift+左键 | — | 只改选择 |
| 删除单个 | 右键音符 | — | `commit(events.filter(id ≠ note.id))` |
| 删除所选 | `Delete` | — | 同上，按选择集 |
| 复制/粘贴/再制 | `Ctrl+C` / `Ctrl+V` / `Ctrl+D` | `copyNotes` / `pasteNotes` / 原位偏移复制 | 各提交一次 |
| 微调 | 方向键（`Shift` = 八度或整小节） | 移动所选 | 每步提交 |
| 量化/移调 ±1/±12 | 工具按钮 | `quantizeNotes` / 平移 | 各提交一次 |
| 视图缩放/平移 | 滚轮（时间）、`Ctrl`/琴键区滚轮（音高）、`Shift`（平移）、`A/D` 定位、`W/S` 移可见音区、`Space` 播放 | 只改 `zoom`/`offset`/`pitchZoom`/`pitchCenter` | **不写谱** |

`commit(next)` 的唯一出口：

```ts
const commit = (next: Note[]) => {
  resetDrag();
  if (track) onChangeNotes(next);          // 整轨替换，不是逐音符补丁
};
```

App 侧：

```ts
onChangeNotes={(events) => updateNotes(events)}      // App.tsx:1435

function updateNotes(events: Note[], label = "编辑音符") {
  save({...score, tracks: score.tracks.map(t => t.id === track.id ? {...t, events} : t)}, label);
}

async function save(next: Score, label = "编辑乐谱") {
  if (!project || busy) return;                       // busy 串行化，不排队
  await perform(async () => {
    const version = await api<Version>(`/v1/projects/${project.id}/commands`, {
      base_version_id: project.current_version_id,
      command_id: id(),                               // 每次新 uuid
      score: next,
      label,
    });
    setProject({...project, current_version_id: version.id, version});
    setScore(version.score);
    setUndoIds(ids => [...ids, project.current_version_id]);
    setRedoIds([]);
    await refresh();
  });
}
```

由此可得三条硬性 UI 语义：

1. **一次手势 = 一次整轨替换 = 一个新版本**，没有节流/防抖、没有局部 patch、没有“拖动中保存”；拖动期间只改本地 `working` 副本。
2. `command_id` **每次都是新 uuid**（不做手势级幂等）；幂等只在“网络重试同一请求”时由调用方复用同一 id。
3. 撤销/重做 = 版本指针移动：`adopt(versionId, "undo"|"redo")` → `POST /restore {version_id, base_version_id: current}`；`undoIds`/`redoIds` 存的是**版本 ID 栈**，历史本身从不删除。

编辑标签（`label`）：`编辑乐谱`（默认）、`调整声部`、`编辑音符`（画布默认）、`添加音符`、`删除音符`；转录整理另有 `识别旋律整理`、`保留多音识别`、`补回有原音支持的高音`。

只读保护：`readOnly` 时 `writeLocked` 阻止一切写入；`busy` 时 `save()` 直接 return（会丢弃这次编辑）。

### 10.7 试听模型（`audition-model.ts`）

唯一导出：

```ts
export function sampleOffset(elapsed: number, rate: number, loopStart: number, loopEnd: number) {
  const offset = Math.max(0, elapsed) * rate;
  return offset < loopEnd ? offset : loopStart + ((offset - loopEnd) % (loopEnd - loopStart));
}
```

语义与约束：

- 采样播放位置 = `elapsed × rate`；超过循环终点后**回卷到 loopStart**，按 `(offset - loopEnd) % (loopEnd - loopStart)` 取相位
- 用途注释：`连续播放与进度跳转使用相同的持续采样循环相位` —— 即播放与 seek 复用同一相位函数，避免跳转后相位跳变
- 隐含前提：`loopEnd > loopStart`（否则取模除零）；`rate > 0`
- 消费方 `score-audition.ts`（Web Audio 实时试听）：`AudioContext` + `GainNode`（上限 0.6）→ `DynamicsCompressorNode`（`threshold=-6`、`ratio=12`）→ destination；`setVolume` 用 `setTargetAtTime(v, now, 0.015)`；`stop()` 里 `generation += 1` 并停掉所有 `active` 源。注释明确：`用户主动触发的本地符号试听；不调用模型，不替代离线 MP3 工程检查。`
- 试听与最终 MP3 是两套引擎（Web Audio vs 32 kHz 离线 DSP），允许音色不一致，但不得宣称等价

---
## 11. 移植到 Rust 的要点

### 11.1 推荐移植顺序（每一步都可独立验收）

| 阶段 | 内容 | 依赖 | 验收标准 |
| --- | --- | --- | --- |
| **P0** 基础类型与校验 | `Score/Track/Note` 结构体、9 个 Synth / 6 个 Drum 枚举、全部范围与 ID 正则、`check_events` 的 9 条规则（含 128 复音扫描）、`seconds` 换算、`migrate` v1/v2、规范 JSON（`encode`）与 `score_hash` | serde | 用 Python 生成 200 组合法/非法样例做对拍：错误**消息文本**一致；`score_sha256` 一致 |
| **P1** MIDI | `parse_midi`（format 0/1、running status、VLQ、meta、鼓映射）、`score_from_midi`（截断、复音削减）、`encode_midi_report`（conductor + 通道分配） | P0 | 往返测试：Python 导出的 `.mid` 用 Rust 解析→v3→再导出，逐字节比对（同一 ppq）；warning 文案一致 |
| **P2** 存储与版本 | SQLite schema、`BEGIN IMMEDIATE`、`edit` 的幂等/冲突算法、`enqueue/cancel/retry/recover`、events、artifact 哈希 | P0 | 并发 8 线程同时 edit 同一基线：恰好 1 成功、7 得 `VERSION_CONFLICT`；同 `command_id` 重放返回同一版本 |
| **P3** API + 任务 + 渲染 | axum 路由（错误映射表）、体积限制中间件、scheduler + worker、`offline` 合成/母带、`analyze_audio`、导出 ZIP | P2 | 同一 v3 乐谱在 Python 与 Rust 下：`integrated_lufs` 差 ≤0.5 LU、时长差 ≤0.05 s、ZIP 成员名与 manifest 字段一致 |
| **P4** 指导与调色板 | 5 个 JSON 装载与哈希、`contains`/`route_genre`/`matching_substyles`/`handbook`、`PROFILES`、`select_palette`、`production_plan` | P0 | 固定 `brief`+`preferences` 的 `production_plan` 除 `palette`/`selection_seed` 外逐字段相等；18000 字符上限行为一致 |
| **P5** 长曲工具 | `Span/Theme/Section/RhythmPlan/CompositionPlan`、`validate_patterns`、`compile_section`、`structural_report`、`rhythm.*` | P0 | `compile_section` 输出与 Python 深度相等（含 `lf_` ID、`(repeat*len + note.start) * time_scale` 但 `update.start` 不缩放的展开公式） |
| **P6** 网关与 Agent 循环 | 13 工具规格、`McRouter`（bypass/llm、tool loop）、HTTP 网关、MCP stdio、`daemon` CLI、`--dsh-stdio` 桥 | P3 | 与现有 `tools.mjs`/`mcp.mjs` 的 golden 请求逐条比对；`/health`、`/v1/tools` 形状一致；MCP 帧 JSON 等价 |
| **P7** 桌面接线 | 保持 HTTP + Agent 网关协议不变，Electron 只换 `host` 可执行文件 | P3/P6 | 现有 TS UI 不改一行即可连 Rust 主机；13 项 E2E 场景重跑 |
| **P8** 可选：音频识别 | `audio_import` 任务先转发给 Python 侧转录服务；后续再决定是否 Rust 重写 | P3 | 任务状态机与版本/资产绑定行为一致 |

**不建议**在 P0 之前重写 UI。桌面 UI 的价值在于“手势→整轨→版本”的语义，与后端语言无关；先锁定后端契约（HTTP 形状 + 错误文案 + `score_sha256`）收益最大。

### 11.2 推荐 crate 与选型理由

| 需求 | 推荐 crate | 理由 / 注意 |
| --- | --- | --- |
| 序列化 / 校验 | `serde` + `serde_json` | `#[serde(deny_unknown_fields)]` 对应 `extra="forbid"`；**不要开 `preserve_order`**（默认 `Map` 是 `BTreeMap`，天然键排序，正好对应 `sort_keys=True`） |
| JSON Schema | `schemars` | 生成 `music_score_schema` 的 `schema`/`track_schema`/`preferences_schema`；字段名与限制需与 pydantic 输出对齐（`maximum`/`minimum`/`maxLength`/`pattern`） |
| 错误类型 | `thiserror`（库）+ `anyhow`（二进制） | 错误消息必须与第 4.3 / 附录 B 逐字一致，建议用 `&'static str` 常量集中管理 |
| SQLite | `rusqlite`（`bundled` feature） | 与 CPython `sqlite3` 同为 SQLite C 库；`bundled` 避免依赖系统版本。`BEGIN IMMEDIATE` 用 `Connection::transaction_with_behavior(TransactionBehavior::Immediate)` |
| HTTP 服务 | `axum` + `tokio` + `tower` | 路由/中间件模型与 FastAPI 接近；`tower_http::limit::RequestBodyLimitLayer` 做 16/32/256 MiB 分级（需按路径区分，或在 handler 内计数） |
| HTTP 客户端 | `reqwest`（`rustls-tls`、`json`） | 用于 LLM 调用与内部 ASGI 等价调用；Rust 版可直接函数调用，无需 httpx 自环 |
| 并发/取消 | `tokio` + `tokio_util::sync::CancellationToken` | 替代 `stop_event`；任务取消用 `select!` 而不是轮询 job 表（但为行为一致可保留轮询） |
| MIDI 解析 | `midly`（`alloc`） | 支持 format 0/1/2、running status、VLQ；**写出建议手写**（约 100 行）：本项目的 conductor/通道分配/取整规则是定制的，且要逐字节可控 |
| WAV 写 | `hound` | `WavSpec { sample_format: Int, bits_per_sample: 24 }` 对应 `PCM_24` |
| MP3 解码 | `symphonia`（`mp3` feature） | 读采样库 MP3 与源音频；注意 `symphonia` 输出 f32 planar，需交错 |
| 重采样 | 自写线性插值（默认）或 `rubato` | 源码用 `np.interp` 线性插值 + 变速比 `rate/RATE*ratio`，自写更易对齐 |
| 响度与 MP3 编码 | **FFmpeg sidecar**（`std::process::Command`） | `loudnorm` 双通道测量与 `libmp3lame -b:a 192k` 无法用纯 Rust 逐字节复刻；保留 sidecar 才能对齐 `analysis.json`。备选：`ebur128` 只做测量，编码仍用 sidecar |
| 采样率/声道 | 固定 32000 Hz / 2 ch | 源码硬编码 `RATE = 32000`，不要做设备采样率协商 |
| 随机 | `rand` + `rand_pcg::Pcg64` | 若要复现 `numpy.random.default_rng(seed)`：PCG64 + `next_double = (next_u64 >> 11) as f64 * (1.0/9007199254740992.0)`，再 `a + (b-a)*u`；否则只需确定性，不必逐位复刻 |
| 哈希 | `sha2` + `hex` | `score_sha256`、artifact 校验、`lf_` 前缀（`sha256("section\|track")` 前 20 hex） |
| 文本匹配 | `regex` + `unicode-normalization` | `contains()` 的 NFKC + 小写 + 词边界 + 否定词前视；Python `casefold()` ≠ `to_lowercase()`（ß→ss 等），需要 `caseless` 或自行折叠 |
| 文件锁 | `fs2` 或 `fd-lock`，或 `windows-sys` 直接 `LockFileEx` | 必须“锁 1 字节、非阻塞、锁文件不删除”；`fs2::FileExt::try_lock_exclusive` 在 Windows 是整文件锁，语义略有差异（本项目只锁 1 字节，实际等价） |
| 进程守护 | `windows-sys`（Job Objects）或**取消进程隔离** | 若渲染在 tokio 任务内完成（推荐），不需要 Job Object；仍要保留 `runs/<job>/<attempt>` 目录与临时 WAV 清理语义 |
| CLI | `clap`（derive） | `--data`、`--dsh-stdio`、`--http-port`、`--token`、`--mode`、`--llm-*` |
| 日志 | `tracing` + `tracing-subscriber` | uvicorn 侧是 `log_level=warning`、`access_log=False`；日志不得含乐谱正文/令牌 |
| ID | `uuid`（`v4`） | 32 位小写 hex，无连字符：`Uuid::new_v4().simple().to_string()` |
| 时间 | `std::time::SystemTime`（秒 f64） | DB 里是 `time.time()` 浮点秒；`recent[].time` 在 IPC 层是数值 |
| 资源打包 | 直接随二进制放 `resources/` 或 `include_dir` | 指导库需要**可被用户/打包器替换**并重新计算 sha256，建议外置目录而非编译进二进制 |

### 11.3 语义陷阱清单（按“最容易写错”排序）

1. **Python `round()` 是银行家舍入**（half-to-even）：`round(0.5)==0`、`round(2.5)==2`、`round(1.5)==2`。出现在 `_encoded_velocity`（`int(round(v*127))`）、MIDI tick（`int(round(start*factor*ppq))`）、`bars_for` 的 48 格量化（`round(x*48)/48`）、`gain_db` 的 `round(...,2)`。Rust `f64::round()` 是 half-away-from-zero，**必须自写 `round_half_even`**。
2. **JS `Math.round` 是 half-up**（向 +∞）：UI 的 `snap()` 与 `pitchLabel` 的 `cents` 都依赖它；Rust 侧若同时服务 UI 与后端，要区分两套舍入。
3. **浮点输出格式**：Python `json.dumps` 用 `repr(float)`（最短往返 + `1e-07` 两位指数、`1e+16` 带 `+`）；`serde_json` 的 ryu 输出 `1e-7`、`1e16`、`1.0`。这会让 `score_sha256` 在含小数的乐谱上**不一致**。解决：自定义 `serde_json` 的 `Formatter`，或对哈希输入先做“转成定点字符串”的规范化（并记录版本）。
4. **`sorted(boundaries)` 的元组序**：`(time, delta)`，`delta=-1` 在 `+1` 之前 ⇒ 同 tick 先减后加。用 `sort_unstable_by(|a,b| (a.0,a.1).partial_cmp(...))` 并保证 `-1` 优先；不要按“先加后减”。
5. **稳定排序**：Python `sorted` 稳定。MIDI 编码里 `events.sort()`（`(tick, kind, pitch, velocity)`）与导入 `rows.sort(key=(start_tick,pitch))` 依赖稳定性；Rust 用 `sort_by`（稳定），不要 `sort_unstable_by`。
6. **`int(x)` 向零截断** vs `x as i64`（同样向零）——但 `math.floor` 是向 -∞。`bars_for` 用 `math.floor`，负数 tick 会不同；`_drum_map` 用 `floor(pitch+0.5)` 而不是 `round`。
7. **`duration` 是 `gt=0` 而非 `ge=0`**：`0` 时长必须被拒；UI 侧最小 0.05，但导入路径会生成 0.001 的补丁值。
8. **`start + duration > score.duration + 1e-7`** 的容差是 `1e-7`，而段落编译用 `1e-6`，`bars_for` 用 `48` 格量化，`analyze_audio` 用 `±1` 秒，`check_target` 用 `0.05` 秒。这些容差不能统一。
9. **复音判定用全曲**，`_trim_polyphony` 保留先开始者；两者边界都“先释放后占用”。
10. **`MAX_TRACKS=32` 在 MIDI 里意味着 33 个 MTrk**（conductor + 32），但非 conductor 块也限 32；两条检查都要。
11. **`score_from_midi` 的 `origin` 是 `"legacy"`**，不是 `audio_transcription`；而 `create_audio_import` 的初始乐谱是 `absolute` + `duration=1`。别“修正”这两个看似不一致的行为。
12. **`compile_section` 的缩放边界**：`(repeat * pattern.length + note.start) * time_scale` 缩放，而外层 `update.start` **不**缩放。写错括号位置是最常见的移植错误。
13. **段落清除用半开区间 `[start, end)`**；边界上的音符留在原段。
14. **`handbook` 的 18000 上限按字符数**（`len(json.dumps(...))`），不是字节数；中文 JSON 的 `ensure_ascii=False` 影响很大。
15. **`contains()` 的否定词只回看 16 字符**，且要求紧邻结尾（`\s*$`），不是全文搜索。
16. **`random.choices` 的加权无放回**：先算权重再抽样再 remove；不是“按权重排序取前 N”。
17. **`exports` 的匹配包含 `Score` 对象相等**（逐字段、浮点精确相等）；Rust 侧 `Score: PartialEq` 即可，但注意 `-0.0 == 0.0` 与 `NaN` 不存在（已被校验拒绝）。
18. **SSE 帧格式**：`id: <seq>\ndata: <json>\n\n`，心跳是 `: heartbeat\n\n`；少一个换行客户端就解析错。
19. **错误响应有两种形状**：自定义处理器 `{"error": ...}`，FastAPI 默认 `{"detail": ...}`。Rust 侧要么保留两条路径，要么统一并提供兼容字段。
20. **资料库锁**：锁文件内容 `b"0"`、锁 1 字节、永不删除；删除锁文件会让两个进程各自锁到新文件，锁失效。
21. **`host.lock` 被占用时的错误码是 `library_busy`**（字符串），插件按它重试 8 次；其他 `startup_failed` 不重试。
22. **`music_put_track` 不延长 `duration`**：新轨长度超出 `score.duration` 会被 `Score` 校验拒绝（音符越界），文档要求先用 `music_save_score` 改长度。
23. **`music_render` 的幂等键带前缀** `"dsh-render:"`；直接 `POST /v1/jobs` 缺 `Idempotency-Key` 时会用随机 uid ⇒ 每次都是新任务。
24. **`/v1/jobs/{id}/retry` 只允许 `render` 与 `audio_import`**；历史 `agent` 任务不能重试但可导出（`export_source` 仍认 `agent`）。
25. **渲染的 CPU 与内存**：32 轨 × 50000 音符 × 32000 Hz 立体声 f32 会分配 `(seconds+0.15)*32000*2*4` 字节（600 秒 ≈ 154 MB），且每个音符单独分配数组。Rust 侧应改为增量混音（直接在输出 buffer 上叠加），但保持“每音符独立包络”的听感。

### 11.4 对拍测试建议

| 测试 | 方法 |
| --- | --- |
| 校验器 | 用 Python 生成 `(score_json, ok, error_message)` 三元组语料（覆盖 9 条规则），Rust 断言完全一致 |
| 规范 JSON | 固定 50 个含小数/中文/负数/科学计数法的乐谱，比对 `encode()` 字符串与 `score_sha256` |
| MIDI | 用 Python 生成 20 个 `.mid`（含 running status、多 tempo、鼓通道、重叠音符），Rust 解析结果逐字段比对；再比对导出字节 |
| 版本/冲突 | 用 Python 脚本并发调用 `/commands`，Rust 重跑，断言状态码与错误码分布一致 |
| 段落编译 | 固定 `plan` + `patterns` + `draft`，比对 `compile_section` 的完整 JSON（含 `lf_` ID） |
| 结构报告 | 固定乐谱与 `plan`，比对 `issues`/`warnings` 的顺序与 `local_start` 四舍五入 |
| 渲染 | 比对 `analysis.json` 的 `duration_seconds`、`sample_rate`、`channels`、`peak`、`rms`、`integrated_lufs`、`true_peak_dbtp`、`issues`、`normalization.mode`、`sample_instruments` |
| 网关 | 用 `tools.mjs` 生成 13 个工具的 schema 快照，Rust 输出逐字段比对；`/health`、`/v1/tools`、`/v1/status` 形状比对 |
| MCP | 用 `mcp.mjs` 作为参考客户端/服务端，`initialize`/`tools/list`/`tools/call` 的 JSON-RPC 响应等价（`isError` 语义） |

---

## 附录 A：全局数值常量总表

| 常量 | 值 | 出处 |
| --- | --- | --- |
| 曲目最长 | 600 秒 | `score.py:58` |
| 曲目拍数上限 | 2400 | `Note.start`/`duration`、`Score.duration`、`Span`、`PatternTransform.start` |
| 声部上限 | 32 | `Score.tracks`、`CompositionPlan.tracks`、`Section.track_ids`、MIDI `MAX_TRACKS` |
| 单轨音符上限 | 50000 | `Track.events` |
| 全曲音符上限 | 50000 | `check_events`、`compile_section`、MIDI `MAX_NOTES` |
| 同时发声上限 | 128 | `check_events`、`_trim_polyphony` |
| BPM 范围 | 30..240，默认 120 | `Score.bpm`、`CompositionPlan.bpm`、`_clamp_bpm` |
| 默认曲长 | 16 拍 | `Score.duration` |
| seed 范围 | 0..2^31-1，默认 1 | `Score.seed` |
| source_offset 上限 | 86400 秒 | `Score.source_offset_seconds` |
| 标题长度 | 200（乐谱）/ 100（声部名）/ 100（命令 ID）/ 300（细分文本）/ 2000（explanation） | 各字段 |
| 主题/材料长度 | 0..32 拍 | `Theme.length`、`Pattern.length`、`RepeatNotes.length` |
| 材料音符数 | 1..256（Pattern）/ 1..128（WriteNotes/RepeatNotes 单批） | `composition.py` |
| 每段更新操作数 | 0..512 | `SectionDraft.updates` |
| 段落数 | 1..64；主题 ≤16；每段轨 ≤32；休止 ≤16 | `CompositionPlan` |
| 段边界容差 | 1e-6 | `consistent`、`compile_section` |
| 音符越界容差 | 1e-7（Score）/ 1e-6（Pattern/段落） | `score.py`、`composition.py` |
| 目标时长容差 | 0.05 秒 | `check_target`、`structural_report` |
| 长空白阈值 | `min(8.0, max(2.0, 时长秒*0.4))` 秒 | `structural_report` |
| 乐句变化阈值 | Jaccard < 0.25 | `rhythm_summary` |
| 节奏量化格 | 48 / 拍 | `bars_for` |
| 工作片段预算 | `min(64, bpm*64/60, 128/tracks)` 拍 | `work_capacity` |
| 指导手册上限 | 18000 字符 | `handbook` |
| 指导库版本 | `2026.09.25.1` | `guidance.VERSION` |
| 音色目录版本 | `2026.11.22.corpus.1` | `resources/timbres/catalog.json` |
| 调色板上限 | 56 个候选 | `select_palette` |
| 点名音色优先数 | 12 | `select_palette` |
| MIDI 文件上限 | 8 MiB | `midi_imports.MAX_MIDI_BYTES` |
| 音频上传上限 | 256 MiB | `MAX_AUDIO_BYTES` |
| 乐谱上传上限 | 32 MiB（zip）/ 16 MiB（score.json） | `MAX_SCORE_UPLOAD`、`MAX_SCORE_BYTES` |
| 默认请求体上限 | 16 MiB | `api.authenticate` |
| 网关请求体上限 | 24 MiB（HTTP）/ 16 MiB（行协议） | `http-gateway.MAX_BODY`、`dsh_bridge.MAX_LINE` |
| 任务列表上限 | 200 | `store.jobs` |
| 事件批次上限 | 500 | `store.events` |
| 调度轮询 | 0.15 秒（调度）/ 0.1 秒（取消检查） | `scheduler` |
| 渲染采样率 | 32000 Hz，立体声 | `offline.RATE` |
| 响度目标 | -16 LUFS / -2 dBTP / LRA 11（导出）；测量用 TP=-1 | `offline`、`analysis` |
| MP3 码率 | 192 kbps | `analysis.export_preview`、`offline._export_mastered` |
| 峰值回退上限 | 0.8 | `PEAK_FALLBACK_CEILING` |
| 采样淡入/淡出 | 3 ms / 15 ms（鼓）或 70 ms（有音高） | `sampler.sample_voice` |
| 采样循环交叉淡化 | 25 ms | `sampler.sample_voice` |
| 采样静音阈值 | peak > 0.0001 | `select_sample`、`_decode` |
| LLM 超时 | 120 秒 | `router.LLM_TIMEOUT` |
| LLM 最大轮数 | 10 | `router.route(maxSteps=10)` |
| 路由器日志上限 | 50 | `MAX_RECENT` |
| 面板轮询 | 5 秒 | `AgentGateway.tsx` |
| 主机启动超时 | 60 秒 / 关闭 15 秒 | `bridge-client` |
| library_busy 重试 | 8 次 × 500 ms | `bridge-client` |
| 琴键宽度 | 78 px | `piano-roll-model` |
| 卷帘高度 | 566 px（网格底 510、力度区 56） | 同上 |
| 新音符音域 | A0(21)..C8(108) | 同上 |
| 手势最小音符 | 0.05 拍 / 力度 ≥0.02 / 4 位小数 | `clampNote` |
| 命中容差 | ±2 px，边缘 6 px | `hitTestDetailed` |

## 附录 B：错误消息与错误码总表

### B.1 乐谱与迁移（`score.py`）

```text
曲目最长 600 秒
采样音色类型与鼓轨/有音高轨不匹配
重复声部 ID
重复音符 ID 或音符超出曲目范围
鼓事件必须指定鼓类别，有音高声部不能包含鼓事件
鼓采样类别必须与轨内全部鼓事件一致，请先按鼓类别拆分声部
最多 50000 个音符
同时发声最多 128 个音符
只支持乐谱 v1/v2/v3
旧乐谱 PPQ 必须为 960
变速/变拍迁移尚未支持，原文件未改动
音色不存在或未安装：{ident}
```

### B.2 蓝图与编译（`composition.py`）

```text
范围结束必须晚于开始
蓝图与目标时长不一致：{self.duration_beats:g}拍、BPM {self.bpm:g} 等于 {self.duration_beats * 60 / self.bpm:g} 秒；要求 {seconds:g} 秒
蓝图只定义空音轨，音符在材料与段落阶段编写
节奏骨架引用未知音轨
主题 ID 重复或引用未知音轨
重复段落 ID：{section.id}
段落 {section.id} 从 {section.start:g} 拍开始，应接在 {position:g} 拍，边界必须连续
段落引用未知音轨或主题
段落主题必须属于本段指定声部
段落声部重复
计划休止必须使用段落内相对拍数
最后段落结束于 {position:g} 拍，必须等于总长 {self.duration_beats:g} 拍；请修正或补齐段落
材料音符越界
材料必须与蓝图主题一一对应；要求 ID {sorted(themes)}，实际 {[p.id for p in patterns]}
材料声部和长度必须与蓝图一致
未知段落
段落时基与蓝图不一致
音符试图修改段落以外声部
段落音符越界：结束于相对 {note['start'] + note['duration']:g} 拍，允许上限 {section.end - section.start:g} 拍
只能使用本段蓝图引用的已保存材料
材料展开越过段落边界：相对终点 {update.start + pattern.length * update.time_scale * update.repeats:g} 拍，本次允许上限 {section.end - section.start:g} 拍；请减少repeats、time_scale或起点start
```

结构报告 issue code：`duration_mismatch`、`missing_track`、`unplanned_silence`、`no_audible_notes`；warning code：`identical_section`。文案见 2.4.7。

### B.3 指导与制作（`guidance.py` / `production.py`）

```text
编曲指导库缺失或损坏，请重新安装完整应用包
编曲指导超过上下文预算，请精简已选择模块
未知编曲指导模式
未知风格方向，请重新选择
风格方向与主要曲风不一致，请重新选择
```

### B.4 API / 存储

```text
认证失败                                  (401)
请求超过大小限制                          (413)
记录或文件不存在                          (404)
版本不属于当前项目                        (404/KeyError)
基线版本不存在                            (404/KeyError)
相同命令编号不能用于不同编辑              (409 VERSION_CONFLICT)
版本冲突：项目已经改变，请刷新后保留或合并修改 (409 VERSION_CONFLICT)
幂等键已用于另一个请求                    (409 VERSION_CONFLICT)
只有失败、已取消或中断任务可以重试        (409)
此历史任务的工具已移除，已有作品仍可编辑  (422)
曲目名称不能为空                          (422)
乐谱或请求校验失败                        (422，ValidationError 统一替换)
此版本没有可用的试听音频，请先生成试听；如需导出 LLM 候选，请使用任务中的“导出候选作品” (422)
音频来源必须是受控上传资产                (422)
未知乐谱整理模式                          (422)
高音保护选项必须为布尔值                  (422)
请选择文件上传，不接受本地路径或任意请求  (422)
仅接受一个文件和已声明的识别选项，字段不能重复 (422)
上传表单无效或包含过多文件/字段            (422)
请上传已规范化的 MP3 文件                 (422)
文件为空或不是 MP3；请选择普通音频后重新导入 (422)
识别长度需为 10 至 600 的整数秒           (422)
识别引擎只能为 auto、piano 或 dsp         (422)
乐谱整理模式只能为 melody 或 polyphony    (422)
请选择本应用乐谱 JSON 或作品 ZIP          (422)
乐谱 JSON 无效，请选择本应用支持的 v1/v2/v3 乐谱 (422)
作品包含不安全或重复成员                  (422)
作品包必须仅包含一个根目录 score.json     (422)
作品包成员过大或被加密                    (422)
作品包压缩比异常                          (422)
作品 ZIP 已损坏或使用了不支持的压缩格式   (422)
上传请求超过大小限制 / 音频超过 256 MiB 上限 / 乐谱上传超过 32 MiB 上限 / 乐谱 JSON 超过 16 MiB 上限 / MIDI 文件超过 8 MiB 上限 (413)
数据库来自更新版本，请升级应用            (启动期 RuntimeError)
资料库正在使用中                          (LockBusyError → library_busy)
```

`Conflict` 一律映射为 `{"error": <message>, "code": "VERSION_CONFLICT"}`。

### B.5 渲染与调度

```text
没有可听音符：请添加音符或检查静音、独奏与音量
最终 MP3 工程检查未通过：{issues}
音频为空或超过分析上限（30 分钟、8 声道）
音频含非有限数值
采样文件校验失败，请修复音色库
采样无法解码
音色没有可用的非静音采样
音高必须为 0..127 的有限实数
采样文件缺失或路径无效，请修复音色库
执行进程异常退出（{exitcode}）
监督器异常：{type}
临时文件清理失败，请在诊断中处理后重试：{types}
缺少执行结果
未知工具类型
识别源资产不属于当前任务
原音文件哈希已变化，拒绝识别
```

FFmpeg 相关：`FFmpeg 未返回响度结果`、`最终 MP3 工程检查未通过：...`。

### B.6 MIDI

```text
MIDI 数据必须是 bytes
不是标准 MIDI 文件：缺少 MThd 头
MIDI 数据截断：文件头不完整
MIDI 头长度非法
MIDI 数据截断：头声明长度超出文件
不支持 SMF format 2
不支持的 SMF format {fmt}
不支持 SMPTE 时间码
MIDI PPQ 必须大于 0
MIDI 轨道数非法
MIDI 轨道超过 32 条
MIDI 数据截断：轨道头不完整
MIDI 数据结构非法：缺少 MTrk 轨道块
MIDI 数据截断：轨道声明长度超出文件
MIDI 数据截断：轨道块少于头部声明
MIDI 音符超过 50000 个
MIDI 轨道事件缺少状态字节（running status 无效）
MIDI 轨道截断：delta 时间后缺少事件
MIDI 轨道截断：缺少 meta 事件类型
MIDI 轨道截断：meta 事件长度超出轨道
MIDI 轨道截断：sysex 事件长度超出轨道
MIDI 轨道事件数据字节非法或截断
MIDI 轨道截断：通道事件数据不完整
不支持的 MIDI 状态字节 0x{status:02X}
parsed 必须是 parse_midi 返回的字典
MIDI 变长整数不完整 / MIDI 变长整数超过 4 字节
MIDI 变长整数超出范围
PPQ 必须为 1..32767 的整数
最多 32 轨
最多 50000 个音符
请选择标准 MIDI 文件（.mid / .midi）
```

warning：`轨道 {i} 缺少 End of Track 事件`、`轨道 {i} 在 End of Track 后仍有 {n} 字节数据`、`轨道 {i} 的 tempo 事件长度异常，已忽略`、`轨道 {i} 的拍号事件长度异常，已忽略`、`头部声明 {n} 轨，实际 {m} 轨，多余轨道已忽略`、`SMF format 0 通常只包含 1 条轨道`、`检测到多个 tempo/速度事件，仅使用第一个（不做 tempo map 换算）`、`检测到多个拍号事件，仅使用第一个`、`轨 {id} 的音符 {nid} 音高 {p} 不是半音，已取整为 {r}`。

### B.7 网关 / 路由器 / MCP / 桥

```text
mode 只能是 bypass 或 llm
大模型 endpoint 必须是字符串 / 只支持 http 或 https
大模型 model 必须是字符串
大模型 apiKey 必须是字符串
未知工具: {name}
params 必须是普通对象
工具 {name} 执行失败: {error}            (code=TOOL_ERROR)
路由器处于 bypass 模式，未启用大模型路由  (code=BYPASS)
尚未配置大模型 endpoint 与 model          (code=LLM_NOT_CONFIGURED)
route 需要非空的 instruction
maxSteps 必须为正整数
工具参数不是合法 JSON / 工具参数必须是 JSON 对象
大模型返回缺少 choices[0].message
路由超过最大工具轮数（{n}）               (code=MAX_STEPS)
大模型请求超时（120 秒）/ 大模型请求已取消 / 大模型请求失败: {msg}
大模型接口返回 HTTP {status}：{detail}
大模型接口返回的不是 JSON / 返回格式不正确
网关令牌无效
请求过大
网关处理失败
不支持的工具；不能执行脚本、任意 API 或模型请求
params 必须为对象
请求仅接受 id、method、params
请求编号必须为正整数
请求超过 16 MiB 字符限制
记录 ID 必须为主机返回的 32 位十六进制编号
工具或乐谱校验失败，请检查字段与记录编号
产物 SHA-256 不匹配，不能交付已变化的文件
创作要求最长 12000 字符
音色查询需要文本、非负 offset、1..50 的 limit 与布尔 is_drum
request_id 需为 1..100 字符；重发同一请求必须沿用编号
HTTP {status}: {detail}
请求校验失败，请按 music_score_schema 检查字段
未授权：需要 Authorization: Bearer <token>
仅支持 GET /health | GET /v1/tools | POST /v1/tools/<name> | POST /v1/route | GET /v1/status | POST /v1/mode | POST /v1/llm
未知接口 / 未知工具: {name} / 工具名编码不正确
请求体不是合法 JSON / 请求体必须是 JSON 对象 / 请求体超过 24 MiB 上限
缺少 instruction
llm {key} 必须是字符串
dsh 只能使用独立资料库，不能写入桌面资料库或旧工作区
音乐资料库正由另一个 dsh 进程使用；请正常关闭该音乐会话，或为另一个 profile 配置独立 dataDirectory。无需删除 host.lock。
音乐主机无法初始化资料库，请检查 dataDirectory 配置及目录写权限
同一资料库已由另一工作区的音乐主机占用，请使用独立 dataDirectory
dsh 必须使用独立资料库，不能占用桌面应用的 library
音乐主机启动超时，请检查完整桌面包
音乐主机协议不匹配，请更新完整桌面包
音乐工具响应超时，结果未知；请先查询项目/任务，不要盲目重发编辑
乐谱请求超过 16 MiB 字符限制，请按轨编辑
音乐主机返回超过协议限制
独立音乐主机未正常退出
音乐插件已关闭，请重新加载插件
```

## 附录 C：源文件清单（本次通读）

| 文件 | 行数 | 本文件章节 |
| --- | --- | --- |
| `packages/music-core/src/music_core/score.py` | 166 | 1 |
| `packages/music-core/src/music_core/composition.py` | 364 | 2.4 |
| `packages/music-core/src/music_core/rhythm.py` | 115 | 2.3 |
| `packages/music-core/src/music_core/midi.py` | 559 | 7 |
| `packages/music-core/src/music_core/timbres.py` | 71 | 2.2 / 6.3 |
| `packages/music-runtime/src/music_runtime/offline.py` | 164 | 6.2–6.4 |
| `packages/music-runtime/src/music_runtime/sampler.py` | 76 | 6.3 |
| `packages/music-runtime/src/music_runtime/process_guard.py` | 84 | 6.8 |
| `packages/legacy-workbench/src/music_workbench/analysis.py` | 92 | 6.5 |
| `packages/legacy-workbench/src/music_workbench/storage.py` | 92 | 5.6 |
| `apps/host/src/music_agent/api.py` | 308 | 4 |
| `apps/host/src/music_agent/store.py` | 464 | 4.5 / 5 |
| `apps/host/src/music_agent/production.py` | 163 | 3.7 |
| `apps/host/src/music_agent/palette.py` | 265 | 2.2 |
| `apps/host/src/music_agent/guidance.py` | 143 | 3 |
| `apps/host/src/music_agent/midi_imports.py` | 77 | 7.7 |
| `apps/host/src/music_agent/exports.py` | 61 | 4.8 |
| `apps/host/src/music_agent/scheduler.py` | 107 | 6.6 |
| `apps/host/src/music_agent/worker.py` | 56 | 6.1 |
| `apps/host/src/music_agent/agent_gateway.py` | 87 | 9.3 |
| `apps/host/src/music_agent/dsh_bridge.py` | 272 | 8.3 / 9.4 |
| `apps/host/src/music_agent/__main__.py` | 101 | 4.1 / 5.6 |
| `apps/host/src/music_agent/audio_imports.py` | 207 | 4.4 |
| `apps/host/src/music_agent/transcription_edit.py` | 142 | 4.4 |
| `apps/desktop/src/types.ts` | 241 | 10.1 / 9.2 |
| `apps/desktop/src/piano-roll-model.ts` | 463 | 10.2–10.5 |
| `apps/desktop/src/PianoRoll.tsx` | 1577 | 10.6 |
| `apps/desktop/src/App.tsx` | 1962 | 10.6 |
| `apps/desktop/src/AgentGateway.tsx` | 379 | 9.1 |
| `apps/desktop/src/audition-model.ts` | 12 | 10.7 |
| `apps/desktop/src/score-audition.ts` | 290 | 10.7 |
| `plugins/dsh-music-composer/tools.mjs` | 174 | 8.2 |
| `plugins/dsh-music-composer/router.mjs` | 372 | 8.4 |
| `plugins/dsh-music-composer/http-gateway.mjs` | 287 | 8.5 |
| `plugins/dsh-music-composer/mcp.mjs` | 115 | 8.6 |
| `plugins/dsh-music-composer/daemon.mjs` | 262 | 8.7 |
| `plugins/dsh-music-composer/bridge-client.mjs` | 356 | 9.5 |
| `plugins/dsh-music-composer/index.mjs` | 67 | 8.8 |
| `plugins/dsh-music-composer/skills/music-composer/SKILL.md` | 22 | 8.9 |
| `docs/plugin-gateway.md` | 103 | 0 / 4 / 7.8 / 8 |
| `docs/composition-guidance.md` | 34 | 3.8 |
| `docs/streaming-arrangement.md` | 43 | 0（已删除模块） |
| `docs/standalone-agent-plan.md` | 329 | 0 / 4 / 6 |
| `docs/decisions/0001-offline-renderer.md` | 13 | 6.7 |
| `resources/composition/{sources,modules,styles,substyles,examples}.json` | 245/290/1157/… | 2.5 / 3 |
| `resources/music-knowledge/01-modes.md` 等 12 篇 | — | 2.5 |
| `resources/timbres/catalog.json`（1.37 MB，40051 行） | — | 2.2 / 6.3 |

口述核对说明：`composition.py` 的 `read` 统计为 364 行（含末尾换行），`Get-Content` 计 363 行，差异来自末尾换行符；以内容为准。

---

**文档结束。** 本规格描述的是 `D:\Music Composer Ⅱ` 当前源码的真实行为，包括其中若干“看起来不一致但被测试固化”的细节（如 `score_from_midi` 的 `origin="legacy"`、`compile_section` 里 `update.start` 不随 `time_scale` 缩放、FastAPI 两种错误形状 `error`/`detail`）。Rust 移植时若有意改变这些行为，应先更新本文件并补对拍测试，而不是在实现里静默“优化”。


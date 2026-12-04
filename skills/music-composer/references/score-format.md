# v3 乐谱格式要点

本文件是 music_score_schema 的速查补充：字段、枚举和上限以工具实际返回的 JSON Schema 为准，本文件解释容易写错的语义。依据 Music Composer III 主机 `mc-core`（schema_version=3，与 Music Composer Ⅱ 的 v3 契约一致）。

## 时间与单位

- `timebase: "musical"`（默认）：乐谱与音符的 `start`、`duration` 都以四分音符拍计；实际秒数 = 拍数 × 60 / bpm。4/4 一小节 4 拍。
- `timebase: "absolute"`：`start`、`duration` 以秒计，`bpm` 只作参考，不改变时间换算。
- `bpm` 取 30..240；`duration` 为全曲长度（同一时间单位，>0）；每个音符 `start + duration` 不得超过全曲 `duration`。
- 全曲最长 600 秒（`duration × 60 / bpm` 或 `duration`）。拍数上限 2400 只是字段边界，真正限制是 600 秒。
- 时间可以不是整数：`start: 2.5`、`duration: 0.375` 合法，便于不规则乐句、弱起和自由节奏。

## 音高、力度与声像

- `pitch`：MIDI 音号 0..127，浮点合法。内置合成器按连续频率发声，所以 84.5 这类微分音可以实际发声；导入工程时取整。鼓轨的 `pitch` 为 GM 打击乐键位（见下）。
- `velocity`、声部 `gain`：0..1；`pan`：-1..1（负左、正右）。省略时用 Schema 默认值。
- `seed`：0..2^31-1，只作记录，不影响音符。

## ID 与声部

- 声部 `id` 与音符 `id` 都取 `[a-zA-Z0-9_-]`、1..100 字符；全部声部 ID 唯一，**全部音符 ID 在全曲唯一**（跨声部也不得重复）。
- 声部字段：`id`、`name`（≤100）、`synth`、`instrument_id`、`is_drum`、`gain`、`pan`、`mute`、`solo`、`events`。
- `synth` 取内置合成器枚举（sine / tri / beep / fm / pulse / saw / noise / hollow / pretty_bell），只作离线渲染参考；给了 `instrument_id` 时以音色为准。
- `instrument_id` 必须来自 music_timbres 返回的目录（piano / epiano / organ / musicbox / strings / pad / bass / synthbass / lead / square / flute / guitar / pluck / drums / drums808）；不存在或未安装的音色会被拒绝。`instrument_id` 与 `synth` 至少给出一个。

## 鼓轨规则

- 鼓轨 `is_drum: true`，`instrument_id` 为 `drums`（标准鼓组）或 `drums808`（电子鼓）；轨内**每个音符都必须带 `drum` 类别**：kick / snare / hat / tom / cymbal / unknown_percussion。
- 鼓轨音符的 `pitch` 若为 35..81 的整数且与 `drum` 类别一致，就作为 GM 打击乐键位（36 底鼓、38 军鼓、42 闭镲、44 踩镲、46 开镲、41/43/45/47/48/50 嗵鼓、49 吊镲、51 叮叮镲、39 拍手、54 铃鼓、56 牛铃、70 沙锤）；省略或不一致时按类别取默认键位。
- 与 Ⅱ 的"一类鼓一轨"不同，Ⅲ 的鼓组是完整套鼓：同一鼓轨可以混用多个类别。
- 有音高轨 `is_drum: false`，**不得**包含 `drum` 字段。

## 曲目级字段

`title`（≤200）、`timebase`、`bpm`、`duration`、`seed`、`source_offset_seconds`、`origin`（composition / audio_transcription / legacy）、`review_status`、`tracks`。

## 资源上限

- 最多 32 个声部、50000 个音符、同时发声最多 128 个音符、全曲最长 600 秒。
- Schema 为严格模式：多出的字段会被拒绝。只提交乐谱 JSON，不提交脚本、命令、外部采样路径或其他可执行内容。

## 偏好枚举

music_guide 的 `preferences.genre` 只接受 auto / edm / hiphop / pop / rock / jazz / orchestral / ambient / folk / latin / game；其余风格写 `brief` 或 `substyle` 的自由文本。music_compose 的 `style` 另接受 metal / rnb / trap / house / dnb / blues / funk / reggae / epic / chiptune / classical / lullaby / gufeng / lofi / ballad / country / salsa。完整枚举以 music_score_schema 的 `preferences_schema` 为准。

## 渲染与交付

Ⅲ 的 `music_render` 用内置合成引擎离线渲染为 44.1 kHz 16 位立体声 WAV（不是 MP3）；`music_export` 返回 ZIP（乐谱 score.json、工程 project.json、WAV、变更与报告）。试听与导出都由用户主动触发，不自动播放。

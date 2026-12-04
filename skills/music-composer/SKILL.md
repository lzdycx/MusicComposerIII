---
name: music-composer
description: 使用 Music Composer III 的受控乐谱、内置音色与本地作曲引擎创作、编辑、润色音乐并交付 WAV。用户要求作曲、编曲、配器、润色或修改本框架作品时使用。
---

本技能补充写谱细节与可选方法。常驻提示词已给出工具入口、时间单位、保存与交付规则；这里只写它还缺的部分。

## 自主权与材料

用户明确要求是约束，其余音乐选择由你决定。反复、留白、不协和、不规则节奏、调式混合、微分音和开放结尾都可以是有意的材料。硬校验只判断数据与执行是否合法；和声器评分、音乐性提示与指南都不是验收标准。

旋律的乐句身份、呼吸、轮廓与动机发展见 references/composition.md；既有旋律保留、用户指定动机及伴奏和声材料按原意处理。

## 三种委托

- **独立作曲**：先想清楚风格 / 情绪 / 速度 / 调性 / 结构 / 编制，再用 `music_compose`（spec 可直接给 style、bpm、key、scale、bars、structure、layers、instruments）得到完整作品；随后用 `music_put_track` 逐轨精修（换乐器、改织体、重写旋律），不要把引擎输出当成终稿。
- **辅助润色**：读当前工程后，用 `music_polish` 的操作（humanize / vary_dynamics / add_drums / add_bass / add_pad / add_arp / add_counter / harmonize / extend_ending / mix_balance …）或 `music_harmonize` 做针对性改善；先预览 `changes`，不改用户未要求的轨道。
- **指定音轨编辑**：只改目标轨。用 `music_put_track` 提交该轨完整内容，或 `music_polish` 并把 `track_ids` 限定为目标轨；主机拒绝越界修改。工程较大时用 `music_projects(project_id, track_id=目标)` 只读这一轨。

也可以把整件事交给主机内置 Agent：`music_agent_run(mode, brief, project_id?, track_ids?)` 起任务，`music_agent_jobs(job_id)` 查进度与变更集，带 `action=accept|reject` 定稿或丢弃；`music_cancel_job` 取消长任务。

## 按需资料

music_status、music_score_schema、music_timbres、music_guide 都在需要时调用，已确认的信息不必重复读取。指南是条件性参考：例子只是示例。

## 写谱细节

- 单位与字段见 references/score-format.md；声部 ID 与每个音符 ID 全曲唯一。
- 音色用 music_timbres 返回的 instrument_id（15 种内置合成音色 + 2 套鼓组）；鼓轨 is_drum=true 且每个音符带 drum 类别，pitch 可直接指定 GM 打击乐键位（36 底鼓、38 军鼓、42 闭镲、46 开镲、49 吊镲 …）。
- 结构自由：短曲可一次写完；长曲分段，但不得用重复短循环冒充完整作品，段落之间可以改织体、配器、力度、音区或和声节奏。
- 和声可直接写，不必经过 music_harmonize。可选的钢琴伴奏预设见 references/harmony.md。
- 改既有作品先读当前乐谱，只改用户要求的范围，保留其余内容。

## 操作顺序建议

新作品 → 写声部 → 保存 → 渲染 → 查终态 → 导出。分段创作可逐轨保存；改局部音符时提交目标轨的完整内容（同 ID 整轨替换）。同一编辑重发沿用 command_id；同版本重渲染沿用 request_id。

## 参考文件

以下路径相对本技能基目录，按需读取，不必全部加载：

- references/score-format.md：v3 单位、字段、鼓与音色规则、资源上限。
- references/harmony.md：可选钢琴伴奏预设的规则、参数、限制与来源。
- references/composition.md：旋律身份与发展、结构、节奏、和声和配器的可选方法。
- references/recovery.md：错误、超时、冲突与状态处理。
- references/delivery.md：渲染、任务、导出、质量与听感字段。
- references/collaboration.md：多子智能体分层协作协议。

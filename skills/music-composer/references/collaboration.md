# 子智能体协作（分层）

当主控可以派发子智能体时，用下面的三层协议。所有层用同一组 `music_*` 工具、同一个资料库、同一套单位与 Schema。
普通模式不需要本文件。

## 主控：定计划

1. `music_status` 确认主机在跑；`music_projects` 取得 `project_id` 与当前 `current_version_id`（这就是本轮的基线）。
2. `music_guide` 取风格规则与引擎能力；决定编制（声部清单）、结构（段落与草稿尺）、调性 / 速度 / 拍号。
3. 要么 `music_compose(save=true, project_id=…, replace=true)` 铺一版基线，要么 `music_create_project` 建空工程后逐轨派发。
4. 把「一条音轨的完整写谱」按轨分派给叶子；声部多时先分给 2–3 个组长（旋律 / 和声伴奏 / 低音鼓组 / 色彩），由组长再拆到叶子。

派发时给下层的材料必须自包含（子智能体不继承对话）：

```
project_id, 目标 track_id, track 名称与角色, instrument_id, is_drum,
调性（key + scale）、BPM、拍号、总长（小节或秒）、和弦进行（罗马数字或具体和弦）、
段落与每段功能和力度、节奏密度与音区约束、必须回避的音区/手法、
已有内容摘要（其它轨在做什么）、本轮 base_version_id（仅供读取参考）
```

## 组长：拆到单轨

组长不写全部音符，只做分工与验收：确定每轨的音区、节奏密度、织体与和声分工，逐轨派一个叶子，收回草稿后检查是否与其它轨冲突（同音区堆叠、节奏完全重合、鼓与低音对不上），再交给主控。

## 叶子：写一条完整 Track

- 先 `music_projects(project_id, track_id=目标)` 读取这一轨现状（整谱可能过大被截断，务必带 `track_id`；返回 `score.tracks[0]` 就是可直接回传的完整 Track）。
- 按主控给的调性、和弦、风格写完整 Track：保留 `id`、`name`、`instrument_id`/`synth`、`is_drum`，只改 `events`（必要时改 `gain`/`pan`）。事件 ID 用轨道前缀避免跨轨重复，例如 `mel_0001`。
- 自检：`music_validate_score`（把该轨放回完整乐谱校验）或至少核对时长、音区、复音数（≤128）、总长（≤600 秒）。
- 提交：`music_put_track(project_id, track=<该轨>, base_version_id=<读到的版本>, command_id=<本轮+轨唯一编号>)`。冲突（`VERSION_CONFLICT`）就重读、合并、以新基线重提，**不要**覆盖别的轨。
- 只返回摘要给组长：音色、音区、音数、节奏特征、需要复核处、返回的 `version_id`。不复制整谱。

## 主控：收口与交付

- `music_validate_score` 检查整体；`music_polish` 做整体润色（`mix_balance`、`vary_dynamics`、`humanize`、`extend_ending`）。
- `music_render` → `music_job` 轮询到 `succeeded`（或 `failed` 读 `error`）→ `music_export` 交付 ZIP。
- 结果未知（超时 / 断线）时：先用 `music_projects` 看当前版本，别盲目重发；重发沿用同一个 `command_id` / `request_id`。

## 容量与预算

- 三层结构需要允许两层委派；组长与叶子会同时占用容量，按实际额度分波次派发。
- 每条叶子只交付一条轨；2–3 轨一组能显著降低返工。
- 不要在子智能体之间传整谱；传 `project_id + track_id + 摘要`。

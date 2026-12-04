# 故障与恢复

先读工具返回的真实错误，只修对应位置；不要因为一项数据错误重写全部音乐决策，也不要无依据地重发可能已经生效的写操作。

## 数据校验失败

- 报错通常带字段路径、声部或音符位置。按路径修正后重新提交同一编辑（内容已改变 → 新的 command_id）。
- 常见原因：非有限数值、负时长、重复 ID、音符越过曲长、鼓轨缺少 drum 类别、鼓类别与采样音色不一致、音色 ID 不存在、同时发声超过 128、超过 600 秒。
- `music_put_track` 的 track 必须是**乐谱 v3 的 Track**（字段 `id / name / synth / instrument_id / is_drum / gain / pan / mute / solo / events`），不能带额外字段（Schema 严格）；工程格式的 `clips/notes` 不能直接提交。工程较大时用 `music_projects(project_id, track_id=…)` 只读这一轨，改完把 `score.tracks[0]` 原样回传。
- `music_validate_score` 可以在提交前诊断草稿；它不渲染，也不代表听感。

## 版本冲突

- `VERSION_CONFLICT`：基线版本已不是项目当前版本。先用 `music_projects` 读取当前乐谱，保留自己的改动与新版本合并，再以新的 base_version_id 提交。
- 相同 `command_id` 只能对应完全相同的编辑；内容不同必须换编号，否则会被拒绝（`IDEMPOTENCY_MISMATCH`）。
- 不要用旧基线覆盖他人的编辑。

## 主机与资料库

- 连不上主机（`HOST_UNREACHABLE`）：先运行 `music-composer-iii.exe serve`（默认 `http://127.0.0.1:4317`）。界面里的「编曲 Agent」面板底部会显示主机地址与版本，可据此确认。
- `Locked`（资料库被占用）：同一资料库同时只允许一个主机。关掉另一个主机，或给这次运行换 `--library`。
- 不要删除 `host.lock`，不要批量结束其他音乐进程，也不要为此修改安全策略。
- 主机资料库默认 `%APPDATA%/music-composer-iii/library`，与界面使用的浏览器 localStorage 分开。

## 响应超时

- 超时表示结果未知：编辑可能已写入、任务可能已排队。先用 `music_projects` 查询项目当前版本、用 `music_job` 查询任务，再决定是否重发。
- 重发同一编辑沿用原 `command_id`；同一渲染沿用原 `request_id`。编号相同且内容相同时主机会返回原结果，不会重复写入。
- 大模型路由超时（`TIMEOUT`/`LLM_TIMEOUT`）只影响这次模型调用；主机上的工程与版本不受影响。

## 渲染失败

- 读 `music_job` 的 `error` 与 `result`，按真实原因修（音色缺失、资源上限、数据问题等），形成新版本后用新的 `request_id` 渲染。
- 取消后确认终态为 cancelled；不要再等待该任务成功。

## Agent 任务被守卫拦截

- `music_agent_run(mode="edit_track")` 只允许改目标音轨：越界的 `music_put_track` / `music_polish` 会在工具层被拒绝，日志里出现「拦截越界调用」。
- 若最终没有改动，任务会失败并说明「模型试图改动非目标音轨，已拦截 N 次调用，工程未修改」；改回目标音轨后重跑即可。

## 不要做的事

- 不执行 shell、Python、Ruby 或下载命令来「修复」乐谱或资源。
- 不直接编辑资料库文件（`project.json`、`versions/*.json`、`settings.json`）或锁文件。
- 不因为任务失败而删除项目或版本；版本历史本身就是恢复入口。

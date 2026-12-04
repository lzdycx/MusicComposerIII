# 渲染、任务与交付

## 提交渲染

- `music_render` 提交已保存版本（`kind=render`），立即返回任务记录，状态通常是 queued 或 running。
- 只有 `succeeded` 才算完成；`queued` / `running` 只表示已受理。
- 同一版本、同一请求内容重发时沿用同一个 `request_id`；主机用幂等键返回原任务。更换版本或请求内容时使用新编号，否则会被判为「幂等键已用于另一个请求」。
- 保存成功且内容未变的版本可以直接渲染，不需要先运行 `music_validate_score`。

## 查询任务

`music_job` 返回真实任务记录：

- `status`：queued / running / succeeded / failed / cancelled。
- `error`：失败时的真实原因，按它修正乐谱或请求。
- `result`（渲染）：`seconds`、`peak`、`rms`、`bytes`、`wav_path`、各声部统计；属于工程事实。
- `progress`：每一步的真实日志（含工具调用），排查时先看它。
- `listening`：固定为 `{status: "not_evaluated"}`。工具不替你听。

轮询间隔要合理，不要连续密集查询。任务到达 failed / cancelled 后不会自行变回成功。

## 取消

`music_cancel_job` 请求取消；随后用 `music_job` 确认终态为 cancelled。取消不等于删除项目或版本。

## 导出

`music_export` 返回：

- `zip_path`：作品 ZIP 的路径；`members` 列出包内成员：
  `score.json`（v3 乐谱）、`project.json`（编辑器工程）、`changes.json`（相对基线的变更集）、
  `report.json`（作曲 / 润色 / 编辑报告）、`render.wav`（仅当传入已成功的渲染 `job_id`）。
- `sha256`：ZIP 的哈希。

按返回的实际路径交付，不编造文件名、时长或质量结论。需要桌面编辑时把 `project.json` 拖回界面（「文件 → 打开」）或直接用 ZIP 里的 `score.json` 交给外部 Agent。

## 表述边界

- 符号校验通过、工程检查通过、任务成功、导出成功是不同事实，都不能表述成「听过」或「音质已达标」。
- 没有实际试听时明确写「未试听 / 未评估」。
- 资料库是主机的独立库（默认 `%APPDATA%/music-composer-iii/library`，`--library` 可改），与浏览器 localStorage 分开；交付文件不在程序包内。
- 默认不自动播放。

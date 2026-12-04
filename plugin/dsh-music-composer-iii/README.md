# dsh-music-composer-iii · DeepSeek Harness 插件

把本机 **Music Composer III** Rust 主机的 19 个 `music_*` 工具接入 DSH，并注入常驻作曲提示词与 `music-composer` 技能。结构与 Music Composer Ⅱ 插件相同（提示词 + 技能 + 工具），但执行路径改为调用主机的回环 HTTP 网关，不再需要 stdio 桥与冻结主机。

## 前置

1. 启动主机：`music-composer-iii.exe serve`（默认 `http://127.0.0.1:4317`，启动时会打印网关令牌）。
2. 令牌三选一：插件配置 `token`；环境变量 `MC3_GATEWAY_TOKEN`；或让插件自动读取资料库 `%APPDATA%\music-composer-iii\library\settings.json` 的 `gateway_token`（默认，无需配置）。

## 安装

```powershell
# 在仓库根目录
npm pack ./plugin/dsh-music-composer-iii --pack-destination output
dsh --profile web plugin add file:output/dsh-music-composer-iii-0.1.0.tgz
```

插件随仓库安装时直接读取仓库内的 `prompts/core.md` 与 `skills/music-composer/`；单独分发请把这两个目录一并带上并保持相对路径。

## 工具

| 工具 | 用途 |
| --- | --- |
| `music_status` / `music_guide` / `music_timbres` / `music_score_schema` | 主机状态、风格规则与引擎能力清单、**内置采样音色库（含用户导入的音色）**、v3 乐谱 Schema |
| `music_validate_score` / `music_projects` / `music_create_project` | 校验、项目读写、新建项目 |
| `music_save_score` / `music_put_track` | 整谱 / 逐轨保存为不可变版本 |
| `music_compose` / `music_polish` / `music_edit_track` / `music_agent_run` + `music_agent_jobs` | Ⅲ 新增：本地作曲引擎、润色操作、指定音轨编辑、内置大模型 Agent 任务 |
| `music_harmonize` | Ⅱ 和声算法 1.2.0 的 Rust 移植 |
| `music_render` / `music_job` / `music_cancel_job` / `music_export` | 离线 WAV 渲染、任务查询 / 取消、ZIP 导出 |

与 Ⅱ 的差异：渲染为 WAV（非 MP3）；鼓组是完整套鼓（一个鼓轨可混用类别）；新增内置 Agent 三种委托模式；版本 / 幂等 / 冲突语义与 Ⅱ 一致（`base_version_id`、`command_id`、`request_id`）。

## 本地验证

```powershell
node --test plugin/dsh-music-composer-iii/tests/bridge-client.test.mjs
# 对运行中的主机冒烟：
$env:MC3_TEST_HOST = "http://127.0.0.1:4317"; $env:MC3_TEST_TOKEN = "<令牌>"
```

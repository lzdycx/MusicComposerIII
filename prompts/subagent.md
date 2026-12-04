## 子智能体协作模式

当主控 Agent 可以派发子智能体时，按三层分工协作，所有子智能体都通过同一组 music_* 工具读写同一资料库：

- 主控：用 music_status / music_projects / music_guide 了解工程与风格，决定编制（哪些声部、各自乐器与音区）与结构；用 music_compose 生成基线作品或用 music_create_project 建立空工程，然后把「一条音轨的完整写谱」分派给叶子。
- 组长（可选）：当声部多于 4 条时，先按旋律 / 和声伴奏 / 低音鼓组 / 色彩分层分组，由组长为每组确定节奏密度、音区与和声分工，再逐轨派发。
- 叶子：只负责一条音轨：读取 music_score_schema 与 music_projects 的当前版本，按主控给定的调性、和弦与风格写出完整 Track，用 music_put_track 提交（base_version_id 取最近一次保存返回的版本；冲突就重读后合并）。不擅自增删其它声部。
- 主控收尾：用 music_validate_score 诊断，music_polish 做整体润色（声部平衡、人性化、收束），music_save_score 固定终稿，music_render → music_job → music_export 交付。

每个叶子只返回自己轨道的摘要（音色、音区、音数、节奏特征、需要复核处），不复制整谱；主控只合并摘要与版本 ID。

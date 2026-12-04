//! 「关于 Music Composer III」：内容在这里用 Markdown 维护（与当前版本的功能保持同步），
//! 经 `mc_core::markdown` 渲染成 HTML 给界面，离线打开界面时退回同样的文字。

use mc_agent::registry::{ENGINE_NAME, HOST_VERSION};
use serde_json::{json, Value};

/// 「关于」正文（Markdown）
pub fn markdown() -> String {
    format!(
        r#"**版本 {version}** · 本机安装的编曲工作站：Rust 主机 + WebView2 窗口，界面是纯静态 HTML / CSS / JS，不需要浏览器、不联网也能编曲。

## 编曲
- **钢琴卷帘**：画笔 / 框选 / 切割 / 力度编辑、吸附网格、和弦画笔、调式音阶高亮、量化与人性化等音符处理
- **编排时间线**：片段移动 / 复制 / 分割，双击片段进入编辑
- **混音台**：推子 / 声像 / 混响 / 延迟 / 静音独奏
- 15 个内置合成音色，没有任何采样也能出声

## 音色库
- 内置采样音色库（FluidR3 GM、VSCO 2 CE / VCSL 实录、原创 DSP 电子 / Techno / Phonk / Funk 鼓组与合成音色，均为 CC0 / CC BY 可再分发），32 kHz MP3
- **音高覆盖提示**：每个音色都标明发声方式——打击单件（所有琴键是同一个声音）、单采样（靠移调、偏离越远越失真）、稀疏采样（只覆盖部分音域）、鼓组（不同琴键 = 不同鼓件）。钢琴卷帘按键位着色，编曲 Agent 选音色时也会收到同样的说明
- **导入自己的音色**：素材库「乐器」→「导入音色…」，选择装有 MP3 / WAV 的文件夹；自动检测根音，文件名带音名（C4、A#2…）时合成一个多采样音色

## 编曲 Agent
- 统一助手：一句话描述需求，模型自己选用作曲 / 润色 / 编辑音轨等 `music_*` 工具；结果先预览、采纳后一步撤销
- 大模型：模型目录与 DeepSeek Harness 同源（40 个 provider、1500+ 模型，四种线上协议），面板一键切换；未配置时由本地作曲引擎完成
- 实时预览、流式思考 / 回复（Markdown 渲染）、随时停止；长上下文不再受响应超时限制
- 外部 Agent 可通过 DSH 插件或 MCP stdio 调用同一套工具

## 文件与存储
- 打开 `.json`（工程 / 乐谱 v3）与 `.mid`；导出 WAV（主机离线渲染）、MIDI、MP3 到指定文件夹
- 工程文件存在你选择的工作区（不可变版本、幂等写入），资料库只留索引与设置；撤销 / 重做、自动保存

## 安全与边界
- 主机只接受回环连接，工具网关需要令牌；不执行 shell / 脚本；采样目录只读
- 模型 API Key 只保存在本机资料库的设置里，不随程序分发"#,
        version = HOST_VERSION
    )
}

/// `/api/about` 的响应
pub fn json_value() -> Value {
    let md = markdown();
    json!({
        "name": "Music Composer III",
        "version": HOST_VERSION,
        "engine": ENGINE_NAME,
        "text": md,
        "html": mc_core::markdown::render(&md),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_mentions_current_features() {
        let v = json_value();
        let html = v["html"].as_str().unwrap();
        for needle in ["版本", "音高覆盖提示", "导入自己的音色", "统一助手", "Markdown"] {
            assert!(html.contains(needle), "「关于」缺少：{needle}");
        }
        assert!(v["version"].as_str().unwrap().len() >= 5);
    }
}

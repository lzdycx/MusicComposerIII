//! 提示词与技能文本（编译期嵌入二进制）。

pub const CORE_PROMPT: &str = include_str!("../../../prompts/core.md");
pub const SUBAGENT_PROMPT: &str = include_str!("../../../prompts/subagent.md");
pub const SKILL_MD: &str = include_str!("../../../skills/music-composer/SKILL.md");
pub const REF_COMPOSITION: &str = include_str!("../../../skills/music-composer/references/composition.md");
pub const REF_HARMONY: &str = include_str!("../../../skills/music-composer/references/harmony.md");
pub const REF_DELIVERY: &str = include_str!("../../../skills/music-composer/references/delivery.md");
pub const REF_RECOVERY: &str = include_str!("../../../skills/music-composer/references/recovery.md");
pub const REF_SCORE_FORMAT: &str = include_str!("../../../skills/music-composer/references/score-format.md");
pub const REF_COLLABORATION: &str = include_str!("../../../skills/music-composer/references/collaboration.md");

/// 技能参考文件名 → 内容
pub fn skill_reference(name: &str) -> Option<&'static str> {
    Some(match name.trim().trim_start_matches("references/") {
        "composition.md" => REF_COMPOSITION,
        "harmony.md" => REF_HARMONY,
        "delivery.md" => REF_DELIVERY,
        "recovery.md" => REF_RECOVERY,
        "score-format.md" => REF_SCORE_FORMAT,
        "collaboration.md" => REF_COLLABORATION,
        "SKILL.md" | "" => SKILL_MD,
        _ => return None,
    })
}

/// 内置大模型路由器的系统提示：常驻提示 + 路由规则 + 模式约束
pub fn router_system_prompt(mode: &str, subagent: bool) -> String {
    let mut out = String::from(CORE_PROMPT);
    out.push_str("\n\n你是 Music Composer III 的内置 Agent。只能通过提供的 music_* 工具完成用户要求；不要编造渲染、导出或听感结果。工具结果会以 JSON 回填；最终用中文简要说明实际完成的工作，并列出需要试听复核的地方。\n");
    out.push_str("你是被调用的那一个：不要使用 music_agent_run / music_agent_jobs（那会再起一个 Agent），也不要用 music_cancel_job 取消自己。\n");
    match mode {
        "compose" => out.push_str(
            "\n当前模式：独立作曲。建议顺序：music_guide（风格规则）→ music_compose（用 spec 给出 style/bpm/key/scale/bars/structure/layers，先 save=false 预览）→ 满意后 music_compose(save=true) 或基于预览用 music_put_track 逐轨精修 → music_validate_score 诊断 → 结束。不要逐音符手写整首作品，除非用户要求完全手写。\n",
        ),
        "polish" => out.push_str(
            "\n当前模式：辅助润色。先 music_projects 读取工程，判断缺什么（鼓、低音、铺底、动态、和声），再用 music_polish（可先 save=false 预览 changes）做最少且针对性的修改；可用预设 warm/fuller/groove/smooth/cinematic。不要重写用户已有的旋律，除非用户明确要求。\n",
        ),
        "edit_track" => out.push_str(
            "\n当前模式：指定音轨编辑。只允许改动目标音轨，其它轨道的任何改动都会被拒绝。先 music_projects(project_id, track_id) 读取目标轨现状与调性；音轨长时它只返回开头一段小节（bars_returned / next_bars），用 music_projects(project_id, track_id, bars=[起, 止]) 按小节段读取。改写长轨不要一次提交整轨：每读一段就用 music_put_track(project_id, track={id, events}, bars=[起, 止]) 分段替换（每段 ≤ 32 小节，events 只含这一段的音符）；短的音轨才用 music_put_track 整轨替换。换音色 / 移调 / 力度 / 量化这类编辑直接 music_edit_track(project_id, track_id, instruction)。你不能要求用户提供乐谱 JSON 或任何数据——只能通过工具读取。\n",
        ),
        _ => {}
    }
    if subagent {
        out.push_str("\n\n");
        out.push_str(SUBAGENT_PROMPT);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_embedded() {
        assert!(CORE_PROMPT.contains("music_compose"));
        assert!(CORE_PROMPT.contains("music_agent_jobs"));
        assert!(CORE_PROMPT.contains("指定音轨编辑"));
        assert!(SKILL_MD.contains("三种委托"));
        for r in ["composition.md", "harmony.md", "delivery.md", "recovery.md", "score-format.md", "collaboration.md"] {
            assert!(skill_reference(r).unwrap().len() > 500, "{r}");
        }
        assert!(skill_reference("references/harmony.md").is_some());
        assert!(skill_reference("nope.md").is_none());
        let p = router_system_prompt("edit_track", true);
        assert!(p.contains("当前模式：指定音轨编辑"));
        assert!(p.contains("子智能体协作模式"));
        assert!(router_system_prompt("compose", false).contains("独立作曲"));
    }
}

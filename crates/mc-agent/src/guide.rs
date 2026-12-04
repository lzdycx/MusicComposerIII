//! `music_guide`：风格规则（10 个 genre）、模块手册、细分风格、示例，按需求关键词挑选。
//! 数据来自 Music Composer Ⅱ 的 `resources/composition/`，原样打包。

use serde_json::{json, Value};

pub const STYLES_JSON: &str = include_str!("../../../resources/composition/styles.json");
pub const MODULES_JSON: &str = include_str!("../../../resources/composition/modules.json");
pub const SUBSTYLES_JSON: &str = include_str!("../../../resources/composition/substyles.json");
pub const EXAMPLES_JSON: &str = include_str!("../../../resources/composition/examples.json");
pub const SOURCES_JSON: &str = include_str!("../../../resources/composition/sources.json");

/// 指南版本（与 Ⅱ 的 2026.09.25.1 数据对应，Ⅲ 补充作曲引擎说明）
pub const GUIDE_VERSION: &str = "mc3-2026.11.1";

fn parse(s: &'static str) -> Value {
    serde_json::from_str(s).unwrap_or(Value::Null)
}

/// genre 关键词 → 风格 id（含 Ⅲ 扩展风格到 10 个 genre 的映射）
fn genre_alias(id: &str) -> &'static str {
    match id {
        "metal" | "rock" => "rock",
        "rnb" | "trap" | "lofi" => "hiphop",
        "house" | "dnb" => "edm",
        "salsa" => "latin",
        "funk" | "reggae" | "blues" => "pop",
        "epic" => "orchestral",
        "chiptune" => "game",
        "classical" | "lullaby" | "gufeng" | "country" => "folk",
        "ballad" | "pop" => "pop",
        "jazz" => "jazz",
        "orchestral" => "orchestral",
        "ambient" => "ambient",
        "folk" => "folk",
        "latin" => "latin",
        "game" => "game",
        "edm" => "edm",
        _ => "pop",
    }
}

/// 按需求挑选指南内容
pub fn guide(brief: &str, preferences: Option<&Value>) -> Value {
    let styles = parse(STYLES_JSON);
    let modules = parse(MODULES_JSON);
    let substyles = parse(SUBSTYLES_JSON);
    let examples = parse(EXAMPLES_JSON);
    let lower = brief.to_lowercase();

    // 1. 风格：显式偏好 > 关键词 > 全部
    let mut genre = preferences.and_then(|p| p.get("genre")).and_then(|g| g.as_str()).unwrap_or("auto").to_string();
    if genre == "auto" || genre.is_empty() {
        let detected = mc_compose::compose::parse_brief(&lower).style;
        // parse_brief 的兜底是 pop；需求里没有流行关键词时视为 auto
        genre = if detected == "pop" && !lower.contains("pop") && !lower.contains("流行") { "auto".into() } else { genre_alias(&detected).to_string() };
    }
    let style_ids: Vec<String> = if genre == "auto" {
        styles.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default()
    } else {
        vec![genre.clone()]
    };
    let style_entries: Vec<Value> = style_ids
        .iter()
        .filter_map(|id| {
            let s = styles.get(id)?;
            // 附上 Ⅲ 作曲引擎里对应的风格档案（供 music_compose 使用）
            let engine_styles: Vec<&str> = mc_compose::palette::STYLES.iter().filter(|p| genre_alias(p.id) == genre_alias(id)).map(|p| p.id).collect();
            Some(json!({
                "id": id,
                "title": s.get("title"),
                "rules": s.get("rules"),
                "mix": s.get("mix"),
                "modules": s.get("modules"),
                "sources": s.get("sources"),
                "engine_styles": engine_styles,
            }))
        })
        .collect();

    // 2. 模块：所选风格引用的模块 + 通用模块
    let mut module_ids: std::collections::BTreeSet<String> = ["capabilities", "blueprint"].iter().map(|s| s.to_string()).collect();
    for id in &style_ids {
        if let Some(list) = styles.get(id).and_then(|s| s.get("modules")).and_then(|m| m.as_array()) {
            for m in list {
                if let Some(name) = m.as_str() {
                    module_ids.insert(name.to_string());
                }
            }
        }
    }
    if let Some(extra) = preferences.and_then(|p| p.get("modules")).and_then(|m| m.as_array()) {
        for m in extra {
            if let Some(name) = m.as_str() {
                module_ids.insert(name.to_string());
            }
        }
    }
    let module_entries: Vec<Value> = module_ids
        .iter()
        .filter_map(|id| modules.get(id).map(|m| json!({"id": id, "title": m.get("title"), "rules": m.get("rules"), "sources": m.get("sources")})))
        .collect();

    // 3. 细分风格：显式 substyle 或关键词命中
    let mut substyle_hits: Vec<Value> = Vec::new();
    if let Some(obj) = substyles.as_object() {
        let want = preferences.and_then(|p| p.get("substyle")).and_then(|s| s.as_str()).unwrap_or("");
        for (id, v) in obj {
            let text = format!("{id} {}", v.as_str().unwrap_or(""));
            let hit = if !want.is_empty() { id.contains(want) || text.to_lowercase().contains(&want.to_lowercase()) } else { lower.split_whitespace().any(|w| w.len() >= 2 && id.contains(w)) };
            if hit {
                substyle_hits.push(json!({"id": id, "text": v}));
            }
        }
    }

    // 4. 示例（最多 3 条）
    let example_list: Vec<Value> = examples.as_array().map(|a| a.iter().take(3).cloned().collect()).unwrap_or_default();

    json!({
        "version": GUIDE_VERSION,
        "genre": genre,
        "styles": style_entries,
        "modules": module_entries,
        "substyles": substyle_hits,
        "examples": example_list,
        "engine": {
            "compose_styles": mc_compose::palette::STYLES.iter().map(|s| json!({"id": s.id, "title": s.title, "bpm": [s.bpm.0, s.bpm.1], "default_bpm": s.default_bpm, "layers": s.layers, "structure": s.structure, "progressions": s.progressions, "drums": s.drums, "comping": s.comping, "bass": s.bass, "instruments": {"melody": s.melody_inst, "chords": s.chord_inst, "bass": s.bass_inst, "pad": s.pad_inst, "arp": s.arp_inst}})).collect::<Vec<_>>(),
            "drum_patterns": mc_compose::rhythm::drum_patterns().iter().map(|p| json!({"id": p.id, "name": p.name})).collect::<Vec<_>>(),
            "comping_styles": mc_compose::rhythm::COMPING_STYLES.iter().map(|c| json!({"id": c.0, "name": c.1})).collect::<Vec<_>>(),
            "bass_styles": mc_compose::rhythm::BASS_STYLES.iter().map(|c| json!({"id": c.0, "name": c.1})).collect::<Vec<_>>(),
            "polish_ops": mc_compose::polish::POLISH_OPS.iter().map(|c| json!({"id": c.0, "name": c.1})).collect::<Vec<_>>(),
            "polish_presets": mc_compose::polish::PRESETS.iter().map(|c| json!({"id": c.0, "name": c.1})).collect::<Vec<_>>(),
        },
        "handbook": {
            "capabilities": modules.get("capabilities"),
            "blueprint": modules.get("blueprint"),
        },
        "sources": parse(SOURCES_JSON),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_selects_by_brief_and_prefs() {
        let g = guide("一首爵士钢琴曲", None);
        assert_eq!(g["genre"], "jazz");
        assert_eq!(g["styles"].as_array().unwrap().len(), 1);
        assert_eq!(g["styles"][0]["id"], "jazz");
        assert!(g["styles"][0]["rules"].as_array().unwrap().len() == 8);
        assert!(g["modules"].as_array().unwrap().iter().any(|m| m["id"] == "voice_leading"));
        assert!(g["engine"]["compose_styles"].as_array().unwrap().iter().any(|s| s["id"] == "jazz"));
        let g = guide("随便", Some(&json!({"genre": "edm"})));
        assert_eq!(g["genre"], "edm");
        assert!(g["styles"][0]["engine_styles"].as_array().unwrap().len() >= 3);
        let g = guide("未知风格", None);
        assert_eq!(g["genre"], "auto");
        assert!(g["styles"].as_array().unwrap().len() == 10);
        assert!(g["engine"]["polish_ops"].as_array().unwrap().len() >= 20);
        let g = guide("lo-fi hiphop 学习", Some(&json!({"substyle": "lofi"})));
        assert!(g["genre"] == "hiphop");
    }
}

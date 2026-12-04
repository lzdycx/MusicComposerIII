//! 节奏库：鼓组模板（十六分音符网格 DSL）与伴奏织体名。
//!
//! 鼓模板写法：`K:0,8,10 S:4,12 H:0-15/2` —— 声部:步位列表；`a-b/s` 表示 a 到 b 每 s 步；
//! `!0.6` 后缀设置该击的力度倍数；`steps` 为 32 表示两小节模板。

/// 鼓声部定义：缩写、名称、GM 键位、基础力度
pub const DRUM_LANES: &[(&str, &str, i64, i64)] = &[
    ("K", "底鼓", 36, 118),
    ("S", "军鼓", 38, 110),
    ("R", "鼓边", 37, 90),
    ("C", "拍手", 39, 105),
    ("ES", "电军鼓", 40, 100),
    ("LT", "低嗵", 41, 95),
    ("MT", "中嗵", 45, 95),
    ("HT", "高嗵", 50, 95),
    ("H", "闭镲", 42, 80),
    ("PH", "踩镲", 44, 70),
    ("O", "开镲", 46, 80),
    ("CC", "吊镲", 49, 100),
    ("RD", "叮叮镲", 51, 80),
    ("TB", "铃鼓", 54, 80),
    ("CB", "牛铃", 56, 85),
    ("SH", "沙锤", 70, 70),
];

pub fn lane_by_code(code: &str) -> Option<&'static (&'static str, &'static str, i64, i64)> {
    DRUM_LANES.iter().find(|l| l.0 == code)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub step: usize,
    pub vel: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrumPattern {
    pub id: &'static str,
    pub name: &'static str,
    pub steps: usize,
    pub lanes: Vec<(i64, Vec<Hit>)>,
}

fn parse_list(spec: &str, steps: usize) -> Vec<Hit> {
    let mut out = Vec::new();
    for tok in spec.split(',') {
        let tok = tok.trim();
        if tok.is_empty() {
            continue;
        }
        let (range, vel) = match tok.find('!') {
            Some(i) => (&tok[..i], tok[i + 1..].parse::<f64>().unwrap_or(1.0)),
            None => (tok, 1.0),
        };
        if let Some((a, rest)) = range.split_once('-') {
            let (b, stride) = match rest.split_once('/') {
                Some((b, s)) => (b, s.parse::<usize>().unwrap_or(1)),
                None => (rest, 1),
            };
            let (a, b) = (a.parse::<usize>().unwrap_or(0), b.parse::<usize>().unwrap_or(0));
            let mut s = a;
            while s <= b && s < steps {
                out.push(Hit { step: s, vel });
                s += stride.max(1);
            }
        } else if let Ok(s) = range.parse::<usize>() {
            if s < steps {
                out.push(Hit { step: s, vel });
            }
        }
    }
    out
}

fn pattern(id: &'static str, name: &'static str, steps: usize, spec: &[&str]) -> DrumPattern {
    let lanes = spec
        .iter()
        .filter_map(|l| {
            let (code, list) = l.split_once(':')?;
            let lane = lane_by_code(code)?;
            let hits = parse_list(list, steps);
            if hits.is_empty() {
                None
            } else {
                Some((lane.2, hits))
            }
        })
        .collect();
    DrumPattern { id, name, steps, lanes }
}

/// 模板规格表（惰性解析）
const DRUM_SPECS: &[(&str, &str, usize, &[&str])] = &[
    ("pop_beat", "流行节拍", 16, &["K:0,8,10", "S:4,12", "H:0-15/2!0.9"]),
    ("rock_beat", "摇滚节拍", 16, &["K:0,8,10", "S:4,12!1.0", "H:0-15/2!0.95"]),
    ("four_on_floor", "四踩", 16, &["K:0,4,8,12!1.0", "C:4,12", "O:2,6,10,14!0.8"]),
    ("hiphop_boombap", "Boom Bap", 16, &["K:0!1.0,7!0.85,10!0.9", "S:4,12", "H:0-15/2!0.85", "H:15!0.5"]),
    ("trap", "Trap", 16, &["K:0!1.0,6!0.9,10!0.95", "S:4,12", "H:0-15/1!0.7", "H:0-15/2!1.0", "O:14!0.7"]),
    ("half_time", "半拍", 16, &["K:0!1.0,10!0.9", "S:8!1.0", "H:0-15/2!0.8"]),
    ("jazz_ride", "爵士叮叮镲", 16, &["RD:0,4,6,8,12,14!0.9", "RD:0,8!1.0", "PH:2,6,10,14!0.8", "K:0!0.6,8!0.5"]),
    ("folk", "民谣轻拍", 16, &["K:0!0.9,8!0.8", "R:4,12!0.8", "SH:0-15/2!0.7"]),
    ("ballad", "抒情叙事", 16, &["K:0!0.8,8!0.7", "R:4,12!0.75", "H:0-15/2!0.6"]),
    ("bossa", "波萨诺瓦", 32, &["K:0,8,16,24!0.9", "K:14,30!0.6", "R:0,6,12,20,24!0.85", "SH:0-31/2!0.6"]),
    ("salsa", "萨尔萨", 32, &["K:0,8,16,24", "C:4,12,20,28", "R:0,6,12,20,24!0.85", "LT:2,10,18,26!0.7", "MT:6,14,22,30!0.7", "CB:0-31/4!0.6", "SH:0-31/2!0.6"]),
    ("funk", "放克", 16, &["K:0!1.0,3!0.8,10!0.9", "S:4,12,15!0.7", "H:0-15/1!0.75", "H:0-15/2!1.0", "O:7!0.6"]),
    ("reggae", "雷鬼 One Drop", 16, &["K:0!0.7", "S:4,12!0.95", "H:0-15/2!0.7", "O:2,6,10,14!0.6"]),
    ("eight_bit", "8-bit", 16, &["K:0,8", "S:4,12", "H:0-15/2!0.8"]),
    ("dnb", "Drum & Bass", 16, &["K:0!1.0,10!0.95", "S:4,12", "S:7!0.35,15!0.35", "H:0-15/2!0.75"]),
    ("epic", "史诗打击", 16, &["K:0,4,8,12!1.0", "S:4,12!1.0", "LT:0,4,8,12!0.9", "CC:0", "TB:0-15/2!0.6"]),
    ("orchestral", "管弦定音鼓", 16, &["K:0!0.9,8!0.7", "CC:0!0.7"]),
    ("double_kick", "双踩", 16, &["K:0-15/2!1.0", "S:4,12", "H:0-15/2!0.9", "CC:0"]),
    ("lofi", "Lo-Fi 节拍", 16, &["K:0!0.9,7!0.7,10!0.8", "S:4,12!0.85", "H:0-15/2!0.6", "H:15!0.4"]),
    ("none", "无鼓", 16, &[]),
];

/// 全部鼓模板（首次访问时解析）
pub fn drum_patterns() -> &'static [DrumPattern] {
    static PATTERNS: std::sync::OnceLock<Vec<DrumPattern>> = std::sync::OnceLock::new();
    PATTERNS.get_or_init(|| DRUM_SPECS.iter().map(|(id, name, steps, spec)| pattern(id, name, *steps, spec)).collect())
}
pub fn drum_pattern(id: &str) -> Option<&'static DrumPattern> {
    drum_patterns().iter().find(|p| p.id == id)
}

/// 过门模板（最后一拍，4 个十六分位）
pub const FILLS: &[(&str, &str)] = &[
    ("S:0,1,2,3", "军鼓渐强"),
    ("LT:0,MT:1,HT:2,S:3", "嗵鼓上行"),
    ("HT:0,MT:1,LT:2,S:3", "嗵鼓下行"),
    ("S:0!0.6,S:1!0.7,S:2!0.9,S:3!1.0", "军鼓滚奏"),
    ("S:0,HT:0!0.5,S:1,HT:2,S:3", "切分"),
];

/// 伴奏织体（和弦乐器）
pub const COMPING_STYLES: &[(&str, &str)] = &[
    ("block", "柱式和弦"),
    ("eighths", "八分律动"),
    ("alberti", "阿尔贝蒂低音"),
    ("arpeggio_8", "八分琶音"),
    ("arpeggio_16", "十六分琶音"),
    ("offbeat_pluck", "反拍拨弦"),
    ("om_pah", "蓬恰"),
    ("stride", "跨步"),
    ("montuno", "蒙特诺"),
    ("sustain_pad", "持续铺底"),
    ("broken", "分解和弦"),
    ("riff", "强力和弦 riff"),
    ("comp_sync", "切分伴奏"),
    ("sparse_hits", "稀疏点缀"),
    ("fingerpick", "指弹"),
    ("shuffle", "摇摆律动"),
    ("sixteenth_stabs", "十六分切音"),
];

pub fn comping_name(id: &str) -> &'static str {
    COMPING_STYLES.iter().find(|c| c.0 == id).map(|c| c.1).unwrap_or("伴奏")
}

/// 低音织体
pub const BASS_STYLES: &[(&str, &str)] = &[
    ("pop_root", "根音"),
    ("rock_eighths", "八分根音"),
    ("walking", "行走低音"),
    ("edm_offbeat", "反拍低音"),
    ("eight_oh_eight", "808 长音"),
    ("funk_syncopated", "切音贝斯"),
    ("tumbao", "通巴奥"),
    ("pad_drone", "持续低音"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_patterns() {
        let p = drum_pattern("pop_beat").unwrap();
        assert_eq!(p.steps, 16);
        assert_eq!(p.lanes.len(), 3);
        assert_eq!(p.lanes[0].0, 36);
        assert_eq!(p.lanes[0].1.len(), 3);
        let hats = &p.lanes[2].1;
        assert_eq!(hats.len(), 8);
        assert!((hats[0].vel - 0.9).abs() < 1e-9);
        let trap = drum_pattern("trap").unwrap();
        let hat_lanes: Vec<&(i64, Vec<Hit>)> = trap.lanes.iter().filter(|l| l.0 == 42).collect();
        assert_eq!(hat_lanes.len(), 2);
        assert_eq!(hat_lanes[0].1.len(), 16);
        let bossa = drum_pattern("bossa").unwrap();
        assert_eq!(bossa.steps, 32);
        assert!(bossa.lanes.iter().any(|l| l.0 == 37 && l.1.iter().map(|h| h.step).collect::<Vec<_>>() == vec![0, 6, 12, 20, 24]));
        assert!(drum_pattern("none").unwrap().lanes.is_empty());
        for p in drum_patterns() {
            for (_, hits) in &p.lanes {
                assert!(hits.iter().all(|h| h.step < p.steps), "{} step out of range", p.id);
            }
        }
        assert!(drum_pattern("nope").is_none());
        assert_eq!(comping_name("montuno"), "蒙特诺");
    }

    #[test]
    fn fills_parse() {
        for (spec, _) in FILLS {
            let list: Vec<&str> = spec.split(',').map(|tok| tok.split_once(':').map(|(_, l)| l).unwrap_or(tok)).collect();
            assert!(!parse_list(&list.join(","), 4).is_empty(), "{spec}");
        }
        assert_eq!(parse_list("0!0.5", 4)[0].vel, 0.5);
    }
}

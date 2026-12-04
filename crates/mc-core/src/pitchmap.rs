//! 音高覆盖分析：说明每个音色在钢琴卷帘 128 个键位上的实际发声方式。
//!
//! 音色库里的采样覆盖差异很大：
//! * 鼓件只有一个采样——所有琴键播放同一个声音、音高不变（494 个）；
//! * 一部分有音高音色只有一个根音采样——其它键位靠变速移调，偏离越远音色越失真（28 个 flc 采样）；
//! * phonk / techno 每八度只有 3 个采样，GM 钢琴有 18 个采样；
//! * 内置鼓组（drums / drums808）则是「不同琴键 = 不同鼓件」。
//!
//! 界面（钢琴卷帘键位着色、属性面板、素材库角标）与 Agent（`music_timbres` 的 `pitch_map.note`、
//! `music_put_track` 的越界提醒）都读这里的 [`PitchMap`]，让用户和模型都能注意到这些限制。

use serde::{Deserialize, Serialize};

use crate::timbres::Timbre;

/// 原生采样：键位离某个采样不超过 2 个半音
pub const KEY_NATIVE: u8 = 0;
/// 轻微移调：3–7 个半音
pub const KEY_NEAR: u8 = 1;
/// 明显移调：超过 7 个半音，或超出建议范围
pub const KEY_FAR: u8 = 2;
/// 所有琴键同一声音（打击单件、鼓组里没有采样的键位）
pub const KEY_SAME: u8 = 3;
/// 鼓组键位：不同琴键对应不同鼓件
pub const KEY_KIT: u8 = 4;

/// 一个音色的键位图谱
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PitchMap {
    /// `kit` / `one_shot` / `single` / `sparse` / `full` / `synth` / `silent`
    pub kind: String,
    /// 短标签（界面角标用）
    pub label: String,
    /// 给用户与 Agent 的完整说明
    pub note: String,
    /// 可用采样的音高（去重、升序）
    pub sample_pitches: Vec<i64>,
    /// 采样覆盖范围 `[低, 高]`
    pub coverage: Option<[i64; 2]>,
    /// 建议使用范围 `[低, 高]`
    pub suggested: Option<[i64; 2]>,
    /// 单采样根音
    pub root: Option<i64>,
    /// 建议范围内的最大移调半音数（0 = 全部原生）
    pub max_stretch: i64,
    /// 整个键盘（0–127）上的最大移调半音数
    pub max_stretch_all: i64,
    /// 128 个键位的质量（[`KEY_NATIVE`] 等）
    pub keys: Vec<u8>,
    /// 是否需要醒目提示（音色有明显的使用限制）
    pub warn: bool,
}

impl PitchMap {
    /// 某个键位的质量
    pub fn key(&self, pitch: i64) -> u8 {
        if !(0..=127).contains(&pitch) {
            return KEY_FAR;
        }
        self.keys.get(pitch as usize).copied().unwrap_or(KEY_FAR)
    }

    /// 音符列表里落在「明显移调 / 同一声音」区域的个数
    pub fn out_of_zone(&self, pitches: impl IntoIterator<Item = i64>) -> usize {
        pitches.into_iter().filter(|p| matches!(self.key(*p), KEY_FAR)).count()
    }

    fn empty(kind: &str, label: &str) -> Self {
        PitchMap { kind: kind.into(), label: label.into(), keys: vec![KEY_FAR; 128], ..Default::default() }
    }
}

fn name(p: i64) -> String {
    crate::theory::note_name(p as f64)
}

fn nearest(pitches: &[i64], p: i64) -> i64 {
    pitches.iter().map(|s| (s - p).abs()).min().unwrap_or(127)
}

/// 分析一个采样音色
pub fn for_timbre(t: &Timbre) -> PitchMap {
    let mut pitches: Vec<i64> = t.samples.iter().filter(|s| s.peak > 0.0001).map(|s| s.pitch).collect();
    pitches.sort_unstable();
    pitches.dedup();
    if pitches.is_empty() {
        let mut m = PitchMap::empty("silent", "无采样");
        m.note = "没有可用采样（采样文件缺失或全部静音），这条轨道不会出声；请换一个音色。".into();
        m.warn = true;
        return m;
    }
    let (rec_lo, rec_hi) = t.range();
    let suggested = if t.recommended_range.len() >= 2 { Some([rec_lo, rec_hi]) } else { None };

    if t.is_drum {
        return if pitches.len() == 1 {
            let p = pitches[0];
            let mut m = PitchMap::empty("one_shot", "打击单件");
            m.keys = vec![KEY_SAME; 128];
            m.sample_pitches = pitches.clone();
            m.coverage = Some([p, p]);
            m.root = Some(p);
            m.note = format!(
                "打击单件：只有 1 个采样，钢琴卷帘上所有琴键播放的是同一个声音、音高不变（写 C4 或任何键位效果一样）。{}",
                crate::theory::drum_name(p).map(|n| format!("采样键位 MIDI {p}（{}，{n}）。", name(p))).unwrap_or_else(|| format!("采样键位 MIDI {p}（{}）。", name(p)))
            );
            m.warn = true;
            m
        } else {
            let mut m = PitchMap::empty("kit", "多键鼓组");
            let lo = *pitches.first().unwrap();
            let hi = *pitches.last().unwrap();
            let mut keys = vec![KEY_FAR; 128];
            for &p in &pitches {
                if (0..=127).contains(&p) {
                    keys[p as usize] = KEY_KIT;
                }
            }
            m.keys = keys;
            m.sample_pitches = pitches.clone();
            m.coverage = Some([lo, hi]);
            m.suggested = Some([lo, hi]);
            let names: Vec<String> = pitches
                .iter()
                .filter_map(|p| crate::theory::drum_name(*p).map(|n| format!("{p} {n}")))
                .collect();
            m.note = format!(
                "多键鼓组：{} 个采样分布在 {}–{}，不同琴键对应不同鼓件{}；没有采样的键位会播放最接近 C4 的那个鼓件，音高无意义。",
                pitches.len(),
                name(lo),
                name(hi),
                if names.is_empty() { String::new() } else { format!("（{}）", names.join("、")) }
            );
            m.warn = true;
            m
        };
    }

    if pitches.len() == 1 {
        let root = pitches[0];
        let [lo, hi] = suggested.unwrap_or([root - 7, root + 7]);
        let mut m = PitchMap::empty("single", "单采样");
        let mut keys = vec![KEY_FAR; 128];
        for k in lo.max(0)..=hi.min(127) {
            keys[k as usize] = if k == root { KEY_NATIVE } else { KEY_NEAR };
        }
        m.keys = keys;
        m.sample_pitches = pitches.clone();
        m.coverage = Some([root, root]);
        m.suggested = Some([lo, hi]);
        m.root = Some(root);
        m.max_stretch = (hi - root).abs().max((root - lo).abs());
        m.max_stretch_all = nearest(&pitches, 0).max(nearest(&pitches, 127));
        m.note = format!(
            "单采样音色：只有 {}（{}）一个采样，钢琴卷帘上其它琴键都由它变速移调得到，偏离越远音色越失真（建议范围外最多 ±{} 半音）；建议只在 {}–{} 内写音符。",
            name(root), root, m.max_stretch_all, name(lo), name(hi)
        );
        m.warn = true;
        return m;
    }

    let lo = *pitches.first().unwrap();
    let hi = *pitches.last().unwrap();
    let max_gap = pitches.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0);
    let [a, b] = suggested.unwrap_or([lo, hi]);
    let (s_lo, s_hi) = (a.min(b), a.max(b));
    let mut keys = vec![KEY_FAR; 128];
    for k in 0..128i64 {
        let d = nearest(&pitches, k);
        keys[k as usize] = if d <= 2 { KEY_NATIVE } else if d <= 7 { KEY_NEAR } else { KEY_FAR };
    }
    let mut m = PitchMap {
        // 采样间距 ≤ 8 半音且覆盖 ≥ 3 个八度 → 全程覆盖（GM 音源的典型多层采样）；
        // 每八度只有 3 个采样的 phonk / techno 或音域很窄的音色算稀疏
        kind: if max_gap <= 8 && hi - lo >= 36 { "full" } else { "sparse" }.into(),
        label: if max_gap <= 8 && hi - lo >= 36 { "全程覆盖" } else { "稀疏采样" }.into(),
        note: String::new(),
        sample_pitches: pitches.clone(),
        coverage: Some([lo, hi]),
        suggested: Some([s_lo, s_hi]),
        root: None,
        max_stretch: (s_lo..=s_hi).map(|k| nearest(&pitches, k)).max().unwrap_or(0),
        max_stretch_all: (0..=127).map(|k| nearest(&pitches, k)).max().unwrap_or(0),
        keys,
        warn: false,
    };
    let outside = (0..=127).filter(|k| *k < s_lo || *k > s_hi).map(|k| nearest(&pitches, k)).max().unwrap_or(0);
    if m.kind == "full" {
        m.note = format!(
            "{} 个采样覆盖 {}–{}，范围内最多移调 {} 半音{}。",
            pitches.len(),
            name(lo),
            name(hi),
            m.max_stretch,
            if outside > 0 { format!("；范围外的琴键从最近采样移调，最多 ±{outside} 半音，音色会失真") } else { String::new() }
        );
    } else {
        m.note = format!(
            "稀疏采样：{} 个采样只覆盖 {}–{}（每约 {} 半音一个），范围内也有移调（最多 {} 半音）；范围外的琴键从最近采样移调，最多 ±{} 半音，音色会明显失真。建议只在 {}–{} 内写音符。",
            pitches.len(),
            name(lo),
            name(hi),
            max_gap,
            m.max_stretch,
            outside,
            name(s_lo),
            name(s_hi)
        );
        m.warn = outside > 0 || max_gap > 8;
    }
    m
}

/// 内置合成音色 / 鼓组的图谱
pub fn for_synth(inst: &crate::theory::Instrument) -> PitchMap {
    if inst.drums {
        let mut m = PitchMap::empty("kit", "鼓组");
        let mut keys = vec![KEY_SAME; 128];
        for (k, _) in crate::theory::DRUM_KEYS {
            keys[*k as usize] = KEY_KIT;
        }
        m.keys = keys;
        m.suggested = Some([inst.range.0, inst.range.1]);
        let names: Vec<String> = crate::theory::DRUM_KEYS.iter().map(|(k, n)| format!("{k} {n}")).collect();
        m.note = format!("鼓组：不同琴键对应不同鼓件（{}）；音高无意义，不要把它当旋律乐器写。", names.join("、"));
        m.warn = true;
        return m;
    }
    let (lo, hi) = inst.range;
    let mut keys = vec![KEY_FAR; 128];
    for k in lo.max(0)..=hi.min(127) {
        keys[k as usize] = KEY_NATIVE;
    }
    for k in 0..128i64 {
        if keys[k as usize] != KEY_NATIVE && (k < lo && lo - k <= 12 || k > hi && k - hi <= 12) {
            keys[k as usize] = KEY_NEAR;
        }
    }
    PitchMap {
        kind: "synth".into(),
        label: "合成音色".into(),
        note: format!("合成音色：全部琴键都能发声，建议音域 {}–{}。", name(lo), name(hi)),
        sample_pitches: Vec::new(),
        coverage: None,
        suggested: Some([lo, hi]),
        root: None,
        max_stretch: 0,
        max_stretch_all: 0,
        keys,
        warn: false,
    }
}

/// 任意音色 ID（采样音色优先，其次内置合成音色；未知返回 None）
pub fn for_inst(id: &str) -> Option<PitchMap> {
    if let Some(b) = crate::timbres::installed() {
        if let Some(t) = b.get(id) {
            return Some(for_timbre(&t));
        }
    }
    crate::theory::instrument(id).map(for_synth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timbres::{Timbre, TimbreSample};

    fn sample(pitch: i64) -> TimbreSample {
        TimbreSample { pitch, file: format!("{pitch}.mp3"), peak: 1.0, ..Default::default() }
    }

    #[test]
    fn one_shot_drum_plays_same_everywhere() {
        let t = Timbre { id: "fnk_kick".into(), is_drum: true, samples: vec![sample(36)], ..Default::default() };
        let m = for_timbre(&t);
        assert_eq!(m.kind, "one_shot");
        assert!(m.warn);
        assert!(m.keys.iter().all(|&k| k == KEY_SAME));
        assert!(m.note.contains("所有琴键播放的是同一个声音"), "{}", m.note);
        assert!(m.note.contains("36"));
    }

    #[test]
    fn single_sample_pitched_marks_root_and_zone() {
        let t = Timbre {
            id: "test_single_bass".into(),
            is_drum: false,
            recommended_range: vec![19, 33],
            samples: vec![sample(26)],
            ..Default::default()
        };
        let m = for_timbre(&t);
        assert_eq!(m.kind, "single");
        assert_eq!(m.root, Some(26));
        assert_eq!(m.key(26), KEY_NATIVE);
        assert_eq!(m.key(33), KEY_NEAR);
        assert_eq!(m.key(60), KEY_FAR);
        assert_eq!(m.max_stretch, 7);
        assert!(m.note.contains("D1"), "{}", m.note);
    }

    #[test]
    fn sparse_phonk_bell_warns_about_transposition() {
        let t = Timbre {
            id: "phk_bell".into(),
            is_drum: false,
            recommended_range: vec![60, 84],
            samples: vec![sample(60), sample(72), sample(84)],
            ..Default::default()
        };
        let m = for_timbre(&t);
        assert_eq!(m.kind, "sparse");
        assert_eq!(m.coverage, Some([60, 84]));
        assert_eq!(m.key(66), KEY_NEAR, "两个采样中间是移调");
        assert_eq!(m.key(72), KEY_NATIVE);
        assert_eq!(m.key(96), KEY_FAR);
        assert!(m.warn);
        assert!(m.note.contains("稀疏采样"), "{}", m.note);
    }

    #[test]
    fn full_piano_has_no_warning() {
        let pitches = [24, 28, 32, 38, 42, 46, 50, 56, 60, 64, 68, 74, 78, 82, 86, 92, 96, 100];
        let t = Timbre { id: "gm_piano".into(), is_drum: false, recommended_range: vec![24, 100], samples: pitches.iter().map(|p| sample(*p)).collect(), ..Default::default() };
        let m = for_timbre(&t);
        assert_eq!(m.kind, "full");
        assert!(!m.warn);
        assert_eq!(m.key(60), KEY_NATIVE);
        assert_eq!(m.key(63), KEY_NATIVE, "间距 4 半音以内都在 2 半音采样距离内");
        assert_eq!(m.key(22), KEY_NATIVE, "覆盖范围外 2 半音仍离采样 ≤ 2 半音");
        assert_eq!(m.key(18), KEY_NEAR, "覆盖范围外 6 半音是轻微移调");
        assert_eq!(m.key(0), KEY_FAR);
        assert_eq!(m.out_of_zone([60, 64, 67]), 0);
        assert_eq!(m.out_of_zone([60, 110]), 1);
    }

    #[test]
    fn synth_kit_marks_gm_keys() {
        let m = for_synth(crate::theory::instrument("drums").unwrap());
        assert_eq!(m.kind, "kit");
        assert_eq!(m.key(36), KEY_KIT);
        assert_eq!(m.key(38), KEY_KIT);
        assert_eq!(m.key(60), KEY_SAME);
        assert!(m.note.contains("底鼓"));
        let p = for_synth(crate::theory::instrument("piano").unwrap());
        assert_eq!(p.kind, "synth");
        assert_eq!(p.key(60), KEY_NATIVE);
        assert_eq!(p.key(30), KEY_NEAR, "建议音域外 10 半音内算轻微");
        assert_eq!(p.key(0), KEY_FAR);
        assert_eq!(for_inst("piano").map(|m| m.kind), Some("synth".into()));
        assert!(for_inst("不存在的音色").is_none());
    }

    #[test]
    fn silent_when_no_playable_sample() {
        let mut s = sample(60);
        s.peak = 0.0;
        let t = Timbre { id: "x".into(), is_drum: false, samples: vec![s], ..Default::default() };
        let m = for_timbre(&t);
        assert_eq!(m.kind, "silent");
        assert!(m.warn);
    }
}

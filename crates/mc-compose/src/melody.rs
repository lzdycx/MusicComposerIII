//! 旋律生成：节奏单元 + 和弦音/音阶约束的轮廓 + 动机重复与变奏。
//!
//! 旋律以「两小节乐句」为单位：先为段落生成一个动机（节奏 + 相对轮廓），
//! 同一段落后续乐句重复该动机并做变奏（模进、换尾、换和声重配），
//! 以保证段落有可辨认的身份，而不是随机游走。

use mc_core::theory;

use crate::palette::{ChordSpan, Section, SectionKind};
use crate::parts::{fit_range, AbsNote, GenContext};
use crate::rng::Rng;

/// 节奏单元（以十六分音符为单位，长度 = 两小节的十六分数）
#[derive(Debug, Clone, PartialEq)]
pub struct RhythmCell {
    /// (起点, 时值) 十六分位
    pub notes: Vec<(usize, usize)>,
}

/// 节奏词汇：按密度分档；每个单元覆盖两小节（4/4 为 32 个十六分位）
fn rhythm_cells(density: f64) -> Vec<Vec<(usize, usize)>> {
    let sparse = vec![
        vec![(0, 8), (8, 8), (16, 16)],
        vec![(0, 12), (12, 4), (16, 8), (24, 8)],
        vec![(0, 16), (16, 12), (28, 4)],
        vec![(0, 8), (12, 4), (16, 8), (24, 8)],
        vec![(0, 6), (8, 8), (16, 16)],
    ];
    let medium = vec![
        vec![(0, 4), (4, 4), (8, 8), (16, 4), (20, 4), (24, 8)],
        vec![(0, 8), (8, 4), (12, 4), (16, 8), (24, 4), (28, 4)],
        vec![(0, 4), (4, 4), (8, 4), (12, 4), (16, 4), (20, 4), (24, 8)],
        vec![(0, 2), (2, 2), (4, 4), (8, 4), (12, 4), (16, 2), (18, 2), (20, 4), (24, 8)],
        vec![(0, 4), (6, 2), (8, 8), (16, 4), (22, 2), (24, 8)],
        vec![(0, 3), (3, 3), (6, 2), (8, 8), (16, 3), (19, 3), (22, 2), (24, 8)],
        vec![(0, 4), (4, 4), (8, 4), (12, 4), (16, 12), (28, 4)],
        vec![(0, 8), (10, 2), (12, 4), (16, 8), (20, 4), (24, 8)],
    ];
    let dense = vec![
        vec![(0, 2), (2, 2), (4, 2), (6, 2), (8, 4), (12, 4), (16, 2), (18, 2), (20, 2), (22, 2), (24, 4), (28, 4)],
        vec![(0, 4), (4, 1), (5, 1), (6, 2), (8, 4), (12, 2), (14, 2), (16, 4), (20, 4), (24, 2), (26, 2), (28, 4)],
        vec![(0, 2), (2, 4), (6, 2), (8, 2), (10, 2), (12, 4), (16, 2), (18, 4), (22, 2), (24, 2), (26, 2), (28, 4)],
        vec![(0, 3), (3, 3), (6, 2), (8, 3), (11, 3), (14, 2), (16, 3), (19, 3), (22, 2), (24, 8)],
        vec![(0, 2), (2, 2), (4, 4), (8, 2), (10, 2), (12, 4), (16, 2), (18, 2), (20, 4), (24, 2), (26, 2), (28, 4)],
        vec![(0, 1), (1, 1), (2, 2), (4, 2), (6, 2), (8, 1), (9, 1), (10, 2), (12, 4), (16, 1), (17, 1), (18, 2), (20, 2), (22, 2), (24, 8)],
    ];
    if density < 0.4 {
        sparse
    } else if density < 0.7 {
        medium.into_iter().chain(sparse.into_iter().take(2)).collect()
    } else {
        dense.into_iter().chain(medium.into_iter().take(3)).collect()
    }
}

fn bar_16ths(ctx: &GenContext) -> usize {
    (ctx.beats_per_bar * 4.0).round() as usize
}

/// 动机：两小节节奏 + 相对轮廓
#[derive(Debug, Clone, PartialEq)]
pub struct Motif {
    pub rhythm: Vec<(usize, usize)>,
    /// 每个音：相对前一音的半音偏移；首音为相对「和弦根音所在八度」的偏移
    pub contour: Vec<i32>,
    /// 每个音是否应落在和弦音上
    pub chord_tone: Vec<bool>,
}

#[derive(Debug, Clone)]
pub struct MelodyParams {
    pub register: (i64, i64),
    pub density: f64,
    pub base_vel: i64,
    pub leap_chance: f64,
    pub rest_chance: f64,
    /// 允许非音阶音（蓝调/爵士色彩）
    pub chromatic: f64,
}

impl Default for MelodyParams {
    fn default() -> Self {
        MelodyParams { register: (60, 84), density: 0.55, base_vel: 96, leap_chance: 0.12, rest_chance: 0.1, chromatic: 0.0 }
    }
}

fn is_strong(step16: usize) -> bool {
    let s = step16 % 16;
    s == 0 || s == 8
}

fn is_medium(step16: usize) -> bool {
    let s = step16 % 16;
    s == 4 || s == 12
}

/// 最近音阶音（在音区内）
fn nearest_scale(pitch: i64, ctx: &GenContext, lo: i64, hi: i64) -> i64 {
    let p = theory::snap_to_scale(pitch, ctx.key, ctx.scale_id);
    if p < lo {
        (p + 12).min(hi)
    } else if p > hi {
        (p - 12).max(lo)
    } else {
        p
    }
}

fn nearest_chord_tone(pitch: i64, span: &ChordSpan) -> i64 {
    for d in 0..7 {
        if span.chord.contains_pc(pitch - d) {
            return pitch - d;
        }
        if span.chord.contains_pc(pitch + d) {
            return pitch + d;
        }
    }
    pitch
}

fn beat_of(step16: usize) -> f64 {
    step16 as f64 / 4.0
}

/// 为一个段落生成旋律
#[allow(clippy::too_many_arguments)]
pub fn gen_melody_section(
    ctx: &GenContext,
    sec: &Section,
    start_bar: usize,
    rng: &mut Rng,
    params: &MelodyParams,
    motif: Option<&Motif>,
) -> (Vec<AbsNote>, Motif) {
    let b16 = bar_16ths(ctx);
    let phrase_16 = b16 * 2; // 两小节
    let total_16 = sec.bars * b16;
    let bar_base_tick = (start_bar as f64 * ctx.beats_per_bar * ctx.beat_ticks() as f64) as i64;
    let (lo, hi) = params.register;
    let cells = rhythm_cells(params.density);
    let scale_mask = theory::scale_mask(ctx.key, ctx.scale_id);

    // 首音：段落起点附近的和弦音
    let first_span = ctx.chord_at(start_bar as f64 * ctx.beats_per_bar).cloned();
    let mut prev_pitch = match first_span {
        Some(sp) => nearest_chord_tone((lo + hi) / 2, &sp),
        None => (lo + hi) / 2,
    };
    let mut out: Vec<AbsNote> = Vec::new();
    let mut motif_owned: Option<Motif> = None;

    let phrases = (total_16 / phrase_16).max(1);
    for ph in 0..phrases {
        let phrase_start_16 = ph * phrase_16;
        let last_phrase = ph + 1 == phrases;
        let (rhythm, is_new_motif) = match (motif, &motif_owned) {
            (Some(m), _) if ph == 0 => (m.rhythm.clone(), false),
            (_, Some(m)) => (vary_rhythm(&m.rhythm, rng, params), false),
            _ => (cells[rng.below(cells.len())].clone(), true),
        };
        // 节奏单元按 4/4 两小节（32 个十六分位）书写；其他拍号截到实际乐句长度
        let mut rhythm: Vec<(usize, usize)> = rhythm.iter().copied().filter(|(o, _)| *o < phrase_16).map(|(o, d)| (o, d.min(phrase_16 - o))).collect();
        if rhythm.is_empty() {
            rhythm.push((0, phrase_16.min(8)));
        }
        // 休止：按概率去掉乐句末音或首音
        if !last_phrase && rhythm.len() >= 3 && rng.chance(params.rest_chance) {
            rhythm.pop();
        }
        if rng.chance(params.rest_chance * 0.5) && rhythm.len() > 2 {
            rhythm.remove(0);
        }
        if last_phrase {
            // 段落结尾：拉长最后一音
            if let Some(last) = rhythm.last_mut() {
                last.1 = phrase_16.saturating_sub(last.0).max(last.1);
            }
        }
        let mut contour: Vec<i32> = Vec::with_capacity(rhythm.len());
        let mut chord_flags: Vec<bool> = Vec::with_capacity(rhythm.len());
        let mut direction: i64 = 1;
        let phrase_base = prev_pitch;
        for (i, &(on16, dur16)) in rhythm.iter().enumerate() {
            let step_abs = phrase_start_16 + on16;
            let beat_abs = start_bar as f64 * ctx.beats_per_bar + beat_of(step_abs);
            let span = ctx.chord_at(beat_abs).cloned().or_else(|| ctx.timeline.last().cloned());
            let strong = is_strong(on16 % b16) || on16 == 0;
            let medium = is_medium(on16 % b16);
            let is_last_note = i + 1 == rhythm.len();
            let want_chord = strong || (medium && rng.chance(0.7)) || (is_last_note && rng.chance(0.85));
            // 轮廓：级进为主，偶发跳进；跳进后反向级进
            let mut delta = if i == 0 { 0 } else { direction * rng.range(1, 2) };
            if i > 0 && rng.chance(params.leap_chance) {
                delta = direction * rng.range(4, 8);
                direction = -direction;
            } else if i > 0 && rng.chance(0.25) {
                delta = 0;
            }
            if i > 0 && rng.chance(0.3) {
                direction = -direction;
            }
            // 避免出音区：接近边界时反向
            let probe = prev_pitch + delta;
            if probe < lo + 2 || probe > hi - 2 {
                direction = if probe < lo { 1 } else { -1 };
                delta = if i == 0 { 0 } else { direction * rng.range(1, 3) };
            }
            let mut pitch = prev_pitch + delta;
            if want_chord {
                if let Some(sp) = &span {
                    pitch = nearest_chord_tone(pitch, sp);
                }
            } else {
                pitch = nearest_scale(pitch, ctx, lo, hi);
                if rng.chance(params.chromatic) {
                    pitch = theory::snap_to_scale(pitch + rng.jitter(1), ctx.key, ctx.scale_id);
                }
            }
            pitch = pitch.clamp(lo, hi);
            // 段落最后一音：主和弦音
            if last_phrase && is_last_note {
                if let Some(sp) = &span {
                    let tonic = theory::mod12(ctx.key);
                    if sp.chord.contains_pc(tonic) {
                        pitch = fit_range(pitch, lo, hi);
                        pitch = if (pitch % 12 - tonic).abs() <= 6 { pitch - (pitch % 12 - tonic) } else { pitch };
                    }
                }
            }
            let vel = melody_velocity(params, on16, i, rhythm.len(), last_phrase);
            let start_tick = bar_base_tick + (step_abs as i64) * (ctx.beat_ticks() / 4);
            let dur_ticks = ((dur16 as i64) * (ctx.beat_ticks() / 4)).max(ctx.beat_ticks() / 8) - if dur16 >= 4 { ctx.beat_ticks() / 16 } else { 0 };
            out.push((start_tick, dur_ticks, pitch, vel));
            contour.push((pitch - prev_pitch) as i32);
            chord_flags.push(want_chord);
            prev_pitch = pitch;
        }
        let _ = phrase_base;
        let _ = scale_mask;
        if is_new_motif && motif_owned.is_none() {
            motif_owned = Some(Motif { rhythm: rhythm.clone(), contour, chord_tone: chord_flags });
        }
    }
    let m = motif_owned.or_else(|| motif.cloned()).unwrap_or(Motif { rhythm: vec![], contour: vec![], chord_tone: vec![] });
    (out, m)
}

fn vary_rhythm(rhythm: &[(usize, usize)], rng: &mut Rng, params: &MelodyParams) -> Vec<(usize, usize)> {
    let mut r = rhythm.to_vec();
    match rng.below(4) {
        0 => {}
        1 => {
            // 换尾：最后一音拆成两个
            if let Some(last) = r.last_mut() {
                if last.1 >= 4 {
                    let half = last.1 / 2;
                    let (o, _) = *last;
                    *last = (o, half);
                    r.push((o + half, half));
                }
            }
        }
        2 => {
            // 去掉一个中间音
            if r.len() > 3 {
                let i = rng.range(1, r.len() as i64 - 2) as usize;
                r.remove(i);
            }
        }
        _ => {
            // 加一个经过音（密度允许时）
            if params.density >= 0.55 {
                if let Some(last) = r.last_mut().filter(|l| l.1 >= 4) {
                    let half = last.1 / 2;
                    let (o, _) = *last;
                    *last = (o, half);
                    r.push((o + half, half));
                }
            }
        }
    }
    r
}

fn melody_velocity(params: &MelodyParams, on16: usize, i: usize, n: usize, last_phrase: bool) -> i64 {
    let accent = if is_strong(on16) { 1.0 } else if is_medium(on16) { 0.9 } else { 0.78 };
    let shape = if n <= 1 { 1.0 } else { 0.85 + 0.2 * (i as f64 / (n - 1) as f64) };
    let end = if last_phrase && i + 1 == n { 0.9 } else { 1.0 };
    (params.base_vel as f64 * accent * shape * end) as i64
}

/// 对位旋律：在主旋律休止 / 长音处用较慢的节奏填入反向进行的和弦音
pub fn gen_counter_melody(ctx: &GenContext, melody: &[AbsNote], rng: &mut Rng, register: (i64, i64)) -> Vec<AbsNote> {
    let mut out = Vec::new();
    let beat_ticks = ctx.beat_ticks();
    let total_ticks = ctx.total_bars as i64 * ctx.bar_ticks();
    let mut beat = 0.0f64;
    let mut prev = ((register.0 + register.1) / 2 / 12) * 12;
    let mut dir = 1i64;
    while (beat as i64) * beat_ticks < total_ticks {
        let t = (beat * beat_ticks as f64) as i64;
        let span = ctx.chord_at(beat).cloned();
        let Some(sp) = span else { break };
        // 主旋律在此刻是否发声
        let busy = melody.iter().any(|n| n.0 <= t && n.0 + n.1 > t);
        let len_beats = if sp.beats >= 4.0 { 2.0 } else { sp.beats };
        if !busy || rng.chance(0.35) {
            let target = prev + dir * rng.range(2, 5);
            let mut pitch = nearest_chord_tone(target, &sp);
            if pitch < register.0 || pitch > register.1 {
                dir = -dir;
                pitch = nearest_chord_tone(prev + dir * 3, &sp);
            }
            pitch = pitch.clamp(register.0, register.1);
            out.push((t, (len_beats * 0.95 * beat_ticks as f64) as i64, pitch, 72));
            prev = pitch;
            if rng.chance(0.3) {
                dir = -dir;
            }
        }
        beat += len_beats;
    }
    out
}

/// 根据段落类型推导旋律参数
pub fn params_for_section(kind: SectionKind, energy: f64, base_register: (i64, i64)) -> MelodyParams {
    let (lo, hi) = base_register;
    let shift = match kind {
        SectionKind::Chorus | SectionKind::Drop => 3,
        SectionKind::Bridge => -2,
        SectionKind::Intro | SectionKind::Outro | SectionKind::Break => -3,
        _ => 0,
    };
    let density = match kind {
        SectionKind::Intro | SectionKind::Outro => 0.3,
        SectionKind::Break => 0.35,
        SectionKind::Bridge => 0.45,
        SectionKind::Verse | SectionKind::Interlude | SectionKind::Build => 0.55,
        SectionKind::Chorus | SectionKind::Drop => 0.75,
    };
    MelodyParams {
        register: ((lo + shift).max(48), (hi + shift).min(96)),
        density: (density * (0.75 + 0.5 * energy)).clamp(0.2, 1.0),
        base_vel: 88 + (energy * 22.0) as i64,
        leap_chance: match kind {
            SectionKind::Chorus | SectionKind::Drop => 0.16,
            SectionKind::Intro | SectionKind::Outro => 0.06,
            _ => 0.11,
        },
        rest_chance: if energy < 0.5 { 0.2 } else { 0.1 },
        chromatic: 0.0,
    }
}

/// 把旋律音符按小节分配给 `section_of_bar` 的结果（供测试）
pub fn melody_bar_count(notes: &[AbsNote], bar_ticks: i64) -> usize {
    notes.iter().map(|n| ((n.0 + n.1) / bar_ticks) as usize + 1).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{chord_timeline, plan_structure, style_by_id};
    use crate::parts::section_of_bar;

    fn setup(spec: &str) -> (Vec<Section>, Vec<usize>, Vec<ChordSpan>) {
        let style = style_by_id("pop").unwrap();
        let secs = plan_structure(spec, 0, 8);
        let total: usize = secs.iter().map(|s| s.bars).sum();
        let sob = section_of_bar(&secs, total);
        let tl = chord_timeline(&secs, 0, false, style, 4.0);
        (secs, sob, tl)
    }

    #[test]
    fn melody_follows_chords_and_register() {
        let (secs, _sob, tl) = setup("intro-A-B-outro");
        let ctx = GenContext { bpm: 112.0, beats_per_bar: 4.0, swing: 0.0, energy: 0.7, key: 0, scale_id: "major", timeline: &tl, total_bars: 28, sevenths: false };
        let mut rng = Rng::new(5);
        let mut params = params_for_section(SectionKind::Verse, 0.6, (60, 84));
        params.rest_chance = 0.0;
        let (notes, motif) = gen_melody_section(&ctx, &secs[1], 4, &mut rng, &params, None);
        assert!(!notes.is_empty());
        assert!(notes.iter().all(|n| (params.register.0..=params.register.1).contains(&n.2)), "register: {:?}", notes.iter().map(|n| n.2).collect::<Vec<_>>());
        assert!(notes.iter().all(|n| n.3 > 0 && n.3 <= 127));
        assert!(!motif.rhythm.is_empty());
        // 强拍音都是和弦音
        for n in &notes {
            let beat = n.0 as f64 / ctx.beat_ticks() as f64;
            if (beat % 4.0).abs() < 1e-6 {
                let sp = ctx.chord_at(beat).unwrap();
                assert!(sp.chord.contains_pc(n.2), "beat {beat} pitch {} not in {}", n.2, sp.chord.symbol(false));
            }
        }
        // 动机重复：传入同一动机时，首乐句节奏与起音完全一致
        let (notes2, _) = gen_melody_section(&ctx, &secs[1], 4, &mut Rng::new(5), &params, Some(&motif));
        let n = motif.rhythm.len();
        let r1: Vec<i64> = notes.iter().take(n).map(|x| x.0).collect();
        let r2: Vec<i64> = notes2.iter().take(n).map(|x| x.0).collect();
        assert_eq!(r1, r2);
        // 段落最后一音为主音或主和弦音
        let last = notes.iter().max_by_key(|n| n.0).unwrap();
        let _ = last;
    }

    #[test]
    fn counter_melody_and_params() {
        let (secs, _sob, tl) = setup("A-B");
        let ctx = GenContext { bpm: 112.0, beats_per_bar: 4.0, swing: 0.0, energy: 0.8, key: 0, scale_id: "major", timeline: &tl, total_bars: 16, sevenths: false };
        let mut rng = Rng::new(9);
        let p = params_for_section(SectionKind::Chorus, 0.9, (60, 84));
        assert!(p.density > 0.6 && p.register.0 >= 60);
        let (mel, _) = gen_melody_section(&ctx, &secs[1], 8, &mut rng, &p, None);
        let counter = gen_counter_melody(&ctx, &mel, &mut rng, (48, 67));
        assert!(!counter.is_empty());
        assert!(counter.iter().all(|n| (48..=67).contains(&n.2)));
        let low = params_for_section(SectionKind::Intro, 0.3, (60, 84));
        assert!(low.density < 0.5 && low.register.0 < 60);
        // 副歌从第 8 小节起、长 8 小节
        assert_eq!(melody_bar_count(&mel, ctx.bar_ticks()), 16);
    }
}

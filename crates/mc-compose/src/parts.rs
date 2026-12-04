//! 声部生成器：鼓、低音、和弦伴奏、铺底、琶音。输入统一为 [`GenContext`]，输出绝对 tick 音符。

use mc_core::theory::{self, Chord};

use crate::palette::{chord_at, ChordSpan, Section, SectionKind};
use crate::rhythm::{drum_pattern, FILLS};
use crate::rng::Rng;

/// 绝对 tick 音符：(起始, 长度, 音高, 力度)
pub type AbsNote = (i64, i64, i64, i64);

#[derive(Debug, Clone)]
pub struct GenContext<'a> {
    pub bpm: f64,
    pub beats_per_bar: f64,
    pub swing: f64,
    pub energy: f64,
    pub key: i64,
    pub scale_id: &'a str,
    pub timeline: &'a [ChordSpan],
    pub total_bars: usize,
    pub sevenths: bool,
}

impl<'a> GenContext<'a> {
    /// 一拍（四分音符）的 tick 数
    pub fn beat_ticks(&self) -> i64 {
        mc_core::theory::PPQ
    }

    pub fn bar_ticks(&self) -> i64 {
        (self.beat_ticks() as f64 * self.beats_per_bar) as i64
    }

    /// 拍 → 绝对 tick，带摇摆延迟（反拍八分音符延后 swing × 八分音符时值）
    pub fn tick_at(&self, beat: f64) -> i64 {
        let bt = self.beat_ticks() as f64;
        let mut t = beat * bt;
        let eighths = beat * 2.0;
        if self.swing > 0.0 && (eighths - eighths.round()).abs() < 1e-6 && (eighths.round() as i64).rem_euclid(2) == 1 {
            t += self.swing * bt / 2.0;
        }
        t.round() as i64
    }

    pub fn beats_to_ticks(&self, beats: f64) -> i64 {
        (beats * self.beat_ticks() as f64).round() as i64
    }

    pub fn chord_at(&self, beat: f64) -> Option<&'a ChordSpan> {
        chord_at(self.timeline, beat)
    }

    /// 段落能量 0..1 的通用力度映射
    pub fn vel(&self, base: i64, scale: f64) -> i64 {
        ((base as f64 * scale * (0.72 + 0.38 * self.energy)) as i64).clamp(20, 127)
    }
}

pub fn in_scale(scale_id: &str, key: i64, pitch: i64) -> bool {
    theory::scale_mask(key, scale_id)[theory::mod12(pitch) as usize]
}

// ---------------------------------------------------------------------------
// 和弦配置（声部连接）
// ---------------------------------------------------------------------------

/// 为和弦找一个 3–4 音配置：低音声部为根音，上方声部各取距前一配置最近的三 / 五 / 七音，
/// 全部落在 `floor..=ceiling`，并与前一配置保持最小移动。
pub fn voice_chord(prev: Option<&[i64]>, chord: &Chord, floor: i64, ceiling: i64, size: usize) -> Vec<i64> {
    let pcs = chord.pitch_classes();
    let size = size.min(pcs.len()).max(1).min(4);
    // 低音：根音，靠近前一配置的低音（无前配置时取 floor 以上最近的根音）
    let bass = {
        let base = prev.and_then(|p| p.first()).copied().unwrap_or(floor);
        let mut best = base;
        let mut best_d = i64::MAX;
        for c in (base - 12)..=(base + 12) {
            if theory::mod12(c) == chord.root {
                let d = (c - base).abs();
                if d < best_d {
                    best = c;
                    best_d = d;
                }
            }
        }
        // 低音至少留出一个八度的上方空间
        fit_range(best, floor, ceiling - 12)
    };
    let mut voices = vec![bass];
    for i in 1..size {
        let pc = pcs[i % pcs.len()];
        let cand = match prev.and_then(|p| p.get(i)).or_else(|| prev.and_then(|p| p.last())) {
            Some(pv) => {
                let mut best = *pv;
                let mut best_d = i64::MAX;
                for c in (floor + 1)..=ceiling {
                    if theory::mod12(c) == pc {
                        let d = (c - pv).abs();
                        if d < best_d {
                            best = c;
                            best_d = d;
                        }
                    }
                }
                best
            }
            None => fit_range(bass + chord.kind.intervals[i % chord.kind.intervals.len()], floor + 1, ceiling),
        };
        // 保持在低音之上并维持音级（按八度移动）
        let mut c = cand;
        while c <= bass && c + 12 <= ceiling {
            c += 12;
        }
        while c > ceiling && c - 12 > bass {
            c -= 12;
        }
        if c <= bass || c > ceiling {
            continue;
        }
        // 与已有声部相同时上移一个八度
        while voices.contains(&c) && c + 12 <= ceiling {
            c += 12;
        }
        if voices.contains(&c) {
            continue;
        }
        voices.push(c);
    }
    voices.sort();
    voices
}

/// 把音高夹到音区内（按八度）
pub fn fit_range(pitch: i64, lo: i64, hi: i64) -> i64 {
    let mut p = pitch;
    while p < lo {
        p += 12;
    }
    while p > hi {
        p -= 12;
    }
    p
}

// ---------------------------------------------------------------------------
// 鼓
// ---------------------------------------------------------------------------

fn accent_for_step(step: usize) -> f64 {
    match step % 16 {
        0 => 1.0,
        8 => 0.92,
        4 | 12 => 0.88,
        s if s % 4 == 2 => 0.78,
        s if s % 2 == 0 => 0.72,
        _ => 0.6,
    }
}

/// 生成整首鼓轨。`section_of_bar` 给出每小节所属段落。
pub fn gen_drums(ctx: &GenContext, pattern_id: &str, sections: &[Section], section_of_bar: &[usize], rng: &mut Rng) -> Vec<AbsNote> {
    let Some(pat) = drum_pattern(pattern_id) else { return vec![] };
    if pat.lanes.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    let bt = ctx.beat_ticks();
    let sixteenth = bt / 4;
    let steps_per_bar = (ctx.beats_per_bar * 4.0).round() as usize;
    let fill_start = steps_per_bar.saturating_sub(4);
    let bars_per_pattern = pat.steps / 16;
    for bar in 0..ctx.total_bars {
        let si = *section_of_bar.get(bar).unwrap_or(&0);
        let sec = &sections[si];
        let e = sec.energy;
        let bar_tick = (bar as f64 * ctx.beats_per_bar) as i64 * bt;
        let last_bar = bar + 1 == ctx.total_bars;
        let pattern_bar = bar % bars_per_pattern.max(1);
        let is_section_end = section_of_bar.get(bar + 1).map(|next| *next != si).unwrap_or(true);
        let fill = !last_bar && e >= 0.5 && (is_section_end || (bar + 1) % 4 == 0);
        for (key, hits) in &pat.lanes {
            let lane = theory::drum_class_of(*key);
            // 能量过滤：低能量只保留底鼓与轻击类
            if e < 0.35 && !matches!(lane, theory::DrumClass::Kick | theory::DrumClass::Hat | theory::DrumClass::Cymbal) {
                continue;
            }
            if e < 0.2 && matches!(lane, theory::DrumClass::Tom) {
                continue;
            }
            let lane_base = theory::DRUM_KEYS.iter().find(|(k, _)| *k == *key).map(|_| 100).unwrap_or(90);
            for h in hits {
                if h.step / 16 != pattern_bar {
                    continue;
                }
                let step_in_bar = h.step % 16;
                if step_in_bar >= steps_per_bar {
                    continue; // 3/4 等拍号：截掉超出小节的步位
                }
                if fill && step_in_bar >= fill_start && !matches!(lane, theory::DrumClass::Kick) {
                    continue; // 过门时让出最后一拍
                }
                // 低能量时稀疏踩镲
                if e < 0.35 && lane == theory::DrumClass::Hat && step_in_bar % 4 != 0 {
                    continue;
                }
                let mut t = bar_tick + (step_in_bar as i64) * sixteenth;
                if ctx.swing > 0.0 && step_in_bar % 4 == 2 && !matches!(lane, theory::DrumClass::Kick) {
                    t += (ctx.swing * sixteenth as f64 * 2.0) as i64;
                }
                let v = (lane_base as f64 * h.vel * accent_for_step(step_in_bar) * (0.7 + 0.35 * e)) as i64;
                out.push((t, sixteenth / 2, *key, v.clamp(25, 127)));
            }
        }
        if fill {
            let (spec, _) = FILLS[rng.below(FILLS.len())];
            for tok in spec.split(',') {
                let Some((code, rest)) = tok.split_once(':') else { continue };
                let Some(lane) = crate::rhythm::lane_by_code(code) else { continue };
                let (step_s, vel_s) = match rest.split_once('!') {
                    Some((a, b)) => (a, b.parse::<f64>().unwrap_or(1.0)),
                    None => (rest, 1.0),
                };
                let Ok(step) = step_s.parse::<usize>() else { continue };
                let t = bar_tick + (fill_start + step) as i64 * sixteenth;
                let v = (105.0 * vel_s * (0.75 + 0.3 * e)) as i64;
                out.push((t, sixteenth / 2, lane.2, v.clamp(25, 127)));
            }
        }
        // 高能段落起始：吊镲
        if sec.energy >= 0.85 && bar > 0 && section_of_bar.get(bar.saturating_sub(1)).map(|p| *p != si).unwrap_or(true) {
            out.push((bar_tick, bt, 49, 100));
        }
        if last_bar {
            // 收束：底鼓 + 军鼓 + 吊镲同击，贯穿最后一小节
            out.retain(|n| n.0 < bar_tick);
            let bar = steps_per_bar as i64 * sixteenth;
            out.push((bar_tick, bar, 36, 118));
            out.push((bar_tick, bar, 38, 112));
            out.push((bar_tick, bar * 2, 49, 105));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 低音
// ---------------------------------------------------------------------------

pub fn gen_bass(ctx: &GenContext, style: &str, rng: &mut Rng) -> Vec<AbsNote> {
    let mut out = Vec::new();
    let oct = |root: i64, o: i64| theory::mod12(root) + 12 * (o + 1);
    let mut skip_next_first = false;
    let spans: Vec<(usize, ChordSpan)> = ctx.timeline.iter().enumerate().map(|(i, c)| (i, c.clone())).collect();
    for (i, span) in &spans {
        let root = span.chord.root;
        let fifth = theory::mod12(root + 7);
        let start = span.start;
        let beats = span.beats;
        let next = spans.get(i + 1);
        let vel_base = 108.0;
        let short = ctx.beats_to_ticks(0.45);
        match style {
            "rock_eighths" => {
                let eighths = (beats * 2.0) as usize;
                for k in 0..eighths {
                    if k == eighths - 1 && rng.chance(0.12) {
                        continue;
                    }
                    let pitch = match k % 4 {
                        0 => oct(root, 2),
                        2 => oct(root, 2) + if rng.chance(0.3) { 12 } else { 7 },
                        _ => oct(root, 2),
                    };
                    let accent = if k % 2 == 0 { 1.0 } else { 0.8 };
                    out.push((ctx.tick_at(start + k as f64 * 0.5), ctx.beats_to_ticks(0.45), pitch, ctx.vel(vel_base as i64, accent)));
                }
            }
            "walking" => {
                let quarters = beats as usize;
                let scale = theory::scale_by_id(theory::harmony_scale_id(ctx.scale_id)).steps.to_vec();
                for q in 0..quarters {
                    let beat = start + q as f64;
                    let pitch = if q == 0 {
                        oct(root, 2)
                    } else if q == quarters - 1 && next.is_some() {
                        // 走向下一个和弦根音
                        let target = oct(next.unwrap().1.chord.root, 2);
                        let d = target - oct(root, 2);
                        if d.abs() <= 2 { target } else if d > 0 { oct(root, 2) + 1 } else { oct(root, 2) - 1 }
                    } else {
                        let tones = span.chord.pitch_classes();
                        let cand: Vec<i64> = (oct(root, 2) - 2..=oct(root, 2) + 9).filter(|p| tones.contains(&theory::mod12(*p)) || scale.contains(&theory::mod12(*p - ctx.key))).collect();
                        *rng.pick(&cand).unwrap_or(&oct(root, 2))
                    };
                    out.push((ctx.tick_at(beat), ctx.beats_to_ticks(0.9), pitch, ctx.vel(vel_base as i64, if q == 0 { 1.0 } else { 0.85 })));
                }
            }
            "edm_offbeat" => {
                let eighths = (beats * 2.0) as usize;
                for k in 0..eighths {
                    if k % 2 == 1 {
                        out.push((ctx.tick_at(start + k as f64 * 0.5), short, oct(root, 1), ctx.vel(vel_base as i64, 0.95)));
                    } else if k % 4 == 0 {
                        out.push((ctx.tick_at(start + k as f64 * 0.5), ctx.beats_to_ticks(0.4), oct(root, 1), ctx.vel(vel_base as i64, 0.8)));
                    }
                }
            }
            "eight_oh_eight" => {
                let len = ctx.beats_to_ticks(beats * 0.98);
                out.push((ctx.tick_at(start), len, oct(root, 1), ctx.vel(vel_base as i64, 1.0)));
                if beats >= 4.0 && ctx.energy >= 0.6 {
                    out.push((ctx.tick_at(start + 2.5), ctx.beats_to_ticks(0.4), oct(root, 1), ctx.vel(vel_base as i64, 0.75)));
                }
            }
            "funk_syncopated" | "tumbao" => {
                if skip_next_first {
                    skip_next_first = false;
                } else {
                    out.push((ctx.tick_at(start), ctx.beats_to_ticks(if style == "tumbao" { 1.5 } else { 0.45 }), oct(root, 2), ctx.vel(vel_base as i64, 1.0)));
                }
                if style == "tumbao" {
                    out.push((ctx.tick_at(start + 2.5), ctx.beats_to_ticks(1.0), oct(fifth, 2), ctx.vel(vel_base as i64, 0.8)));
                    if let Some((_, n)) = next {
                        out.push((ctx.tick_at(start + beats - 0.5), ctx.beats_to_ticks(0.45), oct(n.chord.root, 2), ctx.vel(vel_base as i64, 0.85)));
                        skip_next_first = true;
                    }
                } else {
                    out.push((ctx.tick_at(start + 1.5), ctx.beats_to_ticks(0.3), oct(root, 2), ctx.vel(vel_base as i64, 0.75)));
                    out.push((ctx.tick_at(start + 2.5), ctx.beats_to_ticks(0.3), oct(root, 3), ctx.vel(vel_base as i64, 0.9)));
                    if rng.chance(0.5) {
                        out.push((ctx.tick_at(start + 3.5), ctx.beats_to_ticks(0.3), oct(fifth, 2), ctx.vel(vel_base as i64, 0.7)));
                    }
                }
            }
            "pad_drone" => {
                out.push((ctx.tick_at(start), ctx.beats_to_ticks(beats * 1.02), oct(root, 1), ctx.vel(86, 1.0)));
                if ctx.energy >= 0.7 {
                    out.push((ctx.tick_at(start), ctx.beats_to_ticks(beats * 1.02), oct(root, 2), ctx.vel(70, 1.0)));
                }
            }
            _ => {
                // pop_root
                let len = ctx.beats_to_ticks(beats * 0.9);
                out.push((ctx.tick_at(start), len, oct(root, 2), ctx.vel(vel_base as i64, 1.0)));
                if beats >= 4.0 && ctx.energy >= 0.5 {
                    out.push((ctx.tick_at(start + 2.0), ctx.beats_to_ticks(1.6), oct(if rng.chance(0.5) { fifth } else { root }, 2), ctx.vel(vel_base as i64, 0.8)));
                }
                if ctx.energy >= 0.6 && beats >= 4.0 {
                    if let Some((_, n)) = next {
                        let target = oct(n.chord.root, 2);
                        let approach = if rng.chance(0.5) { target - 1 } else { target + 1 };
                        out.push((ctx.tick_at(start + beats - 0.5), ctx.beats_to_ticks(0.4), approach, ctx.vel(vel_base as i64, 0.7)));
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 和弦伴奏
// ---------------------------------------------------------------------------

pub fn gen_comping(ctx: &GenContext, style: &str, rng: &mut Rng) -> Vec<AbsNote> {
    let mut out = Vec::new();
    let mut prev: Option<Vec<i64>> = None;
    for span in ctx.timeline {
        let chord = &span.chord;
        let size = if ctx.sevenths && chord.kind.intervals.len() >= 4 { 4 } else { 3 };
        let voicing = voice_chord(prev.as_deref(), chord, 48, 76, size);
        let start = span.start;
        let beats = span.beats;
        let e = ctx.energy;
        let push = |beat: f64, dur: f64, pitch: i64, vel: f64, out: &mut Vec<AbsNote>| {
            // 任何织体都不得越过当前和弦的范围（短和弦如 2 拍时自动裁剪）
            if beat >= start + beats - 1e-9 {
                return;
            }
            let dur = dur.min(start + beats - beat);
            out.push((ctx.tick_at(beat), ctx.beats_to_ticks(dur), pitch, ctx.vel(88, vel)));
        };
        match style {
            "block" => {
                for &p in &voicing {
                    push(start, beats * 0.95, p, 1.0, &mut out);
                }
                if beats >= 4.0 && e >= 0.55 {
                    for &p in &voicing {
                        push(start + 2.0, beats * 0.45, p, 0.8, &mut out);
                    }
                }
            }
            "eighths" | "shuffle" => {
                let n = (beats * 2.0) as usize;
                let acc = [1.0, 0.6, 0.8, 0.6, 0.9, 0.6, 0.8, 0.6];
                for k in 0..n {
                    if e < 0.7 && rng.chance(0.15) {
                        continue;
                    }
                    let a = acc[k % acc.len()];
                    if a < 0.65 && e < 0.5 {
                        continue;
                    }
                    for &p in &voicing {
                        push(start + k as f64 * 0.5, 0.42, p, a, &mut out);
                    }
                }
            }
            "alberti" | "arpeggio_8" => {
                let n = (beats * 2.0) as usize;
                let order: Vec<usize> = if style == "alberti" { vec![0, voicing.len() - 1, 1, voicing.len() - 1] } else { (0..voicing.len()).collect() };
                for k in 0..n {
                    let p = voicing[order[k % order.len()]];
                    push(start + k as f64 * 0.5, 0.48, p, if k % 2 == 0 { 0.95 } else { 0.7 }, &mut out);
                }
            }
            "arpeggio_16" => {
                let n = (beats * 4.0) as usize;
                let len = voicing.len() * 2 - 1;
                for k in 0..n {
                    let idx = k % len;
                    let vi = if idx < voicing.len() { idx } else { len - idx };
                    push(start + k as f64 * 0.25, 0.22, voicing[vi], if k % 4 == 0 { 0.95 } else { 0.6 }, &mut out);
                }
            }
            "offbeat_pluck" => {
                let n = (beats * 2.0) as usize;
                for k in 0..n {
                    if k % 2 == 1 {
                        for &p in &voicing {
                            push(start + k as f64 * 0.5, 0.28, p, 0.9, &mut out);
                        }
                    }
                }
            }
            "om_pah" | "stride" => {
                let root_low = fit_range(chord.root_pitch(2), 40, 55);
                let third_low = fit_range(root_low + chord.kind.intervals.get(1).copied().unwrap_or(4), 40, 60);
                push(start, 0.9, root_low, 1.0, &mut out);
                for &p in &voicing {
                    push(start + 1.0, 0.45, p, 0.75, &mut out);
                }
                if style == "stride" {
                    push(start + 2.0, 0.9, third_low, 0.9, &mut out);
                } else {
                    push(start + 2.0, 0.9, fit_range(root_low + 7, 40, 60), 0.85, &mut out);
                }
                for &p in &voicing {
                    push(start + 3.0, 0.45, p, 0.75, &mut out);
                }
            }
            "montuno" => {
                for k in [0usize, 3, 5, 6] {
                    let mut v = voicing.clone();
                    if k == 5 && v.len() >= 3 {
                        v[0] += 12;
                        if v[0] > 76 {
                            v[0] -= 12;
                        }
                    }
                    for &p in &v {
                        push(start + k as f64 * 0.5, 0.4, p, if k == 0 { 1.0 } else { 0.8 }, &mut out);
                    }
                }
            }
            "sustain_pad" => {
                for &p in &voicing {
                    push(start, beats * 1.02, p, 0.85, &mut out);
                }
            }
            "broken" | "fingerpick" => {
                let n = (beats * 2.0) as usize;
                let idx = [0usize, 2, 1, 2, voicing.len().saturating_sub(1), 2, 1, 2];
                let root_low = fit_range(chord.root_pitch(2), 40, 55);
                for k in 0..n {
                    let (pitch, v) = if style == "fingerpick" && (k == 0 || k == 4) { (root_low, 1.0) } else { (voicing[idx[k % idx.len()].min(voicing.len() - 1)], 0.72) };
                    push(start + k as f64 * 0.5, 0.55, pitch, v, &mut out);
                }
            }
            "riff" => {
                let root_low = fit_range(chord.root_pitch(2), 40, 55);
                let rhythm: Vec<bool> = (0..8).map(|k| k % 2 == 0 || rng.chance(0.6)).collect();
                for (k, on) in rhythm.iter().enumerate() {
                    if !on {
                        continue;
                    }
                    let acc = if k % 2 == 0 { 1.0 } else { 0.75 };
                    for d in [0i64, 12] {
                        push(start + k as f64 * 0.5, 0.35, root_low + d, acc, &mut out);
                    }
                    if e >= 0.7 {
                        push(start + k as f64 * 0.5, 0.35, root_low + 7, acc * 0.8, &mut out);
                    }
                }
            }
            "comp_sync" => {
                let mut positions: Vec<f64> = vec![0.0];
                let pool = [1.5, 2.0, 2.5, 3.0, 3.5];
                for p in pool {
                    if p < beats && rng.chance(0.45) {
                        positions.push(p);
                    }
                }
                if e >= 0.8 && 1.0 < beats {
                    positions.push(1.0);
                }
                positions.sort_by(|a, b| a.partial_cmp(b).unwrap());
                positions.dedup();
                for (i, pos) in positions.iter().enumerate() {
                    let next_pos = positions.get(i + 1).copied().unwrap_or(beats);
                    let dur = (next_pos - pos).min(1.2) * 0.85;
                    let v: Vec<i64> = voicing.iter().copied().take(3).collect();
                    for &p in &v {
                        push(start + pos, dur, p, if i == 0 { 0.9 } else { 0.75 }, &mut out);
                    }
                }
            }
            "sparse_hits" => {
                for &p in &voicing {
                    push(start, beats.min(2.0) * 0.95, p, 0.8, &mut out);
                }
                if let Some(&pos) = rng.pick(&[1.5f64, 2.5, 3.0]).filter(|_| rng.chance(0.5)) {
                    for &p in voicing.iter().skip(1) {
                        push(start + pos, 0.6, p, 0.6, &mut out);
                    }
                }
            }
            "sixteenth_stabs" => {
                let steps = [0usize, 3, 6, 10, 12];
                for (i, s) in steps.iter().enumerate() {
                    if e < 0.6 && i % 2 == 1 {
                        continue;
                    }
                    let p = voicing[voicing.len() - 1 - (i % voicing.len().min(2))];
                    push(start + *s as f64 * 0.25, 0.18, p, if i == 0 { 1.0 } else { 0.7 }, &mut out);
                }
            }
            _ => {
                for &p in &voicing {
                    push(start, beats * 0.95, p, 1.0, &mut out);
                }
            }
        }
        prev = Some(voicing);
    }
    out
}

/// 铺底：持续和弦，四音配置，声部连接
pub fn gen_pad(ctx: &GenContext, rng: &mut Rng) -> Vec<AbsNote> {
    let mut out = Vec::new();
    let mut prev: Option<Vec<i64>> = None;
    for span in ctx.timeline {
        let chord = &span.chord;
        let size = if ctx.sevenths && chord.kind.intervals.len() >= 4 { 4 } else { 3 };
        let voicing = voice_chord(prev.as_deref(), chord, 48, 72, size);
        let breathe = if rng.chance(0.3) { 0.08 } else { 0.0 };
        for &p in &voicing {
            out.push((ctx.tick_at(span.start + breathe), ctx.beats_to_ticks(span.beats * 1.04), p, ctx.vel(62, 1.0)));
        }
        prev = Some(voicing);
    }
    out
}

/// 琶音：rate = 8 或 16；direction: up | down | updown | random
pub fn gen_arp(ctx: &GenContext, rate: u32, direction: &str, rng: &mut Rng) -> Vec<AbsNote> {
    let mut out = Vec::new();
    let mut prev: Option<Vec<i64>> = None;
    let step_beats = 4.0 / rate as f64;
    for span in ctx.timeline {
        let voicing = voice_chord(prev.as_deref(), &span.chord, 55, 84, 4);
        prev = Some(voicing.clone());
        let n = (span.beats / step_beats) as usize;
        let len = voicing.len();
        for k in 0..n {
            let idx = match direction {
                "down" => len - 1 - (k % len),
                "updown" => {
                    let cycle = 2 * len - 2;
                    let i = k % cycle;
                    if i < len { i } else { cycle - i }
                }
                "random" => rng.below(len),
                _ => k % len,
            };
            let pitch = voicing[idx];
            let accent = if (k as f64 * step_beats) % 1.0 < 1e-6 { 1.0 } else { 0.65 };
            out.push((ctx.tick_at(span.start + k as f64 * step_beats), ctx.beats_to_ticks(step_beats * 0.9), pitch, ctx.vel(78, accent)));
        }
    }
    out
}

/// 每小节所属段落索引
pub fn section_of_bar(sections: &[Section], total_bars: usize) -> Vec<usize> {
    let mut v = Vec::with_capacity(total_bars);
    for (i, s) in sections.iter().enumerate() {
        for _ in 0..s.bars {
            if v.len() < total_bars {
                v.push(i);
            }
        }
    }
    while v.len() < total_bars {
        v.push(sections.len().saturating_sub(1));
    }
    v
}

/// 段落起始小节
pub fn section_start_bars(sections: &[Section]) -> Vec<usize> {
    let mut v = Vec::with_capacity(sections.len());
    let mut b = 0;
    for s in sections {
        v.push(b);
        b += s.bars;
    }
    v
}

pub fn is_high_energy(kind: SectionKind) -> bool {
    matches!(kind, SectionKind::Chorus | SectionKind::Drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{chord_timeline, plan_structure, style_by_id, ChordSpan};
    use mc_core::theory::Chord;

    fn ctx<'a>(timeline: &'a [ChordSpan], total_bars: usize, energy: f64) -> GenContext<'a> {
        GenContext { bpm: 110.0, beats_per_bar: 4.0, swing: 0.0, energy, key: 0, scale_id: "major", timeline, total_bars, sevenths: false }
    }

    fn tl() -> Vec<ChordSpan> {
        let style = style_by_id("pop").unwrap();
        let secs = plan_structure("A", 0, 8);
        chord_timeline(&secs, 0, false, style, 4.0)
    }

    #[test]
    fn drums_follow_energy_and_fill() {
        let tl = tl();
        let secs = plan_structure("intro-A", 0, 8);
        let c = ctx(&tl, 12, 0.6);
        let sob = section_of_bar(&secs, 12);
        let mut rng = Rng::new(1);
        let d = gen_drums(&c, "pop_beat", &secs, &sob, &mut rng);
        assert!(!d.is_empty());
        assert!(d.iter().all(|n| n.3 >= 25 && n.3 <= 127));
        // 前奏（前 4 小节）无军鼓
        let intro_has_snare = d.iter().any(|n| n.0 < 4 * c.bar_ticks() && n.2 == 38);
        assert!(!intro_has_snare);
        let full_has_snare = d.iter().any(|n| n.0 >= 4 * c.bar_ticks() && n.2 == 38);
        assert!(full_has_snare);
        // 最后一小节：底鼓 + 军鼓 + 吊镲，长音
        let last = (11 * c.bar_ticks(), 36);
        assert!(d.iter().any(|n| n.0 == last.0 && n.2 == 36 && n.1 >= c.bar_ticks()));
        assert!(gen_drums(&c, "none", &secs, &sob, &mut rng).is_empty());
        // 32 步模板
        let d2 = gen_drums(&ctx(&tl, 4, 0.9), "bossa", &plan_structure("A", 0, 8), &section_of_bar(&plan_structure("A", 0, 8), 4), &mut rng);
        assert!(d2.iter().any(|n| n.2 == 37));
    }

    #[test]
    fn bass_and_comping_stay_in_range() {
        let tl = tl();
        let c = ctx(&tl, 8, 0.7);
        let mut rng = Rng::new(2);
        for style in ["pop_root", "rock_eighths", "walking", "edm_offbeat", "eight_oh_eight", "funk_syncopated", "tumbao", "pad_drone"] {
            let b = gen_bass(&c, style, &mut rng);
            assert!(!b.is_empty(), "{style}");
            assert!(b.iter().all(|n| (24..=60).contains(&n.2)), "{style} range: {:?}", b.iter().map(|n| n.2).collect::<Vec<_>>());
            assert!(b.iter().all(|n| n.0 >= 0 && n.0 < c.bar_ticks() * 9), "{style}: the timeline appends a 9th tonic bar");
        }
        for style in ["block", "eighths", "alberti", "arpeggio_8", "arpeggio_16", "offbeat_pluck", "om_pah", "stride", "montuno", "sustain_pad", "broken", "riff", "comp_sync", "sparse_hits", "sixteenth_stabs", "fingerpick", "shuffle", "unknown"] {
            let ch = gen_comping(&c, style, &mut rng);
            assert!(!ch.is_empty(), "{style}");
            assert!(ch.iter().all(|n| (36..=88).contains(&n.2)), "{style} range: {:?}", ch.iter().map(|n| n.2).collect::<Vec<_>>());
        }
        let pad = gen_pad(&c, &mut rng);
        assert!(pad.iter().all(|n| (48..=72).contains(&n.2)));
        for dir in ["up", "down", "updown", "random"] {
            let a = gen_arp(&c, 8, dir, &mut rng);
            assert!(a.iter().all(|n| (55..=84).contains(&n.2)), "{dir}");
        }
    }

    #[test]
    fn voice_leading_and_swing() {
        let cmaj = Chord::new(0, theory::chord_kind("maj").unwrap());
        let g = Chord::new(7, theory::chord_kind("maj").unwrap());
        let v1 = voice_chord(None, &cmaj, 48, 76, 3);
        assert_eq!(v1, vec![48, 52, 55]);
        let v2 = voice_chord(Some(&v1), &g, 48, 76, 3);
        assert_eq!(v2.len(), 3);
        assert!(v2.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(v2[0] % 12, 7, "lowest voice is the root G");
        assert!(v2.iter().all(|p| g.contains_pc(*p)));
        // 上方声部移到最近的和弦音：移动不超过 7 半音
        let moves: Vec<i64> = v1.iter().zip(v2.iter()).map(|(a, b)| (a - b).abs()).collect();
        assert!(moves.iter().all(|m| *m <= 7), "{moves:?}");
        let g7 = Chord::new(7, theory::chord_kind("dom7").unwrap());
        let v3 = voice_chord(Some(&v2), &g7, 48, 76, 4);
        assert_eq!(v3, vec![55, 59, 62, 65], "adds the seventh F above the previous voicing");
        let timeline = tl();
        let mut c = ctx(&timeline, 2, 0.5);
        c.swing = 0.25;
        assert_eq!(c.tick_at(1.0), c.beat_ticks());
        assert!(c.tick_at(1.5) > c.beat_ticks() * 3 / 2);
        assert_eq!(fit_range(100, 48, 76), 76);
        assert_eq!(fit_range(30, 48, 76), 54);
    }
}

/* ============================================================
   Music Composer III — instruments.js
   内置乐器：全部用 Web Audio 实时合成，无需任何采样文件。
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC;

  MC.INST_CATS = [
    { id: 'keys', name: '键盘' },
    { id: 'strings', name: '弦乐 / 铺底' },
    { id: 'bass', name: '贝斯' },
    { id: 'lead', name: '主音 / 管乐' },
    { id: 'pluck', name: '拨弦' },
    { id: 'drums', name: '打击乐' },
  ];

  /*
   * 合成参数说明
   *   gain  整体音量          decKey 高音衰减更快（钢琴、拨弦类）
   *   env   a 起音 / d 衰减 / s 保持电平 / r 释音（秒）
   *   oscs  振荡器列表：t 波形，h 泛音倍数，d 微分音（音分），g 音量，nofm 不受调频影响
   *   filt  低通滤波：f 基础截止频率，key 随音高变化量，q 共振，amt 包络开合量 (Hz)，dec 包络衰减
   *   vib   颤音：rate 速率 (Hz)，depth 深度（音分），delay 延迟出现
   *   fm    调频：ratio 调制器频率比，index 调制指数，dec 衰减，sus 保持比例
   */
  MC.INSTRUMENTS = [
    { id: 'piano', name: '大钢琴', cat: 'keys', icon: 'piano', gm: 0, rev: 0.18,
      p: { gain: 0.5, decKey: true, env: { a: 0.004, d: 2.4, s: 0, r: 0.22 },
        oscs: [{ t: 'triangle', g: 0.62 }, { t: 'sawtooth', g: 0.2, d: 4 }, { t: 'sine', h: 2, g: 0.2, d: -3 }],
        filt: { f: 850, key: 0.5, q: 0.6, amt: 4200, dec: 0.55 } } },
    { id: 'epiano', name: '电钢琴', cat: 'keys', icon: 'piano', gm: 4, rev: 0.22,
      p: { gain: 0.55, decKey: true, env: { a: 0.004, d: 2.0, s: 0.08, r: 0.3 },
        oscs: [{ t: 'sine', g: 0.8 }, { t: 'sine', g: 0.22, d: 7, nofm: true }],
        fm: { ratio: 1, index: 1.7, dec: 0.6, sus: 0.12 } } },
    { id: 'organ', name: '电风琴', cat: 'keys', icon: 'piano', gm: 16, rev: 0.16,
      p: { gain: 0.3, env: { a: 0.008, d: 0.1, s: 1, r: 0.07 },
        oscs: [{ t: 'sine', h: 0.5, g: 0.42 }, { t: 'sine', g: 0.6 }, { t: 'sine', h: 2, g: 0.36 },
          { t: 'sine', h: 3, g: 0.16 }, { t: 'sine', h: 4, g: 0.12 }],
        vib: { rate: 6.2, depth: 5, delay: 0 } } },
    { id: 'musicbox', name: '音乐盒', cat: 'keys', icon: 'note', gm: 10, rev: 0.32,
      p: { gain: 0.5, decKey: true, env: { a: 0.002, d: 1.5, s: 0, r: 0.6 },
        oscs: [{ t: 'sine', g: 0.75 }, { t: 'triangle', h: 2, g: 0.16 }, { t: 'sine', h: 5.4, g: 0.1 }],
        filt: { f: 2200, key: 0.7, q: 0.5, amt: 6000, dec: 0.22 } } },

    { id: 'strings', name: '弦乐合奏', cat: 'strings', icon: 'waves', gm: 48, rev: 0.36,
      p: { gain: 0.3, env: { a: 0.13, d: 0.5, s: 0.85, r: 0.42 },
        oscs: [{ t: 'sawtooth', g: 0.36, d: -9 }, { t: 'sawtooth', g: 0.36, d: 9 }, { t: 'sawtooth', h: 2, g: 0.08, d: 3 }],
        filt: { f: 1500, key: 0.4, q: 0.4, amt: 700, dec: 0.5 },
        vib: { rate: 5.2, depth: 6, delay: 0.3 } } },
    { id: 'pad', name: '暖色铺底', cat: 'strings', icon: 'waves', gm: 89, rev: 0.42,
      p: { gain: 0.3, env: { a: 0.5, d: 1.2, s: 0.8, r: 1.0 },
        oscs: [{ t: 'sawtooth', g: 0.3, d: -12 }, { t: 'sawtooth', g: 0.3, d: 12 }, { t: 'triangle', h: 0.5, g: 0.34 }],
        filt: { f: 650, key: 0.35, q: 0.9, amt: 600, dec: 1.6 } } },

    { id: 'bass', name: '指弹贝斯', cat: 'bass', icon: 'wave', gm: 33, rev: 0.02,
      p: { gain: 0.72, env: { a: 0.005, d: 1.0, s: 0.3, r: 0.09 },
        oscs: [{ t: 'triangle', g: 0.8 }, { t: 'sawtooth', g: 0.22 }],
        filt: { f: 240, key: 0.35, q: 0.9, amt: 1400, dec: 0.26 } } },
    { id: 'synthbass', name: '合成贝斯', cat: 'bass', icon: 'wave', gm: 38, rev: 0.02,
      p: { gain: 0.5, env: { a: 0.004, d: 0.5, s: 0.55, r: 0.07 },
        oscs: [{ t: 'sawtooth', g: 0.5 }, { t: 'square', h: 0.5, g: 0.34 }],
        filt: { f: 170, key: 0.25, q: 5, amt: 2300, dec: 0.2 } } },

    { id: 'lead', name: '锯齿主音', cat: 'lead', icon: 'saw', gm: 81, rev: 0.22,
      p: { gain: 0.28, env: { a: 0.012, d: 0.3, s: 0.78, r: 0.13 },
        oscs: [{ t: 'sawtooth', g: 0.42, d: -7 }, { t: 'sawtooth', g: 0.42, d: 7 }],
        filt: { f: 2100, key: 0.45, q: 1.3, amt: 1900, dec: 0.3 },
        vib: { rate: 5.6, depth: 8, delay: 0.25 } } },
    { id: 'square', name: '方波 8-bit', cat: 'lead', icon: 'saw', gm: 80, rev: 0.1,
      p: { gain: 0.2, env: { a: 0.003, d: 0.15, s: 0.72, r: 0.05 },
        oscs: [{ t: 'square', g: 0.5 }],
        filt: { f: 5200, key: 0.2, q: 0.4 } } },
    { id: 'flute', name: '长笛', cat: 'lead', icon: 'wind', gm: 73, rev: 0.3,
      p: { gain: 0.46, env: { a: 0.06, d: 0.3, s: 0.86, r: 0.13 },
        oscs: [{ t: 'sine', g: 0.74 }, { t: 'triangle', g: 0.26 }, { t: 'sine', h: 2, g: 0.07 }],
        vib: { rate: 5, depth: 9, delay: 0.22 } } },

    { id: 'guitar', name: '尼龙吉他', cat: 'pluck', icon: 'guitar', gm: 24, rev: 0.2,
      p: { gain: 0.55, decKey: true, env: { a: 0.003, d: 1.4, s: 0, r: 0.16 },
        oscs: [{ t: 'triangle', g: 0.6 }, { t: 'sawtooth', g: 0.3 }],
        filt: { f: 480, key: 0.55, q: 1.0, amt: 3300, dec: 0.18 } } },
    { id: 'pluck', name: '合成拨弦', cat: 'pluck', icon: 'guitar', gm: 45, rev: 0.26,
      p: { gain: 0.36, env: { a: 0.003, d: 0.55, s: 0, r: 0.26 },
        oscs: [{ t: 'sawtooth', g: 0.45, d: -5 }, { t: 'square', g: 0.25, d: 5 }],
        filt: { f: 380, key: 0.5, q: 2.6, amt: 5200, dec: 0.13 } } },

    { id: 'drums', name: '标准鼓组', cat: 'drums', icon: 'drum', gm: 0, rev: 0.08, drums: true, kit: 'std' },
    { id: 'drums808', name: '电子鼓 808', cat: 'drums', icon: 'drum', gm: 25, rev: 0.05, drums: true, kit: '808' },
  ];
  MC.INST = {};
  for (const inst of MC.INSTRUMENTS) MC.INST[inst.id] = inst;

  /** 鼓组音高映射（General MIDI 打击乐键位） */
  MC.DRUMS = {
    36: '底鼓', 37: '鼓边', 38: '军鼓', 39: '拍手', 40: '电军鼓',
    41: '落地嗵鼓', 42: '闭镲', 43: '低音嗵鼓', 44: '踩镲', 45: '中音嗵鼓',
    46: '开镲', 47: '中高嗵鼓', 48: '高音嗵鼓', 49: '吊镲', 50: '最高嗵鼓',
    51: '叮叮镲', 54: '铃鼓', 56: '牛铃', 70: '沙锤',
  };

  /* ---------- 噪声源（每个音频上下文缓存一份） ---------- */
  const noiseCache = new WeakMap();
  function noiseBuffer(ctx) {
    let buf = noiseCache.get(ctx);
    if (!buf) {
      const len = Math.floor(ctx.sampleRate * 2);
      buf = ctx.createBuffer(1, len, ctx.sampleRate);
      const d = buf.getChannelData(0);
      for (let i = 0; i < len; i++) d[i] = Math.random() * 2 - 1;
      noiseCache.set(ctx, buf);
    }
    return buf;
  }

  /* ---------- 旋律乐器发声 ---------- */
  function synthVoice(ctx, dest, P, pitch, vel, t) {
    const freq = 440 * Math.pow(2, (pitch - 69) / 12);
    const v = MC.clamp(vel / 127, 0.02, 1);
    const peak = P.gain * (0.18 + 0.82 * Math.pow(v, 1.6));
    const kd = P.decKey ? Math.pow(2, (60 - pitch) / 28) : 1;
    const E = P.env;

    // 两级增益：env 负责起音/衰减，rel 只负责释音，互不打断，任何时刻松键都不会爆音
    const env = ctx.createGain();
    const rel = ctx.createGain();
    env.gain.setValueAtTime(0, t);
    env.gain.linearRampToValueAtTime(peak, t + E.a);
    env.gain.setTargetAtTime(peak * E.s, t + E.a, Math.max(0.01, (E.d * kd) / 3));
    env.connect(rel);
    rel.connect(dest);

    let input = env;
    if (P.filt) {
      const F = P.filt;
      const flt = ctx.createBiquadFilter();
      flt.type = 'lowpass';
      flt.Q.value = F.q || 0.7;
      const base = Math.min(16000, F.f * Math.pow(freq / 261.63, F.key || 0));
      const top = Math.min(18000, base + (F.amt || 0) * (0.35 + 0.65 * v));
      flt.frequency.setValueAtTime(top, t);
      if (F.amt) flt.frequency.setTargetAtTime(base, t, Math.max(0.01, ((F.dec || 0.3) * kd) / 3));
      flt.connect(env);
      input = flt;
    }

    const srcs = [];
    let vib = null;
    if (P.vib) {
      const lfo = ctx.createOscillator();
      lfo.frequency.value = P.vib.rate;
      vib = ctx.createGain();
      vib.gain.setValueAtTime(0, t);
      vib.gain.setTargetAtTime(P.vib.depth, t + (P.vib.delay || 0), 0.12);
      lfo.connect(vib);
      srcs.push(lfo);
    }
    let fm = null;
    if (P.fm) {
      const mod = ctx.createOscillator();
      mod.frequency.value = freq * P.fm.ratio;
      fm = ctx.createGain();
      const idx = P.fm.index * freq * P.fm.ratio * (0.4 + 0.6 * v);
      fm.gain.setValueAtTime(idx, t);
      fm.gain.setTargetAtTime(idx * (P.fm.sus || 0), t, Math.max(0.01, (P.fm.dec * kd) / 3));
      mod.connect(fm);
      srcs.push(mod);
    }
    for (const o of P.oscs) {
      const osc = ctx.createOscillator();
      osc.type = o.t;
      osc.frequency.value = freq * (o.h || 1);
      if (o.d) osc.detune.value = o.d;
      const g = ctx.createGain();
      g.gain.value = o.g;
      osc.connect(g);
      g.connect(input);
      if (vib) vib.connect(osc.detune);
      if (fm && !o.nofm) fm.connect(osc.frequency);
      srcs.push(osc);
    }
    for (const s of srcs) s.start(t);

    const tc = Math.max(0.006, E.r / 4);
    return {
      /** 在 at 时刻松键 */
      release(at) {
        rel.gain.setTargetAtTime(0, at, tc);
        const end = at + tc * 7 + 0.02;
        for (const s of srcs) s.stop(end);
      },
      /** 立即掐断（停止播放时） */
      kill(at) {
        rel.gain.setTargetAtTime(0, at, 0.012);
        for (const s of srcs) s.stop(at + 0.09);
      },
      onended(fn) { srcs[srcs.length - 1].onended = fn; },
    };
  }

  /* ---------- 鼓组发声 ---------- */
  const TOM_FREQ = { 41: 82, 43: 98, 45: 118, 47: 142, 48: 165, 50: 196 };

  function drumVoice(ctx, dest, kit, pitch, vel, t) {
    const v = Math.pow(MC.clamp(vel / 127, 0.02, 1), 1.3);
    const e8 = kit === '808';
    const out = ctx.createGain();
    out.connect(dest);
    const srcs = [];
    let dur = 0.1;

    const osc = (type, f) => {
      const o = ctx.createOscillator();
      o.type = type;
      o.frequency.setValueAtTime(f, t);
      srcs.push(o);
      return o;
    };
    const noise = () => {
      const s = ctx.createBufferSource();
      s.buffer = noiseBuffer(ctx);
      s.loop = true;
      srcs.push(s);
      return s;
    };
    const filt = (type, f, q) => {
      const b = ctx.createBiquadFilter();
      b.type = type;
      b.frequency.value = f;
      if (q) b.Q.value = q;
      return b;
    };
    // 指数衰减包络，返回已接到输出的增益节点
    const amp = (peak, dec, att) => {
      const g = ctx.createGain();
      if (att) {
        g.gain.setValueAtTime(0.0001, t);
        g.gain.linearRampToValueAtTime(peak, t + att);
        g.gain.exponentialRampToValueAtTime(0.0001, t + att + dec);
      } else {
        g.gain.setValueAtTime(peak, t);
        g.gain.exponentialRampToValueAtTime(0.0001, t + dec);
      }
      g.connect(out);
      dur = Math.max(dur, (att || 0) + dec);
      return g;
    };
    const sweep = (o, f0, f1, time) => {
      o.frequency.setValueAtTime(f0, t);
      o.frequency.exponentialRampToValueAtTime(f1, t + time);
    };
    const hiss = (type, f, q, peak, dec, att) => {
      const n = noise();
      const f1 = filt(type, f, q);
      n.connect(f1);
      f1.connect(amp(peak, dec, att));
    };

    if (pitch <= 36) {                                   // 底鼓
      const o = osc('sine', 60);
      sweep(o, e8 ? 135 : 170, e8 ? 44 : 50, e8 ? 0.11 : 0.075);
      o.connect(amp(0.95 * v, e8 ? 0.8 : 0.34));
      hiss('lowpass', 2600, 0, 0.22 * v, 0.02);
    } else if (pitch === 38 || pitch === 40) {           // 军鼓
      const o = osc('triangle', 190);
      sweep(o, e8 ? 240 : 215, e8 ? 175 : 150, 0.06);
      o.connect(amp(0.5 * v, e8 ? 0.11 : 0.14));
      hiss('highpass', pitch === 40 ? 2200 : 1500, 0, 0.62 * v, e8 ? 0.17 : 0.21);
    } else if (pitch === 37) {                           // 鼓边
      const o = osc('square', 820);
      const f = filt('bandpass', 1900, 3);
      o.connect(f);
      f.connect(amp(0.5 * v, 0.035));
      osc('triangle', 430).connect(amp(0.3 * v, 0.03));
    } else if (pitch === 39) {                           // 拍手：三次短促的噪声脉冲
      const n = noise();
      const f = filt('bandpass', 1250, 1.1);
      const g = ctx.createGain();
      const pk = 0.75 * v;
      g.gain.setValueAtTime(pk, t);
      g.gain.exponentialRampToValueAtTime(pk * 0.12, t + 0.009);
      g.gain.setValueAtTime(pk, t + 0.011);
      g.gain.exponentialRampToValueAtTime(pk * 0.12, t + 0.02);
      g.gain.setValueAtTime(pk, t + 0.022);
      g.gain.exponentialRampToValueAtTime(0.0001, t + 0.22);
      n.connect(f);
      f.connect(g);
      g.connect(out);
      dur = Math.max(dur, 0.24);
    } else if (pitch === 42 || pitch === 44 || pitch === 46) {   // 踩镲
      const dec = pitch === 46 ? (e8 ? 0.42 : 0.34) : pitch === 44 ? 0.07 : 0.05;
      hiss('highpass', e8 ? 8200 : 7000, 0.9, 0.36 * v, dec);
    } else if (TOM_FREQ[pitch]) {                        // 嗵鼓
      const base = TOM_FREQ[pitch];
      const o = osc('sine', base);
      sweep(o, base * 1.7, base, 0.09);
      o.connect(amp(0.8 * v, e8 ? 0.42 : 0.3));
      hiss('lowpass', 1800, 0, 0.12 * v, 0.03);
    } else if (pitch === 49 || pitch === 57) {           // 吊镲
      hiss('highpass', 4200, 0.6, 0.42 * v, 1.5);
      hiss('bandpass', 9000, 1.5, 0.2 * v, 0.9);
    } else if (pitch === 51 || pitch === 53 || pitch === 59) {   // 叮叮镲
      hiss('highpass', 7000, 1.2, 0.2 * v, 0.75);
      osc('sine', 3150).connect(amp(0.03 * v, 0.5));
      osc('sine', 4730).connect(amp(0.02 * v, 0.4));
    } else if (pitch === 54) {                           // 铃鼓
      hiss('highpass', 8500, 0.8, 0.3 * v, 0.13);
    } else if (pitch === 70) {                           // 沙锤
      hiss('bandpass', 6500, 1.2, 0.32 * v, 0.07, 0.015);
    } else if (pitch === 56) {                           // 牛铃
      const f = filt('bandpass', 845, 2.2);
      osc('square', 562).connect(f);
      osc('square', 845).connect(f);
      f.connect(amp(0.3 * v, 0.28));
    } else {                                             // 其他键位：短促的敲击声
      osc('triangle', 880 * Math.pow(2, (pitch - 69) / 12)).connect(amp(0.3 * v, 0.06));
    }

    const end = t + dur + 0.05;
    for (const s of srcs) {
      if (s.buffer) s.start(t, Math.random() * 1.5); else s.start(t);
      s.stop(end);
    }
    return {
      release() {},
      kill(at) {
        out.gain.setTargetAtTime(0, at, 0.012);
        for (const s of srcs) s.stop(at + 0.09);
      },
      onended(fn) { srcs[0].onended = fn; },
    };
  }

  /**
   * 创建一个发声体。
   * @returns {{release(at:number):void, kill(at:number):void, onended(fn:Function):void}}
   */
  MC.createVoice = function (ctx, dest, instId, pitch, vel, t) {
    const inst = MC.instInfo(instId);
    // 采样音色走 sampler（本机安装的全量音色库），内置合成音色走实时合成
    if (inst.sampled && MC.sampler) return MC.sampler.voice(ctx, dest, inst, pitch, vel, t);
    return inst.drums
      ? drumVoice(ctx, dest, inst.kit, pitch, vel, t)
      : synthVoice(ctx, dest, inst.p, pitch, vel, t);
  };

  /** 查音色；未知 id 给一个可用的占位（避免旧工程 / 未加载音色库时报错） */
  MC.instInfo = function (id) {
    return MC.INST[id] || MC.INST.piano || {
      id: id || 'piano', name: id || '钢琴', icon: 'note', cat: 'keys', rev: 0.2, drums: false, kit: 'std',
      p: { gain: 0.4, env: { a: 0.01, d: 1, s: 0.4, r: 0.2 }, oscs: [{ t: 'triangle', g: 0.6 }] },
    };
  };
})();

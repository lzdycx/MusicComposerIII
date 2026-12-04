/* ============================================================
   Music Composer III — demo.js
   演示工程：一首 12 小节的流行小品「雨后城市」，
   让第一次打开软件就能看到完整的编曲界面。
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ;
  const S = MC.store;
  const B = PPQ;            // 一拍
  const BAR = PPQ * 4;      // 一小节（4/4）

  /** 快捷写音符：ns = [[音高, 起始拍, 长度拍, 力度?], …] */
  function write(clip, ns) {
    for (const n of ns) {
      clip.notes.push({
        id: MC.nextId(),
        p: n[0],
        s: Math.round(n[1] * B),
        l: Math.round(n[2] * B),
        v: n[3] == null ? 96 : n[3],
      });
    }
  }
  function addClip(track, bar0, bars, name) {
    const c = S.makeClip(bar0 * BAR, bars * BAR, name);
    track.clips.push(c);
    return c;
  }

  // 和弦进行（C 大调）：Cmaj7 – Am7 – Fmaj7 – G7sus→G
  const CHORDS = [
    [60, 64, 67, 71],   // Cmaj7
    [57, 60, 64, 67],   // Am7
    [53, 57, 60, 65],   // Fmaj7
    [55, 59, 62, 65],   // G7 → 简化 G
  ];
  const ROOTS = [36, 33, 29, 31];  // C2 A1 F1 G1

  MC.loadDemo = function () {
    S.load({
      name: '雨后城市 · 演示', bpm: 102, timeSig: [4, 4], key: 0, scale: 'major', master: 0.8,
      loop: { on: true, start: 4 * BAR, end: 8 * BAR },
      tracks: [],
    });
    const P = S.project;

    /* ---------- 轨道 ---------- */
    const tracks = {};
    const defs = [
      ['melody', '主旋律', 'lead', 0],
      ['ep', '电钢琴', 'epiano', 1],
      ['bass', '贝斯', 'bass', 2],
      ['drums', '鼓组', 'drums', 3],
      ['pad', '弦乐铺底', 'strings', 4],
    ];
    for (const [k, name, inst] of defs) {
      const t = {
        id: MC.nextId(), name, inst, color: MC.TRACK_COLORS[[6, 2, 4, 0, 9][defs.findIndex((d) => d[0] === k)]],
        vol: 0.72, pan: 0, rev: 0.2, dly: 0, mute: false, solo: false, clips: [],
      };
      if (k === 'ep') { t.pan = -0.15; t.rev = 0.26; }
      if (k === 'melody') { t.pan = 0.1; t.dly = 0.24; t.rev = 0.3; t.vol = 0.62; }
      if (k === 'pad') { t.pan = 0.18; t.vol = 0.55; t.rev = 0.4; }
      if (k === 'drums') { t.vol = 0.78; t.rev = 0.1; }
      P.tracks.push(t);
      tracks[k] = t;
    }

    /* ---------- 电钢琴：分解和弦 + 柱式和弦 ---------- */
    for (let half = 0; half < 3; half++) {
      const c1 = addClip(tracks.ep, half * 4, 4, half ? '伴奏 B' : '伴奏 A');
      for (let bar = 0; bar < 4; bar++) {
        const ch = CHORDS[bar % 4];
        const off = bar * 4;
        if (bar % 2 === 0) {
          // 分解和弦 琶音
          const seq = [ch[0] + 12, ch[1] + 12, ch[2] + 12, ch[3] + 12, ch[2] + 12, ch[1] + 12];
          seq.forEach((p, i) => write(c1, [[p, off + i * 0.5, 0.45, 78 + (i % 2) * 10]]));
          write(c1, [[ch[0], off, 1.5, 88]]);
        } else {
          // 柱式和弦节奏型
          write(c1, ch.map((p) => [p + 12, off, 1.4, 86]));
          write(c1, ch.map((p) => [p + 12, off + 1.75, 0.7, 72]));
          write(c1, ch.map((p) => [p + 12, off + 2.5, 1.2, 90]));
          write(c1, [[ch[0], off, 1.5, 84], [ch[0], off + 2.5, 1.2, 82]]);
        }
      }
    }

    /* ---------- 贝斯：根音走向 ---------- */
    {
      const c = addClip(tracks.bass, 0, 8, '贝斯铺底');
      for (let bar = 0; bar < 8; bar++) {
        const r = ROOTS[bar % 4] + 12;
        const off = bar * 4;
        write(c, [
          [r, off, 0.9, 104], [r, off + 1, 0.45, 88], [r, off + 1.5, 0.4, 80],
          [r, off + 2, 0.9, 100], [r + 7, off + 3, 0.45, 86], [r, off + 3.5, 0.45, 92],
        ]);
      }
      const c2 = addClip(tracks.bass, 8, 4, '贝斯华彩');
      for (let bar = 0; bar < 4; bar++) {
        const r = ROOTS[bar % 4] + 12;
        const off = bar * 4;
        write(c2, [
          [r, off, 0.45, 104], [r, off + 0.5, 0.45, 92], [r + 7, off + 1, 0.45, 90],
          [r, off + 1.5, 0.45, 96], [r, off + 2, 0.9, 104], [r + 5, off + 3, 0.45, 84],
          [r + 7, off + 3.5, 0.45, 94],
        ]);
      }
    }

    /* ---------- 鼓组 ---------- */
    for (let seg = 0; seg < 3; seg++) {
      const c = addClip(tracks.drums, seg * 4, 4, seg === 2 ? '鼓·高潮' : '鼓·主循环');
      for (let bar = 0; bar < 4; bar++) {
        const off = bar * 4;
        const nb = [];
        for (let step = 0; step < 16; step++) {
          const t = off + step * 0.25;
          if (step % 2 === 0) nb.push([42, t, 0.12, step % 4 === 0 ? 96 : 72]);   // 闭镲八分
          else if (seg === 2) nb.push([42, t, 0.12, 52]);                          // 高潮段补十六分
          if (step === 0 || step === 8) nb.push([36, t, 0.25, 112]);               // 底鼓 1、3 拍
          if (step === 10 && bar % 2 === 1) nb.push([36, t, 0.2, 92]);             // 底鼓补拍
          if (step === 4 || step === 12) nb.push([38, t, 0.25, 108]);              // 军鼓 2、4 拍
          if (step === 14 && bar % 2 === 0) nb.push([46, t, 0.5, 66]);             // 开镲点缀
        }
        if (bar === 0 && seg === 0) nb.push([49, off, 1.5, 100]);                  // 开头吊镲
        write(c, nb);
      }
    }

    /* ---------- 主旋律（第 5–12 小节进入） ---------- */
    {
      const c = addClip(tracks.melody, 4, 4, '主题旋律');
      write(c, [
        // 第 5 小节
        [76, 0, 1.5, 100], [74, 1.5, 0.5, 88], [72, 2, 1, 96], [74, 3, 1, 92],
        // 第 6 小节
        [71, 4, 1.5, 94], [72, 5.5, 0.5, 86], [69, 6, 2, 98],
        // 第 7 小节
        [72, 8, 1, 92], [76, 9, 1, 96], [77, 10, 1.5, 102], [76, 11.5, 0.5, 84],
        // 第 8 小节
        [74, 12, 2.5, 100], [67, 14.5, 0.5, 80], [71, 15, 1, 96],
      ]);
      const c2 = addClip(tracks.melody, 8, 4, '副歌旋律');
      write(c2, [
        [79, 0, 1, 104], [76, 1, 0.5, 92], [74, 1.5, 0.5, 90], [72, 2, 2, 100],
        [77, 4, 1.5, 102], [76, 5.5, 0.5, 88], [74, 6, 1, 96], [72, 7, 1, 92],
        [76, 8, 0.75, 100], [79, 8.75, 0.75, 104], [81, 9.5, 1.5, 108], [79, 11, 1, 96],
        [76, 12, 3, 102], [74, 15, 0.5, 84], [72, 15.5, 0.5, 90],
      ]);
    }

    /* ---------- 弦乐铺底 ---------- */
    {
      const c = addClip(tracks.pad, 4, 8, '铺底');
      for (let bar = 0; bar < 8; bar++) {
        const ch = CHORDS[bar % 4];
        write(c, ch.slice(1).map((p) => [p + 12, bar * 4, 3.9, 62]));
      }
    }

    S.fixSelection();
    S.sel.trackId = tracks.ep.id;
    const firstClip = tracks.ep.clips[0];
    S.sel.clipId = firstClip ? firstClip.id : null;
    S.commit('载入演示工程');
    S.undoStack.length = 0;
    S.redoStack.length = 0;
    MC.bus.emit('history');
    MC.bus.emit('selection');
  };
})();

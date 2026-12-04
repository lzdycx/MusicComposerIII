/* ============================================================
   Music Composer III — pianoroll.js
   钢琴卷帘编辑器：琴键 / 网格音符 / 标尺 / 力度区
   工具：选择 · 画笔 · 橡皮 · 切割 · 静音
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ, bus = MC.bus, clamp = MC.clamp, h = MC.h;
  const S = MC.store, ui = MC.ui;

  const PR = (MC.pianoroll = {});

  /* ---------------------------------------------------------
     视图状态
     --------------------------------------------------------- */
  const view = {
    pxBeat: 56,          // 横向缩放：每拍像素
    keyH: 13,            // 纵向缩放：每个半音行高
    scrollX: 0,          // 横向滚动（tick）
    scrollY: 0,          // 纵向滚动（px，相对 pitch 127 顶部）
  };
  const pxTick = () => view.pxBeat / PPQ;
  const X = (tick) => (tick - view.scrollX) * pxTick();
  const Y = (pitch) => (127 - pitch) * view.keyH - view.scrollY;
  const tickAtX = (x) => view.scrollX + x / pxTick();
  const pitchAtY = (y) => 127 - Math.floor((y + view.scrollY) / view.keyH);

  let el = {};           // DOM 引用
  let sbV = null, sbH = null;
  let hoverNote = null;  // 悬停音高（琴键高亮）
  let liveDown = new Set();  // 实时演奏按下的音高

  function activeInfo() {
    const track = S.activeTrack();
    const clip = S.activeClip();
    return { track, clip };
  }

  /* ---------------------------------------------------------
     尺寸 / 滚动
     --------------------------------------------------------- */
  function contentWidth() {
    const { clip } = activeInfo();
    let end = S.songEnd();
    if (clip) end = Math.max(end, clip.start + clip.len);
    return (end + S.barTicks() * 4) * pxTick();
  }
  function contentHeight() { return 128 * view.keyH; }
  function gridW() { return el.gridWrap.clientWidth; }
  function gridH() { return el.gridWrap.clientHeight; }

  function maxScrollX() { return Math.max(0, (contentWidth() - gridW()) / pxTick()); }
  function setScrollX(px) {
    view.scrollX = clamp(px / pxTick(), 0, maxScrollX());
    redrawAll();
  }
  function setScrollY(px) {
    view.scrollY = clamp(px, 0, Math.max(0, contentHeight() - gridH()));
    redrawAll();
  }
  function clampScroll() {
    view.scrollX = clamp(view.scrollX, 0, maxScrollX());
    view.scrollY = clamp(view.scrollY, 0, Math.max(0, contentHeight() - gridH()));
  }

  /* ---------------------------------------------------------
     绘制：琴键
     --------------------------------------------------------- */
  function drawKeys() {
    const { ctx, w, h: hgt } = ui.fitCanvas(el.keys);
    const T = MC.theme.c;
    ctx.clearRect(0, 0, w, hgt);
    const { track } = activeInfo();
    const info = track ? MC.instInfo(track.inst) : null;
    // 钢琴卷帘始终显示完整琴键：鼓组只在行尾补 GM 名称，不再用打击乐列表替换琴键
    const pm = info && info.pitchMap ? info.pitchMap : null;
    const kit = !!(info && info.drums && info.kit) || !!(pm && pm.kind === 'kit');
    const pTop = pitchAtY(0), pBot = pitchAtY(hgt);

    ctx.font = '9.5px ' + MC.theme.font;
    ctx.textBaseline = 'middle';

    for (let p = Math.min(127, pTop); p >= Math.max(0, pBot); p--) {
      const y = Y(p), hh = view.keyH;
      if (y + hh < 0 || y > hgt) continue;
      const black = MC.isBlack(p);
      const on = liveDown.has(p);
      const hov = hoverNote === p;
      // 整行铺满：黑键也按整行上色，点击 / 悬停时不会只亮左边一部分
      ctx.fillStyle = on ? (black ? T.keyOnB : T.keyOn)
        : hov ? (black ? T.keyBHover : T.keyWHover)
          : (black ? T.keyB : T.keyW);
      ctx.fillRect(0, y, w, hh);
      if (black) {
        // 深色琴面只是装饰：未按下时叠在左侧 62%，按下 / 悬停时整行高亮
        if (!on && !hov) {
          ctx.fillStyle = 'rgba(0,0,0,0.32)';
          ctx.fillRect(0, y, w * 0.62, hh - 1);
          ctx.fillStyle = 'rgba(255,255,255,0.07)';
          ctx.fillRect(0, y, w * 0.62, 1);
        }
        ctx.fillStyle = 'rgba(0,0,0,0.28)';
        ctx.fillRect(0, y + hh - 1, w, 1);
      } else {
        ctx.fillStyle = T.keyLine;
        ctx.fillRect(0, y + hh - 1, w, 1);
      }
      // 音高覆盖着色（主机算好的图谱）：明显移调的键位压暗，打击单件整列灰调
      if (pm && !on && !hov && pm.keys) {
        const q = pm.keys[p];
        if (q === 2) {
          ctx.fillStyle = 'rgba(0,0,0,0.30)';
          ctx.fillRect(w * 0.38, y, w * 0.62, hh - 1);
          ctx.fillStyle = 'rgba(255,255,255,0.08)';
          ctx.fillRect(w * 0.38, y + hh / 2, w * 0.62, 1);
        } else if (q === 3 && pm.kind === 'one_shot') {
          ctx.fillStyle = 'rgba(128,128,128,0.16)';
          ctx.fillRect(0, y, w, hh - 1);
        }
      }
      // C 音标注
      if (p % 12 === 0) {
        ctx.fillStyle = on ? '#fff' : T.keyTextDim;
        ctx.textAlign = 'left';
        ctx.fillText(MC.noteName(p), 5, y + hh / 2 + 0.5);
      }
      // 内置鼓组 / 多键鼓组：行尾标出 GM 键位名称（钢琴键仍然完整可见）
      if (kit && w >= 88 && ((MC.DRUMS[p] && (!pm || pm.keys[p] === 4)) || (pm && pm.keys[p] === 4))) {
        ctx.fillStyle = on ? '#ffffff' : T.keyTextDim;
        ctx.textAlign = 'right';
        ctx.fillText(MC.DRUMS[p] || '●', w - 6, y + hh / 2 + 0.5);
      }
      // 单采样的根音 / 打击单件的采样键位：行尾一个小标记
      if (pm && !kit && pm.root != null && p === pm.root && w >= 88) {
        ctx.fillStyle = on ? '#ffffff' : T.accent;
        ctx.textAlign = 'right';
        ctx.fillText(pm.kind === 'one_shot' ? '◆ 采样键位' : '◆ 根音 ' + MC.noteName(p), w - 6, y + hh / 2 + 0.5);
      } else if (pm && !kit && pm.kind !== 'one_shot' && pm.kind !== 'single' && pm.sample_pitches && pm.sample_pitches.includes(p) && w >= 88) {
        ctx.fillStyle = on ? '#ffffff' : T.keyTextDim;
        ctx.textAlign = 'right';
        ctx.fillText('●', w - 6, y + hh / 2 + 0.5);
      }
    }
    // 右边缘分隔线
    ctx.fillStyle = T.lineOct;
    ctx.fillRect(w - 1, 0, 1, hgt);
  }

  /** 工具栏旁的音高覆盖提示条：当前音色有限制时显示一句话，完整说明放在悬浮提示里 */
  function updatePitchHint() {
    const box = el.pitchHint;
    if (!box) return;
    const { track } = activeInfo();
    const info = track ? MC.instInfo(track.inst) : null;
    const pm = info && info.pitchMap ? info.pitchMap : null;
    if (!pm || !pm.warn) { box.hidden = true; box.textContent = ''; return; }
    const sg = pm.suggested || pm.coverage || null;
    const range = sg ? MC.noteName(sg[0]) + '–' + MC.noteName(sg[1]) : '';
    let text = pm.label;
    if (pm.kind === 'one_shot') text += '：所有琴键播放同一个声音' + (pm.root != null ? '（采样键位 ' + MC.noteName(pm.root) + '）' : '');
    else if (pm.kind === 'single') text += '：根音 ' + MC.noteName(pm.root) + ' · 建议 ' + range + '，偏离越远音色越失真';
    else if (pm.kind === 'sparse') text += '：只覆盖 ' + range + '（' + (pm.sample_pitches || []).length + ' 个采样），范围外明显失真';
    else if (pm.kind === 'kit') text += '：不同琴键对应不同鼓件，音高无意义';
    else text += '：' + (pm.note || '');
    box.hidden = false;
    box.textContent = text;
    box.dataset.tip = pm.label;
    box.dataset.desc = pm.note;
  }

  /* ---------------------------------------------------------
     绘制：标尺
     --------------------------------------------------------- */
  function drawRuler() {
    const { ctx, w, h: hgt } = ui.fitCanvas(el.ruler);
    const T = MC.theme.c;
    ctx.clearRect(0, 0, w, hgt);
    ctx.fillStyle = T.rulerBg;
    ctx.fillRect(0, 0, w, hgt);

    const bar = S.barTicks(), beat = S.beatTicks();
    const loop = S.project.loop;

    // 循环区域
    if (loop.on) {
      const x0 = X(loop.start), x1 = X(loop.end);
      ctx.fillStyle = T.loopFill;
      ctx.fillRect(x0, 0, x1 - x0, hgt);
      ctx.fillStyle = T.loop;
      ctx.fillRect(x0, 0, x1 - x0, 3);
      // 三角把手
      for (const xx of [x0, x1]) {
        ctx.beginPath();
        ctx.moveTo(xx, 3);
        ctx.lineTo(xx + (xx === x0 ? 6 : -6), 3);
        ctx.lineTo(xx, 10);
        ctx.closePath();
        ctx.fill();
      }
    }

    // 小节 / 拍刻度
    const pxB = view.pxBeat;
    const t0 = Math.max(0, tickAtX(0)), t1 = tickAtX(w);
    const firstBar = Math.floor(t0 / bar);
    ctx.textBaseline = 'alphabetic';
    ctx.font = '10px ' + MC.theme.font;
    for (let b = firstBar; b * bar <= t1 + bar; b++) {
      const x = X(b * bar);
      if (x < -40) continue;
      if (x > w + 10) break;
      ctx.fillStyle = T.rulerTick;
      ctx.fillRect(x, hgt - 9, 1, 9);
      ctx.fillStyle = T.text;
      ctx.textAlign = 'left';
      ctx.fillText(String(b + 1), x + 4, hgt - 8);
      if (pxB > 26) {
        for (let k = 1; k < S.project.timeSig[0]; k++) {
          const xx = X(b * bar + k * beat);
          ctx.fillStyle = T.rulerTickDim;
          ctx.fillRect(xx, hgt - 5, 1, 5);
        }
      }
    }
    // 当前片段范围提示
    const { clip, track } = activeInfo();
    if (clip && track) {
      const x0 = X(clip.start), x1 = X(clip.start + clip.len);
      ctx.fillStyle = track.color;
      ctx.fillRect(clamp(x0, 0, w), hgt - 2.5, clamp(x1, 0, w) - clamp(x0, 0, w), 2.5);
    }
  }

  /* ---------------------------------------------------------
     绘制：网格 + 音符
     --------------------------------------------------------- */
  function roundRect(ctx, x, y, w, hgt, r) {
    r = Math.min(r, w / 2, hgt / 2);
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.arcTo(x + w, y, x + w, y + hgt, r);
    ctx.arcTo(x + w, y + hgt, x, y + hgt, r);
    ctx.arcTo(x, y + hgt, x, y, r);
    ctx.arcTo(x, y, x + w, y, r);
    ctx.closePath();
  }

  function drawGrid() {
    const { ctx, w, h: hgt } = ui.fitCanvas(el.grid);
    const T = MC.theme.c;
    const { track, clip } = activeInfo();
    const key = S.project.key, scaleId = S.project.scale;
    const hl = S.ui.scaleHL;
    const mask = hl ? MC.scaleMask(key, scaleId) : null;
    const rootPc = key;
    ctx.clearRect(0, 0, w, hgt);

    /* ---- 行背景 ---- */
    const pTop = Math.min(127, pitchAtY(0) + 1), pBot = Math.max(0, pitchAtY(hgt));
    for (let p = pTop; p >= pBot; p--) {
      const y = Y(p);
      if (y + view.keyH < 0) continue;
      if (y > hgt) break;
      const black = MC.isBlack(p);
      let fill = black ? T.rowB : T.rowW;
      if (mask && !mask[((p % 12) + 12) % 12]) fill = T.rowOut;
      else if (mask && p % 12 === rootPc) fill = black ? T.rowB : T.rowW; // 主音行下单独叠加
      ctx.fillStyle = fill;
      ctx.fillRect(0, y, w, view.keyH + 0.5);
      if (mask && p % 12 === rootPc) {
        ctx.fillStyle = T.rowRoot;
        ctx.fillRect(0, y, w, view.keyH + 0.5);
      }
    }

    /* ---- 垂直时间线 ---- */
    const bar = S.barTicks(), beat = S.beatTicks();
    const pxB = view.pxBeat;
    let sub = 0;   // 细分线步长（tick）
    if (pxB >= 150) sub = beat / 8;
    else if (pxB >= 80) sub = beat / 4;
    else if (pxB >= 44) sub = beat / 2;
    const t0 = Math.max(0, tickAtX(0) - bar), t1 = tickAtX(w) + bar;
    const firstBar = Math.max(0, Math.floor(t0 / bar));

    // 隔行小节底色
    if (pxB * S.project.timeSig[0] > 30) {
      for (let b = firstBar; b * bar <= t1; b += 2) {
        ctx.fillStyle = T.altBar;
        ctx.fillRect(X(b * bar), 0, bar * pxTick(), hgt);
      }
    }
    if (sub) {
      for (let t = Math.floor(t0 / sub) * sub; t <= t1; t += sub) {
        if (t % beat === 0) continue;
        ctx.fillStyle = T.sub;
        ctx.fillRect(X(t), 0, 1, hgt);
      }
    }
    for (let t = Math.floor(t0 / beat) * beat; t <= t1; t += beat) {
      if (t % bar === 0) continue;
      ctx.fillStyle = T.beat;
      ctx.fillRect(X(t), 0, 1, hgt);
    }
    for (let t = firstBar * bar; t <= t1; t += bar) {
      ctx.fillStyle = T.bar;
      ctx.fillRect(X(t), 0, 1, hgt);
    }

    /* ---- 横向音高线 ---- */
    for (let p = pTop; p >= pBot; p--) {
      const y = Y(p) + view.keyH;
      if (p % 12 === 0) {
        ctx.fillStyle = T.lineOct;
        ctx.fillRect(0, y - 1, w, 1);
      } else if (view.keyH >= 10) {
        ctx.fillStyle = T.lineRow;
        ctx.fillRect(0, y - 1, w, 1);
      }
    }

    /* ---- 幽灵音符（其他片段/轨道） ---- */
    if (S.ui.ghost) {
      ctx.fillStyle = T.ghost;
      for (const tr of S.project.tracks) {
        for (const c of tr.clips) {
          if (clip && c.id === clip.id) continue;
          for (const n of c.notes) {
            const y = Y(n.p);
            if (y + view.keyH < 0 || y > hgt) continue;
            const x = X(c.start + n.s), nw = n.l * pxTick();
            if (x + nw < 0 || x > w) continue;
            ctx.fillRect(x, y + 1.5, Math.max(2, nw - 1), Math.max(2, view.keyH - 3));
          }
        }
      }
    }

    /* ---- 片段外区域调暗 ---- */
    if (clip) {
      const cx0 = X(clip.start), cx1 = X(clip.start + clip.len);
      ctx.fillStyle = T.shade;
      if (cx0 > 0) ctx.fillRect(0, 0, Math.min(cx0, w), hgt);
      if (cx1 < w) ctx.fillRect(Math.max(cx1, 0), 0, w - Math.max(cx1, 0), hgt);
    }

    /* ---- 循环区域边界 ---- */
    const loop = S.project.loop;
    if (loop.on) {
      ctx.fillStyle = MC.rgba('#3ddc97', 0.5);
      ctx.fillRect(X(loop.start), 0, 1, hgt);
      ctx.fillRect(X(loop.end) - 1, 0, 1, hgt);
    }

    /* ---- 音符 ---- */
    if (clip && track) {
      const col = track.color;
      const tinfo = MC.instInfo(track.inst);
      const kit = !!(tinfo.drums && tinfo.kit);
      ctx.font = '9px ' + MC.theme.font;
      ctx.textBaseline = 'middle';
      for (const n of clip.notes) {
        const y = Y(n.p);
        if (y + view.keyH < 0 || y > hgt) continue;
        const x = X(clip.start + n.s), nw = Math.max(3, n.l * pxTick() - 1);
        if (x + nw < 0 || x > w) continue;
        const sel = S.sel.notes.has(n.id);
        const vT = n.v / 127;
        let fill, txt;
        if (n.m) {
          fill = T.noteMuted;
          txt = T.noteMutedText;
        } else {
          fill = MC.mix(MC.mix(col, T.noteBase, 0.42 - vT * 0.3), '#ffffff', sel ? 0.18 : 0);
          txt = T.noteText;
        }
        roundRect(ctx, x, y + 1, nw, view.keyH - 2, Math.min(3, view.keyH / 4));
        ctx.fillStyle = fill;
        ctx.fill();
        if (sel) {
          ctx.strokeStyle = T.sel;
          ctx.lineWidth = 1.4;
          ctx.stroke();
        } else {
          ctx.strokeStyle = MC.rgba('#000000', 0.28);
          ctx.lineWidth = 1;
          ctx.stroke();
        }
        // 力度明暗条
        if (!n.m && view.keyH >= 9 && nw > 5) {
          ctx.fillStyle = MC.rgba('#ffffff', 0.24 * vT);
          ctx.fillRect(x + 1.5, y + 1.5, nw - 3, Math.max(1, (view.keyH - 3) * 0.32));
        }
        // 音名标签
        if (nw > 30 && view.keyH >= 11) {
          ctx.fillStyle = txt;
          ctx.textAlign = 'left';
          const label = kit ? (MC.DRUMS[n.p] || MC.noteName(n.p)) : MC.noteName(n.p);
          ctx.fillText(label, x + 4, y + view.keyH / 2 + 0.5);
        }
      }
    }

    /* ---- 框选矩形 ---- */
    if (drag.marquee) {
      const m = drag.marquee;
      ctx.fillStyle = T.marquee;
      ctx.strokeStyle = T.marqueeLine;
      ctx.lineWidth = 1;
      const x = Math.min(m.x0, m.x1), y = Math.min(m.y0, m.y1);
      const mw = Math.abs(m.x1 - m.x0), mh = Math.abs(m.y1 - m.y0);
      ctx.fillRect(x, y, mw, mh);
      ctx.strokeRect(x + 0.5, y + 0.5, mw - 1, mh - 1);
    }

    /* ---- 切割预览线 ---- */
    if (drag.sliceX != null) {
      ctx.strokeStyle = T.marqueeLine;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.moveTo(drag.sliceX + 0.5, 0);
      ctx.lineTo(drag.sliceX + 0.5, hgt);
      ctx.stroke();
      ctx.setLineDash([]);
    }
  }

  /* ---------------------------------------------------------
     绘制：力度区
     --------------------------------------------------------- */
  function drawVel() {
    const { ctx, w, h: hgt } = ui.fitCanvas(el.vel);
    const T = MC.theme.c;
    const { track, clip } = activeInfo();
    ctx.clearRect(0, 0, w, hgt);
    ctx.fillStyle = T.velBg;
    ctx.fillRect(0, 0, w, hgt);

    // 小节线 + 参考线
    const bar = S.barTicks();
    const t0 = Math.max(0, tickAtX(0) - bar), t1 = tickAtX(w);
    ctx.fillStyle = T.sub;
    for (let t = Math.floor(t0 / bar) * bar; t <= t1 + bar; t += bar) {
      ctx.fillRect(X(t), 0, 1, hgt);
    }
    for (const frac of [0.25, 0.5, 0.75]) {
      ctx.fillStyle = T.lineRow;
      ctx.fillRect(0, hgt * frac, w, 1);
    }

    if (clip && track) {
      for (const n of clip.notes) {
        const x = X(clip.start + n.s);
        const nw = Math.max(2.5, n.l * pxTick() - 1);
        if (x + nw < 0 || x > w) continue;
        const sel = S.sel.notes.has(n.id);
        const vh = Math.max(2, (n.v / 127) * (hgt - 6));
        ctx.fillStyle = n.m ? T.noteMuted : MC.mix(track.color, '#ffffff', sel ? 0.3 : (n.v / 127) * 0.12);
        ctx.fillRect(x, hgt - vh - 1, nw, vh);
        if (sel) {
          ctx.fillStyle = T.sel;
          ctx.fillRect(x, hgt - vh - 3.5, nw, 2);
        }
      }
    }
  }

  /* ---------------------------------------------------------
     重绘调度
     --------------------------------------------------------- */
  function redrawAll() {
    clampScroll();
    drawKeys();
    drawRuler();
    drawGrid();
    drawVel();
    if (sbV) { sbV.update(); sbH.update(); }
    updateEmptyHint();
    updatePitchHint();
    MC.pianoroll.redrawPlayhead && MC.pianoroll.redrawPlayhead();
  }
  PR.redraw = redrawAll;
  let rafId = 0;
  function redrawSoon() {
    cancelAnimationFrame(rafId);
    rafId = requestAnimationFrame(redrawAll);
  }

  function updateEmptyHint() {
    const { track, clip } = activeInfo();
    const box = el.empty;
    if (!track) {
      box.hidden = false;
      box.innerHTML = '<div class="pe-card">还没有轨道<br><b>点击左上方「添加轨道」开始编曲</b></div>';
    } else if (!clip || !clip.notes.length) {
      box.hidden = false;
      box.innerHTML = '<div class="pe-card">当前片段是空的<br><b>选择画笔工具（B）点击网格写入音符</b><br>双击空白处可以快速添加</div>';
    } else {
      box.hidden = true;
    }
  }

  /* ---------------------------------------------------------
     吸附
     --------------------------------------------------------- */
  function snapTick(tick, alt) {
    const g = S.snapTicks();
    if (!g || alt) return Math.round(tick);
    return Math.round(tick / g) * g;
  }
  function snapPitch(p) {
    p = clamp(Math.round(p), 0, 127);
    if (S.ui.scaleLock) p = MC.snapToScale(p, S.project.key, S.project.scale);
    return p;
  }

  /* ---------------------------------------------------------
     命中检测
     --------------------------------------------------------- */
  function hitNote(x, y) {
    const { clip } = activeInfo();
    if (!clip) return null;
    const tick = tickAtX(x), p = pitchAtY(y);
    // 从后往前（后画的在上）
    for (let i = clip.notes.length - 1; i >= 0; i--) {
      const n = clip.notes[i];
      if (n.p !== p && !(y >= Y(n.p) && y < Y(n.p) + view.keyH)) continue;
      const nx = X(clip.start + n.s), nw = Math.max(3, n.l * pxTick() - 1);
      if (x >= nx - 1 && x <= nx + nw + 1) {
        const edge = x > nx + nw - 6 ? 'r' : x < nx + 4 ? 'l' : '';
        return { note: n, edge, nx, nw };
      }
    }
    return null;
  }

  /* ---------------------------------------------------------
     鼠标交互
     --------------------------------------------------------- */
  const drag = { mode: null, marquee: null, sliceX: null };
  let cursors = {};

  function gridPos(e) {
    const r = el.grid.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }

  function ensureEditable() {
    const { track } = activeInfo();
    if (!track) {
      ui.toast('请先添加一条轨道', 'warn');
      return false;
    }
    return true;
  }

  /** 在卷帘 tick 处写入音符（画笔 / 双击共用），返回创建的第一个音符 */
  function placeNotes(tick, pitch, len, vel, select) {
    const { track } = activeInfo();
    if (!track) return null;
    tick = Math.max(0, tick);
    const clip = S.clipForInput(track, tick);
    const pitches = MC.chordPitches(pitch, S.ui.chord, S.project.key, S.project.scale);
    const ids = [];
    let first = null;
    for (const p of pitches) {
      const n = S.addNote(clip, clamp(p, 0, 127), tick - clip.start, len, vel);
      if (!first) first = n;
      ids.push(n.id);
    }
    S.extendClip(clip, tick, tick + len);
    if (select !== false) S.sel.notes = new Set(ids);
    return { clip, first, ids };
  }

  function onGridDown(e) {
    if (e.button === 1) return;   // 中键平移在别处处理
    el.grid.setPointerCapture(e.pointerId);
    const { x, y } = gridPos(e);
    const rawTick = tickAtX(x);
    const tick = snapTick(rawTick, e.altKey);
    const pitch = snapPitch(pitchAtY(y));
    const tool = S.ui.tool;
    const rightBtn = e.button === 2;
    const hit = hitNote(x, y);
    drag.mode = null;
    drag.marquee = null;
    drag.sliceX = null;
    drag.moved = false;
    drag.alt = e.altKey;

    /* --- 橡皮 / 右键：删除 --- */
    if (tool === 'erase' || rightBtn) {
      if (!ensureEditable()) return;
      drag.mode = 'erase';
      drag.erased = false;
      eraseAt(x, y);
      return;
    }

    /* --- 切割 --- */
    if (tool === 'slice') {
      drag.mode = 'slice';
      drag.sliceX = x;
      drag.sliceTick = rawTick;
      redrawSoon();
      return;
    }

    /* --- 静音 --- */
    if (tool === 'mute') {
      if (!hit) return;
      drag.mode = 'mute';
      drag.muteTarget = !hit.note.m;
      applyMuteHit(hit);
      return;
    }

    /* --- 画笔：空白处直接写入 --- */
    if (tool === 'draw' && !hit) {
      if (!ensureEditable()) return;
      const len = S.ui.noteLen;
      const placed = placeNotes(tick, pitch, len, S.ui.velocity, true);
      if (!placed) return;
      S.commit('写入音符');
      bus.emit('selection');
      if (placed.first) MC.audio.audition(placed.first.p, S.ui.velocity, 280);
      drag.mode = 'stretch';
      drag.ids = new Set(placed.ids);
      drag.clip = placed.clip;
      drag.startTick = tick;
      drag.len = len;
      redrawSoon();
      return;
    }

    /* --- 选择 / 移动 / 缩放 / 框选 --- */
    if (hit && (tool === 'select' || tool === 'draw')) {
      const n = hit.note;
      if (e.ctrlKey || e.metaKey) {
        // Ctrl 点击：切换选中
        const sel = new Set(S.sel.notes);
        if (sel.has(n.id)) sel.delete(n.id); else sel.add(n.id);
        S.setNoteSel(Array.from(sel));
        drag.mode = null;
        return;
      }
      if (!S.sel.notes.has(n.id)) {
        if (e.shiftKey) S.sel.notes.add(n.id);
        else S.sel.notes = new Set([n.id]);
        bus.emit('selection');
      }
      const { clip } = activeInfo();
      drag.mode = hit.edge === 'r' ? 'resize' : 'move';
      drag.clip = clip;
      drag.startX = x;
      drag.startY = y;
      drag.tick0 = rawTick;
      drag.pitch0 = pitchAtY(y);
      drag.dup = false;
      drag.notes = clip.notes.filter((nn) => S.sel.notes.has(nn.id)).map((nn) => ({
        n: nn, s: nn.s, p: nn.p, l: nn.l,
      }));
      if (drag.mode === 'move' && tool !== 'draw') MC.audio.audition(n.p, n.v, 200);
      return;
    }

    /* --- 空白：框选 --- */
    if (!hit && tool === 'select') {
      drag.mode = 'marquee';
      drag.marquee = { x0: x, y0: y, x1: x, y1: y };
      drag.additive = e.shiftKey;
      if (!e.shiftKey && S.sel.notes.size) {
        S.sel.notes.clear();
        bus.emit('selection');
      }
      redrawSoon();
    }
  }

  function eraseAt(x, y) {
    const hit = hitNote(x, y);
    if (hit) {
      const { clip } = activeInfo();
      if (!clip) return;
      if (!drag.erased) {
        drag.erased = true;
        drag.erasedIds = new Set();
      }
      if (!drag.erasedIds.has(hit.note.id)) {
        drag.erasedIds.add(hit.note.id);
        S.removeNotes(clip, [hit.note.id]);
        redrawSoon();
      }
    }
  }
  function applyMuteHit(hit) {
    const { clip } = activeInfo();
    if (!clip) return;
    const n = hit.note;
    if (!!n.m !== drag.muteTarget) {
      if (drag.muteTarget) n.m = true; else delete n.m;
      drag.mutedAny = true;
      redrawSoon();
    }
  }

  function onGridMove(e) {
    const { x, y } = gridPos(e);
    hoverNote = pitchAtY(y);
    updateCursorInfo(x, y);

    if (!drag.mode) { updateHoverCursor(x, y); drawKeys(); return; }

    const rawTick = tickAtX(x);
    const alt = e.altKey;

    if (drag.mode === 'marquee') {
      drag.marquee.x1 = x;
      drag.marquee.y1 = y;
      redrawSoon();
      return;
    }
    if (drag.mode === 'slice') {
      drag.sliceTick = snapTick(rawTick, e.altKey);
      drag.sliceX = X(drag.sliceTick);
      redrawSoon();
      return;
    }
    if (drag.mode === 'erase') { eraseAt(x, y); return; }
    if (drag.mode === 'mute') {
      const hit = hitNote(x, y);
      if (hit) applyMuteHit(hit);
      return;
    }
    if (drag.mode === 'stretch') {
      // 画笔拖动调整长度
      const tick = snapTick(rawTick, alt);
      const len = Math.max(S.snapTicks() || 30, tick - drag.startTick);
      if (len !== drag.len) {
        drag.len = len;
        for (const id of drag.ids) {
          const n = drag.clip.notes.find((nn) => nn.id === id);
          if (n) n.l = Math.max(15, len);
        }
        S.extendClip(drag.clip, drag.startTick, drag.startTick + len);
        bus.emit('project', { transient: true });
      }
      return;
    }
    if (drag.mode === 'move' || drag.mode === 'resize') {
      const dTickRaw = snapTick(rawTick, alt) - snapTick(drag.tick0, alt);
      if (!drag.moved && Math.abs(x - drag.startX) < 3 && Math.abs(y - drag.startY) < 3) return;
      // Ctrl 拖动 = 复制
      if (!drag.dup && e.ctrlKey && drag.mode === 'move' && drag.moved) { /* 已在移动中，不复制 */ }
      if (!drag.moved && e.ctrlKey && drag.mode === 'move') {
        drag.dup = true;
        const copies = [];
        for (const it of drag.notes) {
          const cp = S.addNote(drag.clip, it.p, it.s, it.l, it.n.v);
          copies.push({ n: cp, s: cp.s, p: cp.p, l: cp.l });
        }
        drag.notes = copies;
        S.sel.notes = new Set(copies.map((c) => c.n.id));
        bus.emit('selection');
      }
      drag.moved = true;
      if (drag.mode === 'move') {
        const dPitch = snapPitch(pitchAtY(y)) - drag.pitch0;
        for (const it of drag.notes) {
          it.n.s = Math.max(-drag.clip.start, it.s + dTickRaw);
          it.n.p = clamp(it.p + dPitch, 0, 127);
        }
      } else {
        for (const it of drag.notes) {
          const endTick = snapTick(rawTick, alt);
          const startAbs = drag.clip.start + it.s;
          it.n.l = Math.max(15, endTick - startAbs);
        }
      }
      bus.emit('project', { transient: true });
    }
  }

  function onGridUp(e) {
    if (!drag.mode) return;
    const mode = drag.mode;

    if (mode === 'marquee') {
      const m = drag.marquee;
      const { clip } = activeInfo();
      if (clip) {
        const x0 = Math.min(m.x0, m.x1), x1 = Math.max(m.x0, m.x1);
        const y0 = Math.min(m.y0, m.y1), y1 = Math.max(m.y0, m.y1);
        const ids = [];
        if (x1 - x0 > 3 || y1 - y0 > 3) {
          for (const n of clip.notes) {
            const nx = X(clip.start + n.s), nw = Math.max(3, n.l * pxTick() - 1);
            const ny = Y(n.p);
            if (nx < x1 && nx + nw > x0 && ny < y1 && ny + view.keyH > y0) ids.push(n.id);
          }
        }
        let sel = ids;
        if (drag.additive) sel = Array.from(new Set([...S.sel.notes, ...ids]));
        S.sel.notes = new Set(sel);
        bus.emit('selection');
      }
    } else if (mode === 'slice') {
      const { clip } = activeInfo();
      if (clip && drag.sliceTick != null) {
        const rel = Math.round(drag.sliceTick) - clip.start;
        let count = 0;
        const add = [];
        for (const n of clip.notes) {
          if (n.s < rel && n.s + n.l > rel) {
            const rightLen = n.s + n.l - rel;
            const rn = { id: MC.nextId(), p: n.p, s: rel, l: rightLen, v: n.v };
            if (n.m) rn.m = true;
            add.push(rn);
            n.l = rel - n.s;
            count++;
          }
        }
        for (const rn of add) clip.notes.push(rn);
        if (count) S.commit('切割音符');
      }
    } else if (mode === 'erase') {
      if (drag.erased) S.commit('删除音符');
    } else if (mode === 'mute') {
      if (drag.mutedAny) S.commit('静音音符');
    } else if (mode === 'move' || mode === 'resize') {
      if (drag.moved) {
        // 扩展片段容纳移动后的音符
        let lo = Infinity, hi = -Infinity;
        for (const it of drag.notes) {
          lo = Math.min(lo, drag.clip.start + it.n.s);
          hi = Math.max(hi, drag.clip.start + it.n.s + it.n.l);
        }
        if (isFinite(lo)) S.extendClip(drag.clip, lo, hi);
        S.commit(mode === 'move' ? (drag.dup ? '复制音符' : '移动音符') : '调整音符长度');
      }
    }
    drag.mode = null;
    drag.marquee = null;
    drag.sliceX = null;
    redrawSoon();
  }

  function onGridDbl(e) {
    if (!ensureEditable()) return;
    const { x, y } = gridPos(e);
    const tick = snapTick(tickAtX(x), e.altKey);
    const pitch = snapPitch(pitchAtY(y));
    const placed = placeNotes(tick, pitch, S.ui.noteLen, S.ui.velocity, true);
    if (!placed) return;
    S.commit('写入音符');
    bus.emit('selection');
    if (placed.first) MC.audio.audition(placed.first.p, S.ui.velocity, 280);
  }

  function updateCursorInfo(x, y) {
    const tick = Math.max(0, Math.round(tickAtX(x)));
    const p = clamp(pitchAtY(y), 0, 127);
    PR.cursor = { tick, pitch: p };
    if (MC.app && MC.app.setCursorInfo) {
      const { track } = activeInfo();
      const info = track ? MC.instInfo(track.inst) : null;
      const drumName = info && info.drums && info.kit && MC.DRUMS[p] ? ' · ' + MC.DRUMS[p] : '';
      MC.app.setCursorInfo(MC.fmtPos(tick, S.project.timeSig) + ' · ' + MC.noteName(p) + drumName);
    }
  }

  function updateHoverCursor(x, y) {
    const tool = S.ui.tool;
    let cur = null;
    if (tool === 'draw') cur = cursors.pencil;
    else if (tool === 'erase') cur = cursors.eraser;
    else if (tool === 'slice') cur = cursors.slice;
    else if (tool === 'mute') cur = cursors.mute;
    else {
      const hit = hitNote(x, y);
      cur = hit && hit.edge === 'r' ? 'ew-resize' : hit ? 'move' : 'default';
    }
    if (el.grid.style.cursor !== cur) el.grid.style.cursor = cur;
  }

  /* ---------- 力度区交互 ---------- */
  function velPos(e) {
    const r = el.vel.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top, h: r.height };
  }
  function velApply(e) {
    const { clip } = activeInfo();
    if (!clip) return;
    const { x, y, h: hgt } = velPos(e);
    const tick = tickAtX(x);
    const v = clamp(Math.round((1 - (y - 2) / (hgt - 6)) * 127), 1, 127);
    // 命中该列的音符（含选中优先）
    let targets = clip.notes.filter((n) => {
      const nx = X(clip.start + n.s), nw = Math.max(2.5, n.l * pxTick());
      return x >= nx - 1 && x <= nx + nw + 1;
    });
    if (!targets.length) {
      // 按住拖动时，作用于划过的最近列的选中音符
      targets = clip.notes.filter((n) => S.sel.notes.has(n.id) && Math.abs(clip.start + n.s - tick) < (S.snapTicks() || 120));
    }
    for (const n of targets) n.v = v;
    if (targets.length) {
      drag.velVal = v;
      el.velVal.textContent = v;
      bus.emit('project', { transient: true });
    }
  }
  function onVelDown(e) {
    if (e.button !== 0) return;
    el.vel.setPointerCapture(e.pointerId);
    drag.mode = 'vel';
    drag.velChanged = false;
    velApply(e);
  }
  function onVelMove(e) {
    if (drag.mode === 'vel') { drag.velChanged = true; velApply(e); }
  }
  function onVelUp() {
    if (drag.mode === 'vel') {
      if (drag.velChanged) S.commit('调整力度');
      drag.mode = null;
    }
  }

  /* ---------- 琴键试听 ---------- */
  function keyPos(e) {
    const r = el.keys.getBoundingClientRect();
    return { y: e.clientY - r.top };
  }
  function onKeysDown(e) {
    if (e.button !== 0) return;
    el.keys.setPointerCapture(e.pointerId);
    drag.mode = 'keys';
    const p = clamp(pitchAtY(keyPos(e).y), 0, 127);
    drag.keyPitch = p;
    MC.audio.noteOn(p, 100);
  }
  function onKeysMove(e) {
    if (drag.mode !== 'keys') return;
    const p = clamp(pitchAtY(keyPos(e).y), 0, 127);
    if (p !== drag.keyPitch) {
      MC.audio.noteOff(drag.keyPitch);
      drag.keyPitch = p;
      MC.audio.noteOn(p, 100);
    }
  }
  function onKeysUp() {
    if (drag.mode === 'keys') {
      MC.audio.noteOff(drag.keyPitch);
      drag.mode = null;
    }
  }

  /* ---------- 标尺：点击定位 / 拖动设置循环 ---------- */
  function onRulerDown(e) {
    if (e.button !== 0) return;
    el.ruler.setPointerCapture(e.pointerId);
    const r = el.ruler.getBoundingClientRect();
    const tick = Math.max(0, tickAtX(e.clientX - r.left));
    if (e.shiftKey) {
      drag.mode = 'loopset';
      drag.loopStart = snapTick(tick, e.altKey);
      S.project.loop.start = drag.loopStart;
      S.project.loop.end = drag.loopStart + S.beatTicks();
      S.project.loop.on = true;
      bus.emit('project', { transient: true });
    } else {
      drag.mode = 'scrub';
      MC.transport.seek(snapTick(tick, true));
    }
  }
  function onRulerMove(e) {
    const r = el.ruler.getBoundingClientRect();
    const tick = Math.max(0, tickAtX(e.clientX - r.left));
    if (drag.mode === 'scrub') {
      MC.transport.seek(snapTick(tick, true));
    } else if (drag.mode === 'loopset') {
      const t = snapTick(tick, e.altKey);
      const a = Math.min(drag.loopStart, t), b = Math.max(drag.loopStart, t);
      S.project.loop.start = a;
      S.project.loop.end = Math.max(b, a + S.beatTicks());
      bus.emit('project', { transient: true });
    }
  }
  function onRulerUp() {
    if (drag.mode === 'loopset') {
      S.commit('设置循环');
    }
    if (drag.mode === 'scrub' || drag.mode === 'loopset') drag.mode = null;
  }

  /* ---------- 滚轮：滚动与缩放 ---------- */
  function onWheel(e) {
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) {
      // 缩放（以鼠标位置为中心）
      const r = el.grid.getBoundingClientRect();
      const x = e.clientX - r.left;
      const tickAt = tickAtX(x);
      const factor = e.deltaY < 0 ? 1.22 : 1 / 1.22;
      PR.zoomX(factor, x);
      return;
    }
    if (e.shiftKey) {
      view.scrollX = clamp(view.scrollX + e.deltaY * 1.6 / pxTick(), 0, maxScrollX());
      redrawAll();
      return;
    }
    view.scrollY = clamp(view.scrollY + e.deltaY * 0.9, 0, Math.max(0, contentHeight() - gridH()));
    redrawAll();
  }
  function onWheelX(e) {
    // 力度区/标尺上的滚轮 = 横向滚动
    e.preventDefault();
    view.scrollX = clamp(view.scrollX + (e.deltaY + e.deltaX) * 1.2 / pxTick(), 0, maxScrollX());
    redrawAll();
  }

  /* ---------------------------------------------------------
     缩放接口
     --------------------------------------------------------- */
  PR.zoomX = function (factor, centerX) {
    const cx = centerX == null ? gridW() / 2 : centerX;
    const tickAt = tickAtX(cx);
    view.pxBeat = clamp(view.pxBeat * factor, 8, 320);
    view.scrollX = Math.max(0, tickAt - cx / pxTick());
    redrawAll();
  };
  PR.zoomY = function (factor) {
    const midY = gridH() / 2;
    const pMid = pitchAtY(midY);
    view.keyH = clamp(view.keyH * factor, 7, 26);
    view.scrollY = clamp((127 - pMid) * view.keyH - midY, 0, Math.max(0, contentHeight() - gridH()));
    redrawAll();
  };
  PR.zoomFit = function () {
    const { clip } = activeInfo();
    let start = 0, end = S.songEnd();
    if (clip) { start = clip.start; end = Math.max(end, clip.start + clip.len); }
    end = Math.max(end, S.barTicks() * 4);
    const span = end - start + S.barTicks();
    view.pxBeat = clamp((gridW() / Math.max(1, span)) * PPQ, 8, 320);
    view.scrollX = Math.max(0, start - S.beatTicks());
    redrawAll();
  };
  /** 确保某个 tick 在视野内（播放跟随用） */
  PR.ensureVisible = function (tick) {
    const x = X(tick);
    if (x > gridW() - 30) {
      view.scrollX = Math.max(0, tick - Math.round(1.5 * S.barTicks()));
      redrawAll();
    } else if (x < 0) {
      view.scrollX = Math.max(0, tick - S.beatTicks());
      redrawAll();
    }
  };
  PR.tickToX = (tick) => X(tick);
  PR.gridMetrics = function () {
    const r = el.gridWrap.getBoundingClientRect();
    const body = el.body.getBoundingClientRect();
    return { left: r.left - body.left, w: r.width };
  };

  /* ---------------------------------------------------------
     初始化
     --------------------------------------------------------- */
  PR.init = function () {
    el = {
      body: document.getElementById('pianoroll'),
      keys: document.getElementById('prKeys'),
      ruler: document.getElementById('prRuler'),
      grid: document.getElementById('prGrid'),
      vel: document.getElementById('prVel'),
      gridWrap: document.querySelector('.pr-grid'),
      empty: document.getElementById('prEmpty'),
      velVal: document.getElementById('prVelVal'),
      corner: document.getElementById('prCorner'),
      pitchHint: document.getElementById('prPitchHint'),
    };
    cursors = {
      pencil: MC.iconCursor('pencil', 3, 21),
      eraser: MC.iconCursor('eraser', 6, 18, 'crosshair'),
      slice: MC.iconCursor('scissors', 8, 8, 'crosshair'),
      mute: MC.iconCursor('mute', 8, 8, 'pointer'),
    };

    el.grid.addEventListener('pointerdown', onGridDown);
    el.grid.addEventListener('pointermove', onGridMove);
    el.grid.addEventListener('pointerup', onGridUp);
    el.grid.addEventListener('dblclick', onGridDbl);
    el.grid.addEventListener('wheel', onWheel, { passive: false });
    el.grid.addEventListener('contextmenu', (e) => e.preventDefault());
    el.grid.addEventListener('pointerleave', () => {
      hoverNote = null;
      if (MC.app && MC.app.setCursorInfo) MC.app.setCursorInfo('');
      drawKeys();
    });

    el.vel.addEventListener('pointerdown', onVelDown);
    el.vel.addEventListener('pointermove', onVelMove);
    el.vel.addEventListener('pointerup', onVelUp);
    el.vel.addEventListener('wheel', onWheelX, { passive: false });
    el.ruler.addEventListener('wheel', onWheelX, { passive: false });

    el.keys.addEventListener('pointerdown', onKeysDown);
    el.keys.addEventListener('pointermove', onKeysMove);
    el.keys.addEventListener('pointerup', onKeysUp);
    el.keys.addEventListener('wheel', (e) => {
      e.preventDefault();
      view.scrollY = clamp(view.scrollY + e.deltaY * 0.9, 0, Math.max(0, contentHeight() - gridH()));
      redrawAll();
    }, { passive: false });

    el.ruler.addEventListener('pointerdown', onRulerDown);
    el.ruler.addEventListener('pointermove', onRulerMove);
    el.ruler.addEventListener('pointerup', onRulerUp);

    // 滚动条
    sbV = new ui.Scrollbar(document.getElementById('prVScroll'), 'v', {
      size: contentHeight,
      view: gridH,
      pos: () => view.scrollY,
      set: setScrollY,
    });
    sbH = new ui.Scrollbar(document.getElementById('prHScroll'), 'h', {
      size: () => contentWidth() / pxTick() * pxTick(),  // 单位 px
      view: gridW,
      pos: () => view.scrollX * pxTick(),
      set: (px) => { view.scrollX = clamp(px / pxTick(), 0, 1e9); redrawAll(); },
    });

    // 尺寸变化
    ui.onResize(el.gridWrap, redrawAll);
    ui.onResize(document.querySelector('.pr-keys'), drawKeys);

    // 初始视野：C3–C6 居中
    view.scrollY = (127 - 84) * view.keyH - 40;

    // 事件订阅
    bus.on('project', redrawSoon);
    bus.on('selection', redrawSoon);
    bus.on('ui', (a) => {
      if (!a || a.key !== 'snap') redrawSoon();
    });
    bus.on('theme', redrawAll);
    bus.on('live', (a) => {
      if (a.on) liveDown.add(a.pitch); else liveDown.delete(a.pitch);
      drawKeys();
    });
    bus.on('seek', redrawSoon);

    redrawAll();
  };
})();

/* ============================================================
   Music Composer III — arrange.js
   编排区：轨道头 + 片段时间线
   片段操作：选择 / 移动 / 缩放 / 复制 / 新建 / 右键菜单
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ, bus = MC.bus, clamp = MC.clamp, h = MC.h;
  const S = MC.store, ui = MC.ui;

  const AR = (MC.arrange = {});
  const ROW_H = 64;

  const view = { pxBeat: 30, scrollX: 0, scrollY: 0 };
  const pxTick = () => view.pxBeat / PPQ;
  const X = (tick) => (tick - view.scrollX) * pxTick();
  const tickAtX = (x) => view.scrollX + x / pxTick();

  let el = {};
  let sbV = null, sbH = null;

  function gridW() { return el.gridWrap.clientWidth; }
  function gridH() { return el.gridWrap.clientHeight; }
  function contentWidth() { return (S.songEnd() + S.barTicks() * 8) * pxTick(); }
  function contentHeight() { return S.project.tracks.length * ROW_H + ROW_H; }
  function maxScrollX() { return Math.max(0, (contentWidth() - gridW()) / pxTick()); }

  /* ---------------------------------------------------------
     轨道头（DOM）
     --------------------------------------------------------- */
  function renderHeaders() {
    const box = el.headers;
    box.innerHTML = '';
    const anySolo = S.anySolo();
    for (const tr of S.project.tracks) {
      const inst = MC.instInfo(tr.inst);
      const silent = S.isSilent(tr);
      const row = h('div', {
        class: 'trk' + (tr.id === S.sel.trackId ? ' sel' : '') + (silent ? ' dim' : ''),
        style: { '--c': tr.color, height: ROW_H + 'px' },
        data: { tip: tr.name, desc: MC.INSTRUMENTS.length ? inst.name : '' },
      });

      // 颜色条 → 换色
      const colorBtn = h('div', {
        class: 'trk-color',
        data: { tip: '轨道颜色', desc: '点击更换颜色' },
        onclick: (e) => {
          e.stopPropagation();
          ui.popover(colorBtn, (pop) => {
            pop.appendChild(h('div', { class: 'pop-title', text: '轨道颜色' }));
            const grid = h('div', { class: 'color-grid' });
            for (const c of MC.TRACK_COLORS) {
              grid.appendChild(h('button', {
                class: 'swatch' + (c === tr.color ? ' on' : ''),
                style: { '--c': c, background: c },
                onclick: () => { tr.color = c; S.commit('更换颜色'); ui.closePops(); },
              }));
            }
            pop.appendChild(grid);
          });
        },
      });

      // 名称与乐器
      const nameEl = h('span', {
        class: 'trk-name', text: tr.name,
        ondblclick: (e) => {
          e.stopPropagation();
          const input = h('input', {
            type: 'text', value: tr.name, maxlength: 30,
            onblur: done, onkeydown: (ev) => {
              if (ev.key === 'Enter') input.blur();
              if (ev.key === 'Escape') { input.value = tr.name; input.blur(); }
              ev.stopPropagation();
            },
          });
          function done() {
            const v = input.value.trim();
            if (v && v !== tr.name) { tr.name = v; S.commit('重命名轨道'); }
            else renderHeaders();
          }
          nameEl.innerHTML = '';
          nameEl.appendChild(input);
          input.focus();
          input.select();
        },
      });
      const instBtn = h('button', {
        class: 'trk-inst', text: inst.name,
        data: { tip: '更换乐器', desc: '点击选择其他音色' },
        onclick: (e) => {
          e.stopPropagation();
          MC.panels && MC.panels.instPicker(instBtn, tr);
        },
      });
      const row1 = h('div', { class: 'trk-row' },
        h('span', { class: 'trk-ic' }, MC.iconEl(inst.icon)), nameEl, instBtn);

      // 静音 / 独奏 / 音量
      const mBtn = h('button', {
        class: 'tb m' + (tr.mute ? ' on' : ''), text: 'M',
        data: { tip: '静音', desc: '快捷键 T' },
        onclick: (e) => { e.stopPropagation(); tr.mute = !tr.mute; S.commit('切换静音'); },
      });
      const sBtn = h('button', {
        class: 'tb s' + (tr.solo ? ' on' : ''), text: 'S',
        data: { tip: '独奏', desc: '只播放独奏轨道' },
        onclick: (e) => { e.stopPropagation(); tr.solo = !tr.solo; S.commit('切换独奏'); },
      });
      const vol = h('input', {
        type: 'range', class: 'trk-vol', min: 0, max: 1, step: 0.01, value: tr.vol,
        data: { tip: '轨道音量' },
        onclick: (e) => e.stopPropagation(),
        oninput: () => { tr.vol = +vol.value; bus.emit('project', { transient: true }); },
        onchange: () => S.commit('调整音量'),
      });
      const row2 = h('div', { class: 'trk-row trk-row2' }, mBtn, sBtn, vol);

      row.appendChild(colorBtn);
      row.appendChild(h('div', { class: 'trk-main' }, row1, row2));
      row.appendChild(h('div', { class: 'trk-meter' }, h('i', { data: { meter: tr.id } })));

      row.addEventListener('pointerdown', () => {
        if (S.sel.trackId !== tr.id) S.selectTrack(tr.id);
      });
      box.appendChild(row);
    }
    // 添加轨道按钮
    box.appendChild(h('button', {
      class: 'trk-add',
      onclick: () => { MC.commands.run('track.add'); },
    }, MC.iconEl('plus'), '添加轨道'));
    el.count.textContent = S.project.tracks.length ? S.project.tracks.length + ' 条' : '';
    syncHeaderScroll();
  }

  function syncHeaderScroll() {
    el.headers.style.transform = 'translateY(' + (-view.scrollY) + 'px)';
  }

  /* ---------------------------------------------------------
     标尺
     --------------------------------------------------------- */
  function drawRuler() {
    const { ctx, w, h: hgt } = ui.fitCanvas(el.ruler);
    const T = MC.theme.c;
    ctx.fillStyle = T.rulerBg;
    ctx.fillRect(0, 0, w, hgt);
    const bar = S.barTicks(), beat = S.beatTicks();
    const loop = S.project.loop;

    if (loop.on) {
      const x0 = X(loop.start), x1 = X(loop.end);
      ctx.fillStyle = T.loopFill;
      ctx.fillRect(x0, 0, x1 - x0, hgt);
      ctx.fillStyle = T.loop;
      ctx.fillRect(x0, 0, x1 - x0, 3);
      for (const xx of [x0, x1]) {
        ctx.beginPath();
        ctx.moveTo(xx, 3);
        ctx.lineTo(xx + (xx === x0 ? 6 : -6), 3);
        ctx.lineTo(xx, 10);
        ctx.closePath();
        ctx.fill();
      }
    }

    const pxB = view.pxBeat;
    const t0 = Math.max(0, tickAtX(0)), t1 = tickAtX(w);
    ctx.font = '10px ' + MC.theme.font;
    ctx.textBaseline = 'alphabetic';
    const stepBars = pxB * S.project.timeSig[0] < 14 ? 4 : pxB * S.project.timeSig[0] < 30 ? 2 : 1;
    const firstBar = Math.floor(t0 / bar);
    for (let b = firstBar; b * bar <= t1 + bar; b++) {
      const x = X(b * bar);
      if (x < -40) continue;
      if (x > w + 10) break;
      if (b % stepBars === 0) {
        ctx.fillStyle = T.rulerTick;
        ctx.fillRect(x, hgt - 9, 1, 9);
        ctx.fillStyle = T.text;
        ctx.textAlign = 'left';
        ctx.fillText(String(b + 1), x + 4, hgt - 8);
      } else {
        ctx.fillStyle = T.rulerTickDim;
        ctx.fillRect(x, hgt - 5, 1, 5);
      }
      if (pxB > 40) {
        for (let k = 1; k < S.project.timeSig[0]; k++) {
          ctx.fillStyle = T.rulerTickDim;
          ctx.fillRect(X(b * bar + k * beat), hgt - 5, 1, 5);
        }
      }
    }
  }

  /* ---------------------------------------------------------
     网格 + 片段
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
    ctx.clearRect(0, 0, w, hgt);
    ctx.fillStyle = T.arrBg;
    ctx.fillRect(0, 0, w, hgt);

    const tracks = S.project.tracks;
    const bar = S.barTicks(), beat = S.beatTicks();
    const pxB = view.pxBeat;
    const t0 = Math.max(0, tickAtX(0) - bar), t1 = tickAtX(w) + bar;

    // 选中轨道行底色 + 车道分隔线
    tracks.forEach((tr, i) => {
      const y = i * ROW_H - view.scrollY;
      if (y + ROW_H < 0 || y > hgt) return;
      if (tr.id === S.sel.trackId) {
        ctx.fillStyle = T.laneSel;
        ctx.fillRect(0, y, w, ROW_H);
      }
      ctx.fillStyle = T.lineLane;
      ctx.fillRect(0, y + ROW_H - 1, w, 1);
    });

    // 时间线
    for (let t = Math.floor(t0 / beat) * beat; t <= t1; t += beat) {
      if (t % bar === 0) continue;
      ctx.fillStyle = T.beat;
      ctx.fillRect(X(t), 0, 1, hgt);
    }
    for (let t = Math.floor(t0 / bar) * bar; t <= t1; t += bar) {
      ctx.fillStyle = T.bar;
      ctx.fillRect(X(t), 0, 1, hgt);
    }

    // 循环边界
    const loop = S.project.loop;
    if (loop.on) {
      ctx.fillStyle = MC.rgba('#3ddc97', 0.4);
      ctx.fillRect(X(loop.start), 0, 1, hgt);
      ctx.fillRect(X(loop.end) - 1, 0, 1, hgt);
    }

    // 片段
    ctx.font = '600 10.5px ' + MC.theme.font;
    ctx.textBaseline = 'alphabetic';
    tracks.forEach((tr, i) => {
      const y = i * ROW_H - view.scrollY;
      if (y + ROW_H < -4 || y > hgt + 4) return;
      for (const c of tr.clips) {
        const x = X(c.start), cw = c.len * pxTick();
        if (x + cw < 0 || x > w) continue;
        const sel = S.sel.clips.has(c.id) || c.id === S.sel.clipId;
        const active = c.id === S.sel.clipId;
        // 片段上下只留 1px：原来 6px 的内缩让右侧色块比左侧轨道头低一截，看起来整列没对齐
        const cy = y + 1, ch = ROW_H - 2;
        const base = tr.mute ? T.clipDim : tr.color;
        ctx.save();
        roundRect(ctx, x, cy, Math.max(4, cw), ch, 5);
        ctx.fillStyle = MC.mix(base, T.arrBg, tr.mute ? 0.55 : 0.16);
        ctx.fill();
        ctx.clip();

        // 顶部高光
        ctx.fillStyle = MC.rgba('#ffffff', 0.2);
        ctx.fillRect(x, cy, cw, 3);

        // 迷你音符预览
        if (c.notes.length && cw > 12) {
          let lo = 127, hi = 0;
          for (const n of c.notes) { lo = Math.min(lo, n.p); hi = Math.max(hi, n.p); }
          const span = Math.max(12, hi - lo + 1);
          ctx.fillStyle = MC.rgba('#10131a', tr.mute ? 0.18 : 0.42);
          const py0 = cy + 15, ph = ch - 19;
          for (const n of c.notes) {
            const nx = x + (n.s / c.len) * cw;
            const nw = Math.max(1.5, (n.l / c.len) * cw - 0.6);
            const ny = py0 + (1 - (n.p - lo + 1) / span) * (ph - 3);
            ctx.fillRect(nx, ny, nw, 2.5);
          }
        }
        // 名称
        if (cw > 20) {
          ctx.fillStyle = MC.mix(T.clipText, '#ffffff', 0.12);
          ctx.textAlign = 'left';
          const label = c.name || MC.instInfo(tr.inst).name;
          ctx.fillText(label, x + 6, cy + 11.5, cw - 10);
        }
        ctx.restore();

        // 边框
        roundRect(ctx, x + 0.5, cy + 0.5, Math.max(4, cw) - 1, ch - 1, 5);
        ctx.strokeStyle = active ? T.sel : sel ? MC.rgba('#ffffff', 0.55) : MC.rgba('#000000', 0.3);
        ctx.lineWidth = active ? 1.6 : 1;
        ctx.stroke();
        if (active) {
          ctx.fillStyle = T.sel;
          ctx.fillRect(x + 5, cy - 1.5, Math.min(20, cw - 10), 3);
        }
      }
    });

    // 框选
    if (drag.marquee) {
      const m = drag.marquee;
      ctx.fillStyle = T.marquee;
      ctx.strokeStyle = T.marqueeLine;
      const x = Math.min(m.x0, m.x1), y = Math.min(m.y0, m.y1);
      ctx.fillRect(x, y, Math.abs(m.x1 - m.x0), Math.abs(m.y1 - m.y0));
      ctx.strokeRect(x + 0.5, y + 0.5, Math.abs(m.x1 - m.x0) - 1, Math.abs(m.y1 - m.y0) - 1);
    }
  }

  /* ---------------------------------------------------------
     交互
     --------------------------------------------------------- */
  const drag = { mode: null, marquee: null };

  function redrawAll() {
    clampScroll();
    renderHeaders();
    drawRuler();
    drawGrid();
    if (sbV) { sbV.update(); sbH.update(); }
    AR.redrawPlayhead && AR.redrawPlayhead();
  }
  AR.redraw = redrawAll;
  let rafId = 0;
  function redrawSoon() {
    cancelAnimationFrame(rafId);
    rafId = requestAnimationFrame(() => {
      drawRuler();
      drawGrid();
      if (sbV) { sbV.update(); sbH.update(); }
      syncHeaderScroll();
      AR.redrawPlayhead && AR.redrawPlayhead();
    });
  }
  function redrawHeadersSoon() {
    cancelAnimationFrame(rafId);
    rafId = requestAnimationFrame(redrawAll);
  }
  function clampScroll() {
    view.scrollX = clamp(view.scrollX, 0, maxScrollX());
    view.scrollY = clamp(view.scrollY, 0, Math.max(0, contentHeight() - gridH()));
  }

  function gridPos(e) {
    const r = el.grid.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }
  function laneAt(y) {
    const i = Math.floor((y + view.scrollY) / ROW_H);
    return i >= 0 && i < S.project.tracks.length ? i : -1;
  }
  function hitClip(x, y) {
    const lane = laneAt(y);
    if (lane < 0) return null;
    const tr = S.project.tracks[lane];
    const tick = tickAtX(x);
    for (let i = tr.clips.length - 1; i >= 0; i--) {
      const c = tr.clips[i];
      const cx = X(c.start), cw = c.len * pxTick();
      if (x >= cx - 1 && x <= cx + cw + 1) {
        const edge = x > cx + cw - 7 ? 'r' : x < cx + 5 ? 'l' : '';
        return { track: tr, clip: c, edge, lane };
      }
    }
    return null;
  }

  function arrSnap(tick, alt) {
    const g = S.arrSnapTicks();
    if (!g || alt) return Math.round(tick);
    return Math.round(tick / g) * g;
  }

  function onDown(e) {
    if (e.button === 2) { onContext(e); return; }
    if (e.button !== 0) return;
    el.grid.setPointerCapture(e.pointerId);
    const { x, y } = gridPos(e);
    const hit = hitClip(x, y);
    drag.mode = null;
    drag.marquee = null;
    drag.moved = false;

    if (hit) {
      const c = hit.clip;
      if (e.ctrlKey || e.metaKey) {
        const sel = new Set(S.sel.clips);
        if (sel.has(c.id)) sel.delete(c.id); else sel.add(c.id);
        S.sel.clips = sel;
        bus.emit('selection');
        redrawSoon();
        return;
      }
      if (!S.sel.clips.has(c.id)) {
        S.sel.clips = new Set([c.id]);
      }
      if (S.sel.trackId !== hit.track.id || S.sel.clipId !== c.id) {
        S.sel.trackId = hit.track.id;
        S.sel.clipId = c.id;
        S.sel.notes.clear();
      }
      bus.emit('selection');

      drag.mode = hit.edge ? 'resize-' + hit.edge : 'move';
      drag.tick0 = tickAtX(x);
      drag.lane0 = hit.lane;
      drag.dup = false;
      drag.items = [];
      const list = S.selClips();
      const arr = list.length ? list : [{ track: hit.track, clip: c }];
      for (const it of arr) {
        drag.items.push({
          track: it.track, clip: it.clip,
          start: it.clip.start, len: it.clip.len,
          lane: S.project.tracks.indexOf(it.track),
        });
      }
      return;
    }

    // 空白：框选
    drag.mode = 'marquee';
    drag.marquee = { x0: x, y0: y, x1: x, y1: y };
    drag.additive = e.shiftKey;
    if (!e.shiftKey && S.sel.clips.size) {
      S.sel.clips.clear();
      bus.emit('selection');
    }
    redrawSoon();
  }

  function onMove(e) {
    const { x, y } = gridPos(e);
    if (!drag.mode) {
      // 悬停光标
      const hit = hitClip(x, y);
      el.grid.style.cursor = hit && hit.edge ? 'ew-resize' : hit ? 'move' : 'default';
      return;
    }
    if (drag.mode === 'marquee') {
      drag.marquee.x1 = x;
      drag.marquee.y1 = y;
      redrawSoon();
      return;
    }
    const rawTick = tickAtX(x);
    const lane = laneAt(y);
    if (!drag.moved && Math.abs(x) + Math.abs(y) >= 0 && Math.abs(tickAtX(x) - drag.tick0) * pxTick() < 3 && lane === drag.lane0) return;

    // Ctrl 拖动复制片段
    if (!drag.moved && e.ctrlKey && drag.mode === 'move') {
      drag.dup = true;
      const copies = [];
      for (const it of drag.items) {
        const cp = S.cloneClip(it.clip);
        it.track.clips.push(cp);
        copies.push({ track: it.track, clip: cp, start: it.start, len: it.len, lane: it.lane });
      }
      drag.items = copies;
      S.sel.clips = new Set(copies.map((c) => c.clip.id));
      bus.emit('selection');
    }
    drag.moved = true;
    const dTick = arrSnap(rawTick, e.altKey) - arrSnap(drag.tick0, e.altKey);
    const dLane = lane >= 0 ? lane - drag.lane0 : 0;

    for (const it of drag.items) {
      if (drag.mode === 'move') {
        it.clip.start = Math.max(0, it.start + dTick);
        // 跨轨道移动
        if (dLane) {
          const targetLane = clamp(it.lane + dLane, 0, S.project.tracks.length - 1);
          const target = S.project.tracks[targetLane];
          if (target && target !== it.track) {
            const idx = it.track.clips.indexOf(it.clip);
            if (idx >= 0) it.track.clips.splice(idx, 1);
            target.clips.push(it.clip);
            it.track = target;
            it.lane = targetLane;
            if (it.clip.id === S.sel.clipId) S.sel.trackId = target.id;
          }
        }
      } else if (drag.mode === 'resize-r') {
        it.clip.len = Math.max(S.beatTicks() / 2, it.len + dTick);
      } else if (drag.mode === 'resize-l') {
        const newStart = Math.min(it.start + it.len - S.beatTicks() / 2, Math.max(0, it.start + dTick));
        const d = newStart - it.start;
        it.clip.start = newStart;
        it.clip.len = it.len - d;
      }
    }
    bus.emit('project', { transient: true });
  }

  function onUp(e) {
    if (!drag.mode) return;
    if (drag.mode === 'marquee') {
      const m = drag.marquee;
      const x0 = Math.min(m.x0, m.x1), x1 = Math.max(m.x0, m.x1);
      const y0 = Math.min(m.y0, m.y1), y1 = Math.max(m.y0, m.y1);
      const ids = [];
      if (x1 - x0 > 3 || y1 - y0 > 3) {
        S.project.tracks.forEach((tr, i) => {
          const ly = i * ROW_H - view.scrollY;
          if (ly + ROW_H < y0 || ly > y1) return;
          for (const c of tr.clips) {
            const cx = X(c.start), cw = c.len * pxTick();
            if (cx < x1 && cx + cw > x0) ids.push(c.id);
          }
        });
      }
      S.sel.clips = new Set(drag.additive ? [...S.sel.clips, ...ids] : ids);
      bus.emit('selection');
      redrawSoon();
    } else if (drag.moved) {
      S.commit(drag.mode === 'move' ? (drag.dup ? '复制片段' : '移动片段') : '调整片段长度');
    }
    drag.mode = null;
    drag.marquee = null;
    redrawSoon();
  }

  function onDbl(e) {
    const { x, y } = gridPos(e);
    const hit = hitClip(x, y);
    if (hit) {
      // 双击片段 → 进入钢琴卷帘编辑
      S.setActiveClip(hit.clip.id);
      MC.app && MC.app.showBottomTab('pianoroll');
      MC.pianoroll.zoomFit();
      return;
    }
    // 双击空白 → 新建片段
    const lane = laneAt(y);
    if (lane < 0) {
      ui.toast('先在下方添加一条轨道', 'warn');
      return;
    }
    const tr = S.project.tracks[lane];
    const tick = arrSnap(tickAtX(x), e.altKey);
    const c = S.addClip(tr, Math.max(0, tick), S.barTicks());
    S.sel.trackId = tr.id;
    S.sel.clipId = c.id;
    S.sel.clips = new Set([c.id]);
    S.commit('新建片段');
    bus.emit('selection');
    ui.toast('已创建片段，双击可进入编辑', 'ok');
  }

  function onContext(e) {
    e.preventDefault();
    const { x, y } = gridPos(e);
    const hit = hitClip(x, y);
    if (!hit) return;
    if (!S.sel.clips.has(hit.clip.id)) {
      S.sel.clips = new Set([hit.clip.id]);
      S.sel.trackId = hit.track.id;
      S.sel.clipId = hit.clip.id;
      bus.emit('selection');
      redrawSoon();
    }
    const items = [
      { label: '编辑音符', icon: 'pencil', action: () => { S.setActiveClip(hit.clip.id); MC.app.showBottomTab('pianoroll'); } },
      { label: '重命名', icon: 'cursor', action: async () => {
        const v = await ui.prompt('片段名称', hit.clip.name);
        if (v != null) { hit.clip.name = v.trim(); S.commit('重命名片段'); }
      } },
      { sep: true },
      { label: '复制', icon: 'copy', key: 'Ctrl+C', action: () => MC.commands.run('edit.copy') },
      { label: '创建副本', icon: 'duplicate', key: 'Ctrl+D', action: () => MC.commands.run('edit.duplicate') },
      { label: '在播放头处分割', icon: 'split', key: 'Ctrl+E', action: () => MC.commands.run('edit.split') },
      { sep: true },
      { label: '删除片段', icon: 'trash', key: 'Del', danger: true, action: () => MC.commands.run('edit.delete') },
    ];
    ui.menu(items, e.clientX, e.clientY);
  }

  /* ---------- 标尺交互：同钢琴卷帘 ---------- */
  function onRulerDown(e) {
    if (e.button !== 0) return;
    el.ruler.setPointerCapture(e.pointerId);
    const r = el.ruler.getBoundingClientRect();
    const tick = Math.max(0, tickAtX(e.clientX - r.left));
    if (e.shiftKey) {
      drag.mode = 'loopset';
      drag.loopStart = arrSnap(tick, e.altKey);
      S.project.loop.start = drag.loopStart;
      S.project.loop.end = drag.loopStart + S.barTicks();
      S.project.loop.on = true;
      bus.emit('project', { transient: true });
    } else {
      drag.mode = 'scrub';
      MC.transport.seek(tick);
    }
  }
  function onRulerMove(e) {
    const r = el.ruler.getBoundingClientRect();
    const tick = Math.max(0, tickAtX(e.clientX - r.left));
    if (drag.mode === 'scrub') MC.transport.seek(tick);
    else if (drag.mode === 'loopset') {
      const t = arrSnap(tick, e.altKey);
      const a = Math.min(drag.loopStart, t), b = Math.max(drag.loopStart, t);
      S.project.loop.start = a;
      S.project.loop.end = Math.max(b, a + S.barTicks());
      bus.emit('project', { transient: true });
    }
  }
  function onRulerUp() {
    if (drag.mode === 'loopset') S.commit('设置循环');
    if (drag.mode === 'scrub' || drag.mode === 'loopset') drag.mode = null;
  }

  function onWheel(e) {
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) {
      const r = el.grid.getBoundingClientRect();
      AR.zoomX(e.deltaY < 0 ? 1.22 : 1 / 1.22, e.clientX - r.left);
      return;
    }
    if (e.shiftKey) {
      view.scrollX = clamp(view.scrollX + e.deltaY * 1.6 / pxTick(), 0, maxScrollX());
    } else {
      view.scrollY = clamp(view.scrollY + e.deltaY * 0.9, 0, Math.max(0, contentHeight() - gridH()));
    }
    redrawSoon();
  }

  AR.zoomX = function (factor, centerX) {
    const cx = centerX == null ? gridW() / 2 : centerX;
    const tickAt = tickAtX(cx);
    view.pxBeat = clamp(view.pxBeat * factor, 4, 200);
    view.scrollX = Math.max(0, tickAt - cx / pxTick());
    redrawSoon();
  };
  AR.zoomFit = function () {
    const end = Math.max(S.songEnd(), S.barTicks() * 4) + S.barTicks();
    view.pxBeat = clamp((gridW() / end) * PPQ, 4, 200);
    view.scrollX = 0;
    redrawSoon();
  };
  AR.ensureVisible = function (tick) {
    const x = X(tick);
    if (x > gridW() - 30) {
      view.scrollX = Math.max(0, tick - Math.round(1.5 * S.barTicks()));
      redrawSoon();
    } else if (x < 0) {
      view.scrollX = Math.max(0, tick - S.beatTicks());
      redrawSoon();
    }
  };
  AR.tickToX = (tick) => X(tick);
  AR.gridMetrics = function () {
    const r = el.gridWrap.getBoundingClientRect();
    const body = el.body.getBoundingClientRect();
    return { left: r.left - body.left, w: r.width };
  };

  /* ---------------------------------------------------------
     初始化
     --------------------------------------------------------- */
  AR.init = function () {
    el = {
      body: document.getElementById('arrBody'),
      headers: document.getElementById('arrHeaders'),
      ruler: document.getElementById('arrRuler'),
      grid: document.getElementById('arrGrid'),
      gridWrap: document.querySelector('.arr-grid'),
      count: document.getElementById('arrCount'),
    };

    el.grid.addEventListener('pointerdown', onDown);
    el.grid.addEventListener('pointermove', onMove);
    el.grid.addEventListener('pointerup', onUp);
    el.grid.addEventListener('dblclick', onDbl);
    el.grid.addEventListener('wheel', onWheel, { passive: false });
    el.grid.addEventListener('contextmenu', (e) => e.preventDefault());

    el.ruler.addEventListener('pointerdown', onRulerDown);
    el.ruler.addEventListener('pointermove', onRulerMove);
    el.ruler.addEventListener('pointerup', onRulerUp);
    el.ruler.addEventListener('wheel', (e) => {
      e.preventDefault();
      view.scrollX = clamp(view.scrollX + (e.deltaY + e.deltaX) * 1.2 / pxTick(), 0, maxScrollX());
      redrawSoon();
    }, { passive: false });

    sbV = new ui.Scrollbar(document.getElementById('arrVScroll'), 'v', {
      size: contentHeight,
      view: gridH,
      pos: () => view.scrollY,
      set: (px) => { view.scrollY = clamp(px, 0, Math.max(0, contentHeight() - gridH())); redrawSoon(); },
    });
    sbH = new ui.Scrollbar(document.getElementById('arrHScroll'), 'h', {
      size: () => contentWidth(),
      view: gridW,
      pos: () => view.scrollX * pxTick(),
      set: (px) => { view.scrollX = clamp(px / pxTick(), 0, maxScrollX()); redrawSoon(); },
    });

    ui.onResize(el.gridWrap, redrawSoon);

    bus.on('project', (a) => {
      if (a && a.transient) { redrawSoon(); return; }
      redrawHeadersSoon();
    });
    bus.on('selection', redrawHeadersSoon);
    bus.on('theme', redrawAll);
    bus.on('seek', redrawSoon);

    redrawAll();
  };
})();

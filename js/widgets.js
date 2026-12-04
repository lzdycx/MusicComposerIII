/* ============================================================
   Music Composer III — widgets.js
   通用界面控件：消息提示 / 悬浮提示 / 菜单 / 弹出框 / 对话框
               自绘滚动条 / 旋钮 / 推子
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, h = MC.h, clamp = MC.clamp;
  const ui = (MC.ui = MC.ui || {});

  const overlay = () => document.getElementById('overlay-root');

  /* ---------------------------------------------------------
     消息提示 toast
     --------------------------------------------------------- */
  let toastBox = null;
  ui.toast = function (msg, type, ms) {
    if (!toastBox) {
      toastBox = h('div', { class: 'toasts' });
      overlay().appendChild(toastBox);
    }
    const t = h('div', { class: 'toast' + (type ? ' ' + type : ''), text: msg });
    toastBox.appendChild(t);
    requestAnimationFrame(() => t.classList.add('show'));
    setTimeout(() => {
      t.classList.remove('show');
      setTimeout(() => t.remove(), 250);
    }, ms || 2100);
  };

  /* ---------------------------------------------------------
     悬浮提示 tooltip（读取 data-tip / data-desc / data-key）
     --------------------------------------------------------- */
  let tipEl = null, tipTimer = 0, tipTarget = null;
  function hideTip() {
    clearTimeout(tipTimer);
    if (tipEl) { tipEl.remove(); tipEl = null; }
    tipTarget = null;
  }
  ui.hideTip = hideTip;
  function showTip(target) {
    const title = target.dataset.tip;
    if (!title) return;
    hideTip();
    tipTarget = target;
    tipTimer = setTimeout(() => {
      if (tipTarget !== target || !document.contains(target)) return;
      const kids = [h('div', { class: 'tt-head' }, document.createTextNode(title))];
      if (target.dataset.key) {
        const kb = h('span', { style: { flex: '1' } });
        kids[0].appendChild(kb);
        kids[0].appendChild(h('kbd', { text: target.dataset.key }));
      }
      if (target.dataset.desc) kids.push(h('div', { class: 'tt-desc', text: target.dataset.desc }));
      tipEl = h('div', { class: 'tooltip' }, kids);
      overlay().appendChild(tipEl);
      const r = target.getBoundingClientRect();
      const tw = tipEl.offsetWidth, th = tipEl.offsetHeight;
      let x = clamp(r.left + r.width / 2 - tw / 2, 6, innerWidth - tw - 6);
      let y = r.bottom + 8;
      if (y + th > innerHeight - 6) y = r.top - th - 8;
      tipEl.style.left = x + 'px';
      tipEl.style.top = y + 'px';
    }, 420);
  }
  document.addEventListener('mouseover', (e) => {
    const t = e.target.closest && e.target.closest('[data-tip]');
    if (t !== tipTarget) { hideTip(); if (t) showTip(t); }
  });
  document.addEventListener('mousedown', hideTip, true);
  document.addEventListener('wheel', hideTip, { capture: true, passive: true });

  /* ---------------------------------------------------------
     浮层管理：任意时刻只有一组弹出层，点外面 / Esc 关闭
     --------------------------------------------------------- */
  let popStack = [];
  function closePops() {
    for (const p of popStack) p.remove();
    popStack = [];
    document.removeEventListener('mousedown', popAway, true);
    document.removeEventListener('keydown', popKey, true);
    MC.$$('.menu-btn.open').forEach((b) => b.classList.remove('open'));
  }
  ui.closePops = closePops;
  function popAway(e) {
    if (!popStack.some((p) => p.contains(e.target))) closePops();
  }
  function popKey(e) {
    if (e.key === 'Escape') { closePops(); e.stopPropagation(); }
  }
  function registerPop(el) {
    if (!popStack.length) {
      document.addEventListener('mousedown', popAway, true);
      document.addEventListener('keydown', popKey, true);
    }
    popStack.push(el);
  }
  function placePop(el, x, y, anchor) {
    overlay().appendChild(el);
    const w = el.offsetWidth, hh = el.offsetHeight;
    if (anchor) {
      const r = anchor.getBoundingClientRect();
      x = r.left;
      y = r.bottom + 4;
      if (x + w > innerWidth - 6) x = Math.max(6, r.right - w);
    }
    x = clamp(x, 6, Math.max(6, innerWidth - w - 6));
    y = clamp(y, 6, Math.max(6, innerHeight - hh - 6));
    el.style.left = x + 'px';
    el.style.top = y + 'px';
  }

  /* ---------------------------------------------------------
     菜单
     items: { label, icon, key, checked, disabled, danger, sub, action, sep, title, dot }
     --------------------------------------------------------- */
  ui.menu = function (items, x, y, anchor) {
    closePops();
    const el = buildMenu(items, closePops);
    registerPop(el);
    placePop(el, x, y, anchor);
    return el;
  };

  function buildMenu(items, closeAll) {
    const el = h('div', { class: 'menu' });
    let subTimer = 0;
    for (const it of items) {
      if (!it) continue;
      if (it.sep) { el.appendChild(h('div', { class: 'menu-sep' })); continue; }
      if (it.title) { el.appendChild(h('div', { class: 'menu-title', text: it.title })); continue; }
      const row = h('div', {
        class: 'menu-item' + (it.disabled ? ' disabled' : '') + (it.danger ? ' danger' : ''),
      });
      const ic = h('span', { class: 'mi-ic' });
      if (it.dot) ic.appendChild(h('i', { class: 'mi-dot', style: { background: it.dot } }));
      else if (it.checked) ic.appendChild(MC.iconEl('check'));
      else if (it.icon) ic.appendChild(MC.iconEl(it.icon));
      row.appendChild(ic);
      row.appendChild(h('span', { class: 'mi-label', text: it.label }));
      if (it.key) row.appendChild(h('span', { class: 'mi-key', text: it.key }));
      if (it.sub) row.appendChild(h('span', { class: 'mi-arrow' }, MC.iconEl('chevronRight')));
      el.appendChild(row);

      if (it.disabled) continue;
      if (it.sub) {
        row.addEventListener('mouseenter', () => {
          clearTimeout(subTimer);
          subTimer = setTimeout(() => {
            el.querySelectorAll('.menu-item.open').forEach((n) => n.classList.remove('open'));
            el.querySelectorAll(':scope > .menu.sub').forEach((n) => n.remove());
            row.classList.add('open');
            const sub = buildMenu(it.sub, closeAll);
            sub.classList.add('sub');
            registerPop(sub);
            overlay().appendChild(sub);
            const r = row.getBoundingClientRect();
            const w = sub.offsetWidth, hh = sub.offsetHeight;
            let sx = r.right - 2;
            if (sx + w > innerWidth - 6) sx = r.left - w + 2;
            sub.style.left = Math.max(6, sx) + 'px';
            sub.style.top = clamp(r.top - 5, 6, Math.max(6, innerHeight - hh - 6)) + 'px';
          }, 180);
        });
      } else {
        row.addEventListener('mouseenter', () => {
          clearTimeout(subTimer);
          el.querySelectorAll('.menu-item.open').forEach((n) => n.classList.remove('open'));
          for (const p of popStack) if (p.classList.contains('sub')) p.remove();
          popStack = popStack.filter((p) => !p.classList.contains('sub'));
        });
        row.addEventListener('click', () => {
          closeAll();
          if (it.action) it.action();
        });
      }
    }
    return el;
  }

  /* ---------------------------------------------------------
     弹出框（任意内容，锚定元素，点外关闭）
     --------------------------------------------------------- */
  ui.popover = function (anchor, build, width) {
    closePops();
    const el = h('div', { class: 'popover' });
    if (width) el.style.width = width + 'px';
    build(el, closePops);
    registerPop(el);
    placePop(el, 0, 0, anchor);
    return el;
  };

  /* ---------------------------------------------------------
     对话框
     --------------------------------------------------------- */
  ui.modal = function (opts) {
    const back = h('div', { class: 'modal-back' });
    const box = h('div', { class: 'modal' });
    if (opts.width) box.style.width = opts.width + 'px';
    const head = h('div', { class: 'modal-head' },
      h('span', { class: 'modal-title', text: opts.title || '' }));
    const closeBtn = h('button', { class: 'icon-btn', onclick: close }, MC.iconEl('x'));
    head.appendChild(closeBtn);
    const body = h('div', { class: 'modal-body' });
    if (typeof opts.body === 'string') body.appendChild(h('p', { class: 'modal-text', text: opts.body }));
    else if (opts.body) body.appendChild(opts.body);
    box.appendChild(head);
    box.appendChild(body);
    if (opts.buttons && opts.buttons.length) {
      const foot = h('div', { class: 'modal-foot' });
      for (const b of opts.buttons) {
        foot.appendChild(h('button', {
          class: 'btn' + (b.kind ? ' ' + b.kind : ''),
          onclick: () => { if (!b.action || b.action() !== false) close(); },
        }, b.icon ? MC.iconEl(b.icon) : null, b.label));
      }
      box.appendChild(foot);
    }
    back.appendChild(box);
    back.addEventListener('mousedown', (e) => { if (e.target === back && opts.dismiss !== false) close(); });
    overlay().appendChild(back);
    function close() { back.remove(); document.removeEventListener('keydown', onKey, true); }
    function onKey(e) {
      if (e.key === 'Escape' && opts.dismiss !== false) { close(); e.stopPropagation(); }
    }
    document.addEventListener('keydown', onKey, true);
    return { close, body, box };
  };

  ui.confirm = function (title, text, okLabel, danger) {
    return new Promise((resolve) => {
      ui.modal({
        title,
        body: text,
        buttons: [
          { label: '取消', action: () => { resolve(false); } },
          { label: okLabel || '确定', kind: danger ? 'danger' : 'primary', action: () => { resolve(true); } },
        ],
      });
    });
  };

  ui.prompt = function (title, def, placeholder) {
    return new Promise((resolve) => {
      const input = h('input', { type: 'text', value: def || '', placeholder: placeholder || '', maxlength: 60 });
      const m = ui.modal({
        title,
        body: input,
        buttons: [
          { label: '取消', action: () => { resolve(null); } },
          { label: '确定', kind: 'primary', action: () => { resolve(input.value); } },
        ],
      });
      input.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') { resolve(input.value); m.close(); }
      });
      setTimeout(() => { input.focus(); input.select(); }, 30);
    });
  };

  /* ---------------------------------------------------------
     自绘滚动条
     new ui.Scrollbar(el, 'v'|'h', {
       size: () => 总高度,   // 内容总尺寸（px）
       view: () => 可视尺寸,  // 视口（px）
       pos:  () => 当前位置,
       set:  (p) => 设置位置（内部自行 clamp 并触发重绘）
     })
     --------------------------------------------------------- */
  ui.Scrollbar = function (el, dir, ops) {
    el.classList.add(dir === 'v' ? 'sb-v' : 'sb-h');
    const thumb = h('div', { class: 'sb-thumb' });
    el.appendChild(thumb);

    function metrics() {
      const size = ops.size(), view = ops.view();
      const trackLen = (dir === 'v' ? el.clientHeight : el.clientWidth) - 6;
      if (size <= view + 0.5 || trackLen < 20) return null;
      const tl = Math.max(24, trackLen * view / size);
      return { size, view, trackLen, tl, max: size - view };
    }
    function update() {
      const m = metrics();
      if (!m) { el.classList.add('sb-off'); return; }
      el.classList.remove('sb-off');
      const pos = clamp(ops.pos(), 0, m.max);
      const off = 3 + (m.trackLen - m.tl) * (m.max ? pos / m.max : 0);
      if (dir === 'v') { thumb.style.height = m.tl + 'px'; thumb.style.transform = 'translateY(' + off + 'px)'; }
      else { thumb.style.width = m.tl + 'px'; thumb.style.transform = 'translateX(' + off + 'px)'; }
    }
    this.update = update;

    thumb.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      e.stopPropagation();
      const m = metrics();
      if (!m) return;
      el.classList.add('drag');
      thumb.setPointerCapture(e.pointerId);
      const startPos = ops.pos();
      const startCoord = dir === 'v' ? e.clientY : e.clientX;
      const scale = m.max / Math.max(1, m.trackLen - m.tl);
      const move = (ev) => {
        const d = ((dir === 'v' ? ev.clientY : ev.clientX) - startCoord) * scale;
        ops.set(startPos + d);
      };
      const up = () => {
        el.classList.remove('drag');
        thumb.removeEventListener('pointermove', move);
        thumb.removeEventListener('pointerup', up);
      };
      thumb.addEventListener('pointermove', move);
      thumb.addEventListener('pointerup', up);
    });
    // 点击轨道翻页
    el.addEventListener('pointerdown', (e) => {
      if (e.target !== el) return;
      const m = metrics();
      if (!m) return;
      const r = thumb.getBoundingClientRect();
      const before = dir === 'v' ? e.clientY < r.top : e.clientX < r.left;
      ops.set(ops.pos() + (before ? -1 : 1) * m.view * 0.9);
    });
  };

  /* ---------------------------------------------------------
     旋钮 knob（垂直拖动 / 滚轮，双击复位）
     ui.knob({ label, value, min, max, def, fmt, color, oninput, oncommit, tip })
     --------------------------------------------------------- */
  ui.knob = function (opts) {
    const min = opts.min == null ? 0 : opts.min;
    const max = opts.max == null ? 1 : opts.max;
    let val = opts.value == null ? min : opts.value;
    const NS = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(NS, 'svg');
    svg.setAttribute('viewBox', '0 0 30 30');
    const R = 10.5, CX = 15, CY = 15, A0 = 135, A1 = 405;
    const arc = (a0, a1) => {
      const p0 = [CX + R * Math.cos(a0 * Math.PI / 180), CY + R * Math.sin(a0 * Math.PI / 180)];
      const p1 = [CX + R * Math.cos(a1 * Math.PI / 180), CY + R * Math.sin(a1 * Math.PI / 180)];
      return 'M' + p0[0].toFixed(2) + ' ' + p0[1].toFixed(2) + 'A' + R + ' ' + R + ' 0 ' +
        (a1 - a0 > 180 ? 1 : 0) + ' 1 ' + p1[0].toFixed(2) + ' ' + p1[1].toFixed(2);
    };
    const track = document.createElementNS(NS, 'path');
    track.setAttribute('class', 'knob-track');
    track.setAttribute('d', arc(A0, A1));
    const valPath = document.createElementNS(NS, 'path');
    valPath.setAttribute('class', 'knob-val');
    const body = document.createElementNS(NS, 'circle');
    body.setAttribute('class', 'knob-body');
    body.setAttribute('cx', CX); body.setAttribute('cy', CY); body.setAttribute('r', 7.5);
    const ptr = document.createElementNS(NS, 'line');
    ptr.setAttribute('class', 'knob-ptr');
    ptr.setAttribute('x1', CX); ptr.setAttribute('y1', CY + 4.5);
    ptr.setAttribute('x2', CX); ptr.setAttribute('y2', CY - 6);
    svg.appendChild(track); svg.appendChild(valPath); svg.appendChild(body); svg.appendChild(ptr);
    const lbl = h('span', { class: 'knob-lbl', text: opts.label || '' });
    const el = h('div', { class: 'knob' }, svg, lbl);
    if (opts.color) el.style.setProperty('--c', opts.color);
    if (opts.tip) el.dataset.tip = opts.tip;
    if (opts.desc) el.dataset.desc = opts.desc;

    function render() {
      const t = (val - min) / (max - min || 1);
      valPath.setAttribute('d', arc(A0, A0 + (A1 - A0) * Math.max(0.004, t)));
      ptr.setAttribute('transform', 'rotate(' + (-135 + 270 * t) + ' ' + CX + ' ' + CY + ')');
    }
    function set(v, fire) {
      v = clamp(v, min, max);
      if (Math.abs(v - val) < 1e-9) return;
      val = v;
      render();
      if (fire !== false && opts.oninput) opts.oninput(val);
    }
    render();

    el.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      el.setPointerCapture(e.pointerId);
      const y0 = e.clientY, v0 = val;
      const range = max - min;
      const move = (ev) => {
        const d = (y0 - ev.clientY) / 120 * range * (ev.shiftKey ? 0.15 : 1);
        set(v0 + d);
      };
      const up = () => {
        el.removeEventListener('pointermove', move);
        el.removeEventListener('pointerup', up);
        if (opts.oncommit) opts.oncommit(val);
      };
      el.addEventListener('pointermove', move);
      el.addEventListener('pointerup', up);
    });
    el.addEventListener('wheel', (e) => {
      e.preventDefault();
      set(val + (e.deltaY < 0 ? 1 : -1) * (max - min) / 24);
      if (opts.oncommit) opts.oncommit(val);
    }, { passive: false });
    el.addEventListener('dblclick', () => {
      if (opts.def != null) { set(opts.def); if (opts.oncommit) opts.oncommit(val); }
    });
    return { el, set: (v) => set(v, false), get: () => val };
  };

  /* ---------------------------------------------------------
     推子 fader（拖动 / 滚轮，双击复位 0 dB）
     ui.fader({ value, def, color, oninput, oncommit })
     --------------------------------------------------------- */
  ui.fader = function (opts) {
    let val = opts.value == null ? 0.7 : opts.value;
    const trackEl = h('div', { class: 'fader-track' }, h('div', { class: 'fader-fill' }));
    const thumbEl = h('div', { class: 'fader-thumb' });
    const el = h('div', { class: 'fader' }, trackEl, thumbEl);
    if (opts.color) el.style.setProperty('--c', opts.color);
    function render() { el.style.setProperty('--t', val); }
    function set(v, fire) {
      v = clamp(v, 0, 1);
      if (Math.abs(v - val) < 1e-9) return;
      val = v;
      render();
      if (fire !== false && opts.oninput) opts.oninput(val);
    }
    render();
    el.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      el.setPointerCapture(e.pointerId);
      const apply = (ev) => {
        const r = el.getBoundingClientRect();
        const usable = r.height - 18;
        set(1 - (ev.clientY - r.top - 9) / usable);
      };
      apply(e);
      const move = (ev) => apply(ev);
      const up = () => {
        el.removeEventListener('pointermove', move);
        el.removeEventListener('pointerup', up);
        if (opts.oncommit) opts.oncommit(val);
      };
      el.addEventListener('pointermove', move);
      el.addEventListener('pointerup', up);
    });
    el.addEventListener('wheel', (e) => {
      e.preventDefault();
      set(val + (e.deltaY < 0 ? 0.03 : -0.03));
      if (opts.oncommit) opts.oncommit(val);
    }, { passive: false });
    el.addEventListener('dblclick', () => {
      set(opts.def != null ? opts.def : MC.dbToPos(0));
      if (opts.oncommit) opts.oncommit(val);
    });
    return { el, set: (v) => set(v, false), get: () => val };
  };

  /* ---------------------------------------------------------
     画布助手：按设备像素比设置画布尺寸，返回绘图上下文
     --------------------------------------------------------- */
  ui.fitCanvas = function (canvas) {
    const w = canvas.clientWidth, hgt = canvas.clientHeight;
    const dpr = window.devicePixelRatio || 1;
    const W = Math.max(1, Math.round(w * dpr)), H = Math.max(1, Math.round(hgt * dpr));
    if (canvas.width !== W || canvas.height !== H) {
      canvas.width = W;
      canvas.height = H;
    }
    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    return { ctx, w, h: hgt, dpr };
  };
  /** 监听容器尺寸变化并回调（自带 rAF 合流） */
  ui.onResize = function (el, fn) {
    let raf = 0;
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(fn);
    });
    ro.observe(el);
    return ro;
  };
})();

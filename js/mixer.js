/* ============================================================
   Music Composer III — mixer.js
   混音台：每条轨道一个通道条（声像 / 混响 / 延迟旋钮 + 推子 + 电平）
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, bus = MC.bus, h = MC.h;
  const S = MC.store, ui = MC.ui;

  const MX = (MC.mixer = {});
  let root = null;
  const meters = new Map();   // trackId → 电平条元素
  let masterMeterEls = [];

  function stripFor(track) {
    const inst = MC.instInfo(track.inst);
    const silent = S.isSilent(track);

    const el = h('div', {
      class: 'strip' + (track.id === S.sel.trackId ? ' sel' : '') + (silent ? ' dim' : ''),
      style: { '--c': track.color },
      onclick: () => S.selectTrack(track.id),
    });

    el.appendChild(h('div', { class: 'strip-name', text: track.name }));
    el.appendChild(h('div', { class: 'strip-inst' }, MC.iconEl(inst.icon), document.createTextNode(inst.name)));

    // 旋钮：声像 / 混响 / 延迟
    const knobs = h('div', { class: 'strip-knobs' });
    const defs = [
      { key: 'pan', label: '声像', min: -1, max: 1, def: 0, tip: '声像', desc: '双击回中' },
      { key: 'rev', label: '混响', min: 0, max: 1, def: inst.rev, tip: '混响发送', desc: '双击恢复默认' },
      { key: 'dly', label: '延迟', min: 0, max: 1, def: 0, tip: '延迟发送', desc: '双击归零' },
    ];
    const knobObjs = [];
    for (const d of defs) {
      const kn = ui.knob({
        label: d.label, min: d.min, max: d.max, def: d.def, value: track[d.key], tip: d.tip, desc: d.desc,
        oninput: (v) => { track[d.key] = v; bus.emit('project', { transient: true }); },
        oncommit: () => S.commit('调整' + d.label),
      });
      knobObjs.push({ kn, key: d.key });
      knobs.appendChild(kn.el);
    }
    el.appendChild(knobs);

    // 推子 + 刻度 + 电平
    const scale = h('div', { class: 'fader-scale' },
      [1, 0.8, 0.6, 0.4, 0.1].map((p) =>
        h('span', { style: { '--p': p }, text: MC.fmtDb(p).replace('.0', '') })));
    const fader = ui.fader({
      value: track.vol, color: track.color,
      oninput: (v) => { track.vol = v; dbEl.textContent = MC.fmtDb(v) + ' dB'; bus.emit('project', { transient: true }); },
      oncommit: () => S.commit('调整音量'),
    });
    const meter = h('div', { class: 'meter' }, h('i'));
    meters.set(track.id, meter.firstChild);
    el.appendChild(h('div', { class: 'strip-fader' }, scale, fader.el, meter));

    const dbEl = h('div', { class: 'strip-db', text: MC.fmtDb(track.vol) + ' dB' });
    el.appendChild(dbEl);

    // 静音 / 独奏
    const mBtn = h('button', {
      class: 'tb m' + (track.mute ? ' on' : ''), text: 'M',
      data: { tip: '静音' },
      onclick: (e) => { e.stopPropagation(); track.mute = !track.mute; S.commit('切换静音'); },
    });
    const sBtn = h('button', {
      class: 'tb s' + (track.solo ? ' on' : ''), text: 'S',
      data: { tip: '独奏' },
      onclick: (e) => { e.stopPropagation(); track.solo = !track.solo; S.commit('切换独奏'); },
    });
    el.appendChild(h('div', { class: 'strip-btns' }, mBtn, sBtn));

    el._fader = fader;
    el._knobs = knobObjs;
    el._track = track;
    return el;
  }

  function masterStrip() {
    const el = h('div', { class: 'strip master' });
    el.appendChild(h('div', { class: 'strip-name', text: '主输出' }));
    el.appendChild(h('div', { class: 'strip-inst' }, MC.iconEl('volume'), document.createTextNode('Master')));

    const scale = h('div', { class: 'fader-scale' },
      [1, 0.8, 0.6, 0.4, 0.1].map((p) =>
        h('span', { style: { '--p': p }, text: MC.fmtDb(p).replace('.0', '') })));
    const fader = ui.fader({
      value: S.project.master, color: '#8f8cff',
      oninput: (v) => {
        S.project.master = v;
        dbEl.textContent = MC.fmtDb(v) + ' dB';
        bus.emit('project', { transient: true });
      },
      oncommit: () => S.commit('调整主音量'),
    });
    const m1 = h('div', { class: 'meter' }, h('i'));
    const m2 = h('div', { class: 'meter' }, h('i'));
    masterMeterEls = [m1.firstChild, m2.firstChild];
    el.appendChild(h('div', { class: 'strip-fader' }, scale, fader.el, m1, m2));
    const dbEl = h('div', { class: 'strip-db', text: MC.fmtDb(S.project.master) + ' dB' });
    el.appendChild(dbEl);
    el._fader = fader;
    return el;
  }

  function render() {
    if (!root) return;
    root.innerHTML = '';
    meters.clear();
    for (const track of S.project.tracks) root.appendChild(stripFor(track));
    root.appendChild(masterStrip());
  }
  MX.render = render;

  /** 电平表刷新（由 app 的 rAF 循环调用） */
  MX.tickMeters = function () {
    if (!root || root.offsetParent === null) return;
    const lv = MC.audio.levels ? MC.audio.levels() : null;
    if (!lv) return;
    for (const [id, el] of meters) {
      const p = Math.min(1, (lv.tracks.get(id) || 0) * 1.4);
      el.style.clipPath = 'inset(' + ((1 - p) * 100).toFixed(1) + '% 0 0 0)';
    }
    const pm = Math.min(1, lv.master * 1.4);
    for (const el of masterMeterEls) {
      el.style.clipPath = 'inset(' + ((1 - pm) * 100).toFixed(1) + '% 0 0 0)';
    }
  };

  MX.init = function () {
    root = document.getElementById('mixer');
    bus.on('project', (a) => { if (!a || !a.transient) render(); });
    bus.on('selection', render);
    render();
  };
})();

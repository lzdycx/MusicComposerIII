/* ============================================================
   Music Composer III — panels.js
   左侧素材库（乐器 / 和弦 / 节奏）+ 右侧属性面板
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ, bus = MC.bus, h = MC.h, clamp = MC.clamp;
  const S = MC.store, ui = MC.ui;

  const PN = (MC.panels = {});

  /* ============================================================
     乐器选择弹出框（轨道头 / 属性面板共用）
     ============================================================ */
  PN.instPicker = function (anchor, track, onPicked) {
    ui.popover(anchor, (pop) => {
      pop.classList.add('inst-picker');
      pop.appendChild(h('div', { class: 'pop-title', text: '选择乐器 — ' + track.name }));
      for (const cat of MC.INST_CATS) {
        const all = MC.INSTRUMENTS.filter((i) => i.cat === cat.id);
        if (!all.length) continue;
        // 弹出框只显示每组前 8 个；完整音色库在左侧素材库里搜索
        const insts = all.slice(0, 8);
        pop.appendChild(h('div', { class: 'ip-cat', text: cat.name + (all.length > insts.length ? '（前 8 / 共 ' + all.length + '）' : '') }));
        const grid = h('div', { class: 'ip-grid' });
        for (const inst of insts) {
          grid.appendChild(h('button', {
            class: 'ip-item' + (track.inst === inst.id ? ' cur' : ''),
            onclick: () => {
              track.inst = inst.id;
              S.commit('更换乐器');
              ui.closePops();
              // 采样音色：先把采样解码好，再试听 / 播放（否则第一次按下会等解码甚至没声）
              if (MC.sampler && MC.sampler.warm) MC.sampler.warm(inst.id);
              MC.audio.audition(60, 100, 500, track.id);
              if (onPicked) onPicked(inst);
            },
          }, MC.iconEl(inst.icon), h('span', { text: inst.name })));
        }
        pop.appendChild(grid);
      }
      pop.appendChild(h('button', {
        class: 'btn sm',
        style: { marginTop: '6px' },
        onclick: () => { ui.closePops(); if (MC.panels && MC.panels.show) MC.panels.show('inst'); },
      }, '在素材库里挑选全部音色…'));
    }, 400);
  };

  /* ============================================================
     左侧素材库
     ============================================================ */
  let browserBody, browserFoot, curTab = 'inst', searchText = '';

  function renderBrowser() {
    if (!browserBody) return;
    browserBody.innerHTML = '';
    browserFoot.innerHTML = '';
    if (curTab === 'inst') renderInstTab();
    else if (curTab === 'chord') renderChordTab();
    else renderGrooveTab();
  }

  /* ---------- 乐器页 ---------- */
  function renderInstTab() {
    const search = h('div', { class: 'search' }, MC.iconEl('search'));
    const total = 15 + (MC.timbres && MC.timbres.installed ? MC.timbres.list.length : 0);
    const input = h('input', {
      type: 'search', placeholder: '搜索 ' + total + ' 个音色（名称 / 类别 / 标签）…', value: searchText,
      oninput: () => { searchText = input.value; renderBrowser(); },
    });
    search.appendChild(input);
    browserBody.appendChild(search);
    if (searchText) setTimeout(() => { input.focus(); input.setSelectionRange(999, 999); }, 0);

    const track = S.activeTrack();
    const q = searchText.trim().toLowerCase();
    const CAP = q ? 200 : 40;
    let any = false;
    for (const cat of MC.INST_CATS) {
      const all = MC.INSTRUMENTS.filter((i) => i.cat === cat.id && (!q || i.name.toLowerCase().includes(q) || i.id.includes(q) || (i.category || '').toLowerCase().includes(q)));
      if (!all.length) continue;
      any = true;
      const insts = all.slice(0, CAP);
      browserBody.appendChild(h('div', { class: 'list-group', text: cat.name + '（' + all.length + '）' }));
      for (const inst of insts) {
        const cur = track && track.inst === inst.id;
        // 音高覆盖角标：单采样 / 稀疏采样 / 打击单件 / 鼓组 要让人一眼看到
        const pm = inst.pitchMap;
        const badge = MC.timbres ? MC.timbres.pitchBadge(pm) : '';
        const desc = (inst.category || '') + (inst.sampled ? ' · 采样音色 · ' + (inst.zones || 1) + ' 个采样区' : ' · 内置合成音色')
          + (pm && pm.note ? ' · ' + pm.note : '') + '（点击换装 / 双击新建轨道）';
        const item = h('div', {
          class: 'inst-item' + (cur ? ' cur' : ''),
          data: { tip: inst.name, desc },
        },
          h('span', { class: 'inst-ic' }, MC.iconEl(inst.icon)),
          h('span', { class: 'inst-name', text: inst.name }),
          badge ? h('span', { class: 'inst-tag pitch ' + pm.kind, text: badge, data: { tip: badge, desc: pm.note } }) : null,
          cur ? h('span', { class: 'inst-tag', text: '当前' }) : null,
          inst.user ? h('button', {
            class: 'mini-btn',
            data: { tip: '删除导入的音色', desc: '采样文件会一起删除' },
            onclick: (e) => { e.stopPropagation(); if (MC.timbres) MC.timbres.remove(inst.id); },
          }, MC.iconEl('x')) : null,
          h('button', {
            class: 'mini-btn',
            data: { tip: '试听' },
            onclick: (e) => {
              e.stopPropagation();
              item.classList.add('hit');
              setTimeout(() => item.classList.remove('hit'), 200);
              pretouch(inst);
              MC.audio.audition(inst.drums ? 38 : 60, 100, inst.drums ? 300 : 600,
                track ? track.id : undefined);
            },
          }, MC.iconEl('play')),
          h('button', {
            class: 'mini-btn',
            data: { tip: '用此乐器新建轨道' },
            onclick: (e) => {
              e.stopPropagation();
              S.addTrack(inst.id);
              ui.toast('已添加轨道：' + inst.name, 'ok');
            },
          }, MC.iconEl('plus')),
        );
        item.addEventListener('click', () => {
          const tr = S.activeTrack();
          if (!tr) {
            S.addTrack(inst.id);
            ui.toast('已添加轨道：' + inst.name, 'ok');
            return;
          }
          if (tr.inst !== inst.id) {
            tr.inst = inst.id;
            S.commit('更换乐器');
            ui.toast(tr.name + ' → ' + inst.name, 'ok');
            pretouch(inst);
            if (MC.sampler && MC.sampler.warm) MC.sampler.warm(inst.id);
          }
          MC.audio.audition(inst.drums ? 38 : 60, 100, 500, tr.id);
        });
        item.addEventListener('dblclick', () => {
          S.addTrack(inst.id);
          ui.toast('已添加轨道：' + inst.name, 'ok');
        });
        browserBody.appendChild(item);
      }
      if (all.length > insts.length) {
        browserBody.appendChild(h('div', { class: 'empty-note', text: '还有 ' + (all.length - insts.length) + ' 个，输入关键词继续缩小范围' }));
      }
    }
    if (!any) browserBody.appendChild(h('div', { class: 'empty-note', text: '没有匹配「' + searchText + '」的乐器' }));
    browserFoot.textContent = '';
    if (MC.timbres && MC.timbres.installed) {
      browserFoot.append(
        h('span', { text: '本机音色库：' + (MC.timbres.list.length + 15) + ' 个音色（' + MC.timbres.banks.length + ' 个音色库，采样 32 kHz MP3）· 点击换装，双击新建轨道' }),
        h('span', { class: 'flex1' }),
        h('button', {
          class: 'btn sm',
          id: 'btnImportTimbres',
          data: { tip: '导入音色', desc: '选择装有 MP3 / WAV 的文件夹：自动检测根音；文件名带音名（C4、A#2…）时合成多采样音色。导入的音色在「我的音色」分组里，Agent 也能选到' },
          onclick: () => MC.timbres.import(),
        }, MC.iconEl('import'), '导入音色'),
      );
    } else {
      browserFoot.textContent = '点击乐器分配给当前轨道，双击新建轨道；未连接主机时使用 15 个内置合成音色。';
    }
  }

  /** 采样音色先预取最近采样，减少第一次发声的延迟 */
  function pretouch(inst) {
    if (inst && inst.sampled && MC.timbres) MC.timbres.warm(inst.id, inst.drums ? 60 : 60);
  }

  /* ---------- 和弦页 ---------- */
  let chordOpts = { seventh: false, octave: 3 };
  function renderChordTab() {
    const P = S.project;
    const box = h('div', { class: 'pane-pad' });

    box.appendChild(h('div', { class: 'key-banner' },
      h('b', { text: MC.keyLabel(P.key, P.scale) }),
      h('span', { text: '点击和弦试听并写入卷帘' })));

    const seventhSel = h('select', { ariaLabel: '和弦类型' },
      h('option', { value: 'triad', text: '三和弦' }),
      h('option', { value: 'seventh', text: '七和弦', selected: chordOpts.seventh }));
    seventhSel.value = chordOpts.seventh ? 'seventh' : 'triad';
    seventhSel.addEventListener('change', () => { chordOpts.seventh = seventhSel.value === 'seventh'; renderBrowser(); });
    const octSel = h('select', { ariaLabel: '八度' },
      [2, 3, 4].map((o) => h('option', { value: o, text: '八度 ' + o, selected: o === chordOpts.octave })));
    octSel.value = String(chordOpts.octave);
    octSel.addEventListener('change', () => { chordOpts.octave = +octSel.value; renderBrowser(); });
    box.appendChild(h('div', { class: 'opt-row' }, seventhSel, octSel));

    // 调内和弦矩阵
    const sc = MC.harmonyScale(P.scale);
    const flats = MC.useFlats(P.key, P.scale);
    const grid = h('div', { class: 'chord-grid' });
    for (let deg = 0; deg < 7; deg++) {
      const ch = MC.buildChord(P.key, sc.steps, deg, chordOpts.seventh, chordOpts.octave, flats);
      const card = h('button', {
        class: 'chord-card' + (deg === 0 ? ' tonic' : ''),
        data: { tip: ch.name + ' · ' + ch.roman, desc: '组成音：' + ch.notes },
      },
        h('span', { class: 'cc-deg', text: ch.roman }),
        h('span', { class: 'cc-name', text: ch.name }),
        h('span', { class: 'cc-notes', text: ch.notes }));
      card.addEventListener('click', () => {
        card.classList.add('hit');
        setTimeout(() => card.classList.remove('hit'), 180);
        insertChord(ch.pitches);
      });
      grid.appendChild(card);
    }
    // 提示卡补齐第 8 格
    grid.appendChild(h('div', { class: 'chord-tip', text: '写入位置：播放头 / 光标处' }));
    box.appendChild(grid);

    // 常用进行
    box.appendChild(h('div', { class: 'list-group', text: '常用进行', style: { padding: '4px 0 2px' } }));
    const PROG = [
      { name: 'I–V–vi–IV', deg: [0, 4, 5, 3], sub: '流行金曲进行' },
      { name: 'I–vi–IV–V', deg: [0, 5, 3, 4], sub: '50 年代经典' },
      { name: 'ii–V–I–VI', deg: [1, 4, 0, 5], sub: '爵士 turnaround' },
      { name: 'I–IV–I–V', deg: [0, 3, 0, 4], sub: '布鲁斯骨架' },
      { name: 'vi–IV–I–V', deg: [5, 3, 0, 4], sub: '伤感流行' },
    ];
    for (const pg of PROG) {
      const item = h('div', { class: 'prog-item', data: { tip: '写入这个进行', desc: '每个和弦一小节，从光标处开始' } },
        h('div', { class: 'prog-main' },
          h('div', { class: 'prog-name', text: pg.name }),
          h('div', { class: 'prog-sub', text: pg.sub })),
        h('button', {
          class: 'mini-btn', data: { tip: '写入工程' },
          onclick: (e) => {
            e.stopPropagation();
            writeProgression(pg.deg);
          },
        }, MC.iconEl('plus')));
      item.addEventListener('click', () => writeProgression(pg.deg));
      box.appendChild(item);
    }

    browserBody.appendChild(box);
    browserFoot.textContent = '和弦会按当前调式自动生成；写入长度为当前「新音符长度」的 4 倍。';
  }

  function insertChord(pitches) {
    const tr = S.activeTrack();
    for (const p of pitches) MC.audio.audition(p, 92, 700);
    if (!tr) { ui.toast('先添加一条轨道再写入和弦', 'warn'); return; }
    const tick = MC.pianoroll.cursor ? MC.pianoroll.cursor.tick : MC.transport.tick;
    const len = Math.max(S.ui.noteLen * 2, S.beatTicks());
    const notes = pitches.map((p) => ({ p, s: 0, l: len, v: 92 }));
    const n = S.insertNotes(Math.max(0, Math.round(tick)), notes, '写入和弦');
    if (n) ui.toast('已写入和弦（' + n + ' 音）', 'ok');
  }
  function writeProgression(degs) {
    const tr = S.activeTrack();
    if (!tr) { ui.toast('先添加一条轨道再写入进行', 'warn'); return; }
    const P = S.project;
    const sc = MC.harmonyScale(P.scale);
    const flats = MC.useFlats(P.key, P.scale);
    const bar = S.barTicks();
    let tick = Math.max(0, Math.round((MC.pianoroll.cursor ? MC.pianoroll.cursor.tick : MC.transport.tick) / bar) * bar);
    let count = 0;
    const all = [];
    degs.forEach((deg, i) => {
      const ch = MC.buildChord(P.key, sc.steps, deg, chordOpts.seventh, chordOpts.octave, flats);
      for (const p of ch.pitches) all.push({ p, s: i * bar, l: bar - 30, v: 88 });
      count++;
    });
    const n = S.insertNotes(tick, all, '写入和弦进行');
    if (n) ui.toast('已写入 ' + count + ' 个和弦的进行', 'ok');
    MC.app && MC.app.showBottomTab('pianoroll');
  }

  /* ---------- 节奏页 ---------- */
  const GROOVES = [
    { name: '基础流行 4/4', sub: '底鼓 1·3 拍，军鼓 2·4 拍', kit: true,
      pat: { 36: [0, 8], 38: [4, 12], 42: [0, 2, 4, 6, 8, 10, 12, 14] } },
    { name: '四踩舞步', sub: '底鼓每拍，开镲反拍', kit: true,
      pat: { 36: [0, 4, 8, 12], 38: [4, 12], 42: [0, 2, 4, 6, 8, 10, 12, 14], 46: [2, 6, 10, 14] } },
    { name: '嘻哈律动', sub: '懒散的后拍军鼓', kit: true,
      pat: { 36: [0, 7, 10], 38: [4, 12], 42: [0, 2, 4, 6, 8, 10, 11, 12, 14] } },
    { name: '摇滚驱动', sub: '八分底鼓推进', kit: true,
      pat: { 36: [0, 2, 8, 10], 38: [4, 12], 42: [0, 2, 4, 6, 8, 10, 12, 14], 49: [0] } },
    { name: '放克十六分', sub: '密集踩镲 + 幽灵军鼓', kit: true,
      pat: { 36: [0, 6, 10], 38: [4, 12, 15], 42: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] } },
    { name: '民谣刷奏', sub: '简洁的 6/8 感', kit: true,
      pat: { 36: [0, 8], 38: [8, 12], 42: [0, 3, 6, 9, 12, 15] } },
  ];
  function renderGrooveTab() {
    const box = h('div', { class: 'pane-pad' });
    box.appendChild(h('div', { class: 'key-banner' },
      h('b', { text: '节奏型' }),
      h('span', { text: '写入一小节鼓 pattern' })));
    for (const g of GROOVES) {
      const patEl = h('div', { class: 'groove-pat' });
      for (let step = 0; step < 16; step++) {
        let cls = step % 4 === 0 ? 'b' : '';
        if (g.pat[36] && g.pat[36].includes(step)) cls = 'on k';
        else if (g.pat[38] && g.pat[38].includes(step)) cls = 'on s';
        else if ((g.pat[42] && g.pat[42].includes(step)) || (g.pat[46] && g.pat[46].includes(step))) cls = 'on';
        patEl.appendChild(h('i', { class: cls }));
      }
      const item = h('div', { class: 'prog-item', data: { tip: g.name, desc: '写入到当前鼓轨道（从光标处）' } },
        h('div', { class: 'prog-main' },
          h('div', { class: 'prog-name', text: g.name }),
          h('div', { class: 'prog-sub', text: g.sub }),
          patEl),
        h('button', {
          class: 'mini-btn', data: { tip: '写入工程' },
          onclick: (e) => { e.stopPropagation(); writeGroove(g); },
        }, MC.iconEl('plus')));
      item.addEventListener('click', () => writeGroove(g));
      box.appendChild(item);
    }
    browserBody.appendChild(box);
    browserFoot.textContent = '提示：先在素材库「乐器」里选中一条鼓组轨道，节奏会写在播放头 / 光标位置。';
  }
  function writeGroove(g) {
    const tr = S.activeTrack();
    if (!tr) { ui.toast('先添加一条轨道', 'warn'); return; }
    if (!S.isDrum(tr)) ui.toast('当前轨道不是鼓组，仍会写入鼓键位音符', 'warn');
    const bar = S.barTicks();
    const stepLen = bar / 16;
    const base = Math.max(0, Math.round((MC.pianoroll.cursor ? MC.pianoroll.cursor.tick : MC.transport.tick) / bar) * bar);
    const notes = [];
    for (const p in g.pat) {
      for (const step of g.pat[p]) {
        const accent = step % 4 === 0;
        notes.push({ p: +p, s: step * stepLen, l: Math.round(stepLen * 0.9), v: accent ? 110 : 88 });
      }
    }
    const n = S.insertNotes(base, notes, '写入节奏型');
    if (n) {
      ui.toast('已写入 ' + n + ' 个鼓点', 'ok');
      MC.audio.audition(36, 110, 200);
      setTimeout(() => MC.audio.audition(38, 105, 200), 250);
    }
  }

  /* ============================================================
     右侧属性面板
     ============================================================ */
  let inspBody;

  function sec(icon, title, badge) {
    const body = h('div', { class: 'insp-body' });
    const el = h('div', { class: 'insp-sec' },
      h('div', { class: 'insp-head' }, MC.iconEl(icon), document.createTextNode(title),
        badge ? h('span', { class: 'insp-badge', text: badge }) : null),
      body);
    return { el, body };
  }
  function rowSlider(label, min, max, step, val, fmt, oninput, oncommit) {
    const input = h('input', { type: 'range', min, max, step, value: val });
    const out = h('output', { text: fmt(val) });
    input.addEventListener('input', () => {
      out.textContent = fmt(+input.value);
      oninput(+input.value);
    });
    if (oncommit) input.addEventListener('change', () => oncommit(+input.value));
    return h('div', { class: 'row' }, h('span', { class: 'lbl', text: label }),
      h('div', { class: 'row-slider' }, input, out));
  }

  function renderInspector() {
    if (!inspBody) return;
    inspBody.innerHTML = '';
    const track = S.activeTrack();
    const clip = S.activeClip();
    const notes = S.selNotes();

    if (!track) { renderProjectSec(); return; }
    renderTrackSec(track);
    if (clip) renderClipSec(track, clip);
    if (notes.length) renderNotesSec(notes);
  }

  /* ---------- 工程属性 ---------- */
  function renderProjectSec() {
    const P = S.project;
    const s = sec('note', '工程');
    s.body.appendChild(rowSlider('速度', 40, 240, 1, P.bpm, (v) => Math.round(v) + ' BPM',
      (v) => { P.bpm = v; bus.emit('project', { transient: true }); },
      () => S.commit('调整速度')));
    const s2 = sec('sliders', '开始创作');
    s2.body.appendChild(h('div', { class: 'insp-empty', text: '还没有轨道。点击编排区左上「添加轨道」，或在左侧素材库双击一件乐器。' }));
    inspBody.appendChild(s.el);
    inspBody.appendChild(s2.el);
  }

  /* ---------- 轨道属性 ---------- */
  function renderTrackSec(track) {
    const inst = MC.INST[track.inst] || MC.INST.piano;
    const s = sec('sliders', '轨道', inst.name);

    // 名称
    const nameInput = h('input', {
      type: 'text', value: track.name, maxlength: 30,
      onchange: () => {
        const v = nameInput.value.trim();
        if (v && v !== track.name) { track.name = v; S.commit('重命名轨道'); }
      },
    });
    s.body.appendChild(h('div', { class: 'row' }, h('span', { class: 'lbl', text: '名称' }), nameInput));

    // 乐器
    const instBtn = h('button', { class: 'btn sm', style: { width: '100%' } },
      MC.iconEl(inst.icon), document.createTextNode(inst.name), MC.iconEl('chevronDown', 'caret'));
    instBtn.addEventListener('click', () => PN.instPicker(instBtn, track));
    s.body.appendChild(h('div', { class: 'row' }, h('span', { class: 'lbl', text: '乐器' }), instBtn));

    // 音高覆盖提示：打击单件 / 单采样 / 稀疏采样 / 鼓组 让用户在写音符前就知道键位限制
    const pm = inst.pitchMap || null;
    if (pm && pm.note) {
      s.body.appendChild(h('div', { class: 'insp-hint' + (pm.warn ? ' warn' : ''), data: { tip: pm.label, desc: pm.note } },
        MC.iconEl('info'), h('span', { text: pm.note })));
    }

    // 颜色
    const sw = h('div', { class: 'swatches' });
    for (const c of MC.TRACK_COLORS) {
      sw.appendChild(h('button', {
        class: 'swatch' + (c === track.color ? ' on' : ''),
        style: { '--c': c, background: c },
        data: { tip: '轨道颜色' },
        onclick: () => { track.color = c; S.commit('更换颜色'); },
      }));
    }
    s.body.appendChild(h('div', { class: 'row' }, h('span', { class: 'lbl', text: '颜色' }), sw));

    // 滑杆组
    s.body.appendChild(rowSlider('音量', 0, 1, 0.01, track.vol, (v) => MC.fmtDb(v) + ' dB',
      (v) => { track.vol = v; bus.emit('project', { transient: true }); },
      () => S.commit('调整音量')));
    s.body.appendChild(rowSlider('声像', -1, 1, 0.01, track.pan, (v) => MC.fmtPan(v),
      (v) => { track.pan = v; bus.emit('project', { transient: true }); },
      () => S.commit('调整声像')));
    s.body.appendChild(rowSlider('混响', 0, 1, 0.01, track.rev, (v) => MC.fmtPct(v),
      (v) => { track.rev = v; bus.emit('project', { transient: true }); },
      () => S.commit('调整混响')));
    s.body.appendChild(rowSlider('延迟', 0, 1, 0.01, track.dly, (v) => MC.fmtPct(v),
      (v) => { track.dly = v; bus.emit('project', { transient: true }); },
      () => S.commit('调整延迟')));

    // 静音独奏 + 操作
    const mBtn = h('button', {
      class: 'btn sm m' + (track.mute ? ' on' : ''),
      onclick: () => { track.mute = !track.mute; S.commit('切换静音'); },
    }, '静音');
    const sBtn = h('button', {
      class: 'btn sm s' + (track.solo ? ' on' : ''),
      onclick: () => { track.solo = !track.solo; S.commit('切换独奏'); },
    }, '独奏');
    s.body.appendChild(h('div', { class: 'btn-row' }, mBtn, sBtn));

    s.body.appendChild(h('div', { class: 'btn-row' },
      h('button', { class: 'btn sm', onclick: () => MC.commands.run('track.duplicate') }, MC.iconEl('duplicate'), '复制轨道'),
      h('button', {
        class: 'btn sm danger',
        onclick: () => MC.commands.run('track.remove'),
      }, MC.iconEl('trash'), '删除')));

    inspBody.appendChild(s.el);
  }

  /* ---------- 片段属性 ---------- */
  function renderClipSec(track, clip) {
    const s = sec('layers', '片段', clip.notes.length + ' 个音符');

    const nameInput = h('input', {
      type: 'text', value: clip.name, placeholder: track.name, maxlength: 30,
      onchange: () => { clip.name = nameInput.value.trim(); S.commit('重命名片段'); },
    });
    s.body.appendChild(h('div', { class: 'row' }, h('span', { class: 'lbl', text: '名称' }), nameInput));

    // 位置 / 长度步进器
    function stepper(label, get, set, fmt) {
      const val = h('span', { class: 'val', text: fmt(get()) });
      const refresh = () => { val.textContent = fmt(get()); };
      const minus = h('button', { class: 'icon-btn sm', onclick: () => { set(get() - 1); refresh(); } }, MC.iconEl('minus'));
      const plus = h('button', { class: 'icon-btn sm', onclick: () => { set(get() + 1); refresh(); } }, MC.iconEl('plus'));
      return h('div', { class: 'row' }, h('span', { class: 'lbl', text: label }),
        h('div', { class: 'stepper' }, minus, val, plus));
    }
    const bar = () => S.barTicks();
    s.body.appendChild(stepper('位置',
      () => Math.round(clip.start / bar()),
      (b) => { clip.start = Math.max(0, b * bar()); S.commit('移动片段'); renderInspector(); },
      (b) => '第 ' + (b + 1) + ' 小节'));
    s.body.appendChild(stepper('长度',
      () => Math.round(clip.len / bar()),
      (b) => { clip.len = Math.max(1, b) * bar(); S.commit('调整片段长度'); renderInspector(); },
      (b) => b + ' 小节'));

    s.body.appendChild(h('div', { class: 'btn-row' },
      h('button', { class: 'btn sm', onclick: () => MC.commands.run('edit.duplicate') }, MC.iconEl('duplicate'), '副本'),
      h('button', { class: 'btn sm', onclick: () => MC.commands.run('edit.split') }, MC.iconEl('split'), '分割'),
      h('button', { class: 'btn sm danger', onclick: () => MC.commands.run('edit.delete') }, MC.iconEl('trash'), '删除')));

    inspBody.appendChild(s.el);
  }

  /* ---------- 音符属性 ---------- */
  function renderNotesSec(notes) {
    const s = sec('piano', '音符', notes.length + ' 个选中');
    const first = notes[0];
    const multi = notes.length > 1;

    const info = h('div', { class: 'insp-empty' });
    if (multi) {
      const lo = Math.min(...notes.map((n) => n.p)), hi = Math.max(...notes.map((n) => n.p));
      info.textContent = '音域 ' + MC.noteName(lo) + ' – ' + MC.noteName(hi);
    } else {
      info.textContent = MC.noteName(first.p) + ' · 力度 ' + first.v + ' · 长度 ' +
        (MC.LENGTHS.find((L) => Math.abs(L.ticks - first.l) < 30) || { name: first.l + ' tick' }).name;
    }
    s.body.appendChild(info);

    s.body.appendChild(h('div', { class: 'btn-row' },
      h('button', { class: 'btn sm', onclick: () => S.transform('transpose', 12) }, '+8度'),
      h('button', { class: 'btn sm', onclick: () => S.transform('transpose', -12) }, '-8度'),
      h('button', { class: 'btn sm', onclick: () => S.transform('transpose', 1) }, '+半音'),
      h('button', { class: 'btn sm', onclick: () => S.transform('transpose', -1) }, '-半音')));
    s.body.appendChild(h('div', { class: 'btn-row' },
      h('button', { class: 'btn sm', onclick: () => S.transform('quantize') }, MC.iconEl('grid'), '量化'),
      h('button', { class: 'btn sm', onclick: () => S.transform('humanize') }, '人性化'),
      h('button', { class: 'btn sm', onclick: () => S.transform('legato') }, '连奏')));
    s.body.appendChild(h('div', { class: 'btn-row' },
      h('button', { class: 'btn sm', onclick: () => S.transform('mute') }, MC.iconEl('mute'), '静音切换'),
      h('button', { class: 'btn sm danger', onclick: () => MC.commands.run('edit.delete') }, MC.iconEl('trash'), '删除')));

    inspBody.appendChild(s.el);
  }

  /* ============================================================
     初始化
     ============================================================ */
  /** 打开素材库并切到某个页（供轨道头「更多音色」等调用） */
  PN.show = function (tab) {
    const panel = document.getElementById('browser');
    if (panel && panel.style.display === 'none') {
      panel.style.display = '';
      MC.prefs.set('browser', true);
    }
    if (tab && tab !== curTab) {
      curTab = tab;
      MC.$$('#browserTabs .seg-btn').forEach((b) => b.classList.toggle('on', b.dataset.tab === tab));
      renderBrowser();
    }
    const input = browserBody && browserBody.querySelector('input[type=search]');
    if (input) input.focus();
  };

  /** 重绘素材库（音色库加载完成后调用） */
  PN.refresh = function () { renderBrowser(); };

  PN.init = function () {
    browserBody = document.getElementById('browserBody');
    browserFoot = document.getElementById('browserFoot');
    inspBody = document.getElementById('inspectorBody');

    MC.$$('#browserTabs .seg-btn').forEach((btn) => {
      btn.addEventListener('click', () => {
        curTab = btn.dataset.tab;
        MC.$$('#browserTabs .seg-btn').forEach((b) => b.classList.toggle('on', b === btn));
        renderBrowser();
      });
    });

    bus.on('project', (a) => {
      if (a && a.transient) return;
      renderInspector();
      if (curTab === 'inst') renderBrowser();
    });
    bus.on('selection', () => {
      renderInspector();
      if (curTab === 'inst') renderBrowser();
    });

    renderBrowser();
    renderInspector();
  };
})();

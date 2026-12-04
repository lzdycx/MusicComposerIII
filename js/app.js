/* ============================================================
   Music Composer III — app.js
   启动装配：走带栏 / 菜单 / 状态栏 / 面板切换 / 帮助
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ, bus = MC.bus, h = MC.h, clamp = MC.clamp;
  const S = MC.store, ui = MC.ui;

  const app = (MC.app = {});
  const $ = MC.$, $$ = MC.$$;

  /* ============================================================
     走带栏与 LCD
     ============================================================ */
  let lcdPos, lcdTime, lcdBpm, masterVol, masterDb, masterMeter;
  let lastLcdText = '';

  function tickToSec(tick) {
    return tick * 60 / (S.project.bpm * PPQ);
  }

  function frame() {
    requestAnimationFrame(frame);
    const T = MC.transport;
    const tick = T.tick;

    // LCD
    const posText = MC.fmtPos(Math.floor(tick), S.project.timeSig);
    const timeText = MC.fmtTime(tickToSec(tick));
    const key = posText + '|' + timeText;
    if (key !== lastLcdText) {
      lastLcdText = key;
      lcdPos.textContent = posText;
      lcdTime.textContent = timeText;
    }

    // 播放头
    placePlayhead($('#prPlayhead'), MC.pianoroll, tick);
    placePlayhead($('#arrPlayhead'), MC.arrange, tick);

    // 播放跟随
    if (T.playing && S.ui.follow) {
      MC.pianoroll.ensureVisible(tick);
      MC.arrange.ensureVisible(tick);
    }

    // 电平
    MC.mixer.tickMeters();
    const lv = MC.audio.levels ? MC.audio.levels() : null;
    if (lv && masterMeter) {
      const p = Math.min(1, lv.master * 1.4);
      for (const bar of masterMeter) {
        bar.style.clipPath = 'inset(0 ' + ((1 - p) * 100).toFixed(1) + '% 0 0)';
      }
    }
  }

  function placePlayhead(el, view, tick) {
    if (!el || !view || !view.gridMetrics) return;
    const m = view.gridMetrics();
    const x = m.left + view.tickToX(tick);
    if (x < m.left - 2 || x > m.left + m.w + 2) {
      el.style.opacity = '0';
    } else {
      el.style.opacity = '1';
      el.style.transform = 'translateX(' + x + 'px)';
    }
  }

  /* ---------- BPM 调整：拖动 / 双击输入 / TAP ---------- */
  function wireBpm() {
    const box = $('#bpmBox');
    let dragging = false;
    box.addEventListener('pointerdown', (e) => {
      if (e.target.tagName === 'INPUT') return;
      dragging = true;
      box.setPointerCapture(e.pointerId);
      const y0 = e.clientY, b0 = S.project.bpm;
      const move = (ev) => {
        const v = clamp(b0 + (y0 - ev.clientY) * (ev.shiftKey ? 0.1 : 1), 20, 300);
        if (v !== S.project.bpm) {
          S.project.bpm = Math.round(v * 10) / 10;
          lcdBpm.textContent = MC.fmtBpm(S.project.bpm);
          bus.emit('project', { transient: true });
        }
      };
      const up = () => {
        box.removeEventListener('pointermove', move);
        box.removeEventListener('pointerup', up);
        S.commit('调整速度');
      };
      box.addEventListener('pointermove', move);
      box.addEventListener('pointerup', up);
    });
    box.addEventListener('dblclick', (e) => {
      if (e.target.tagName === 'INPUT') return;
      const input = h('input', {
        type: 'text', value: MC.fmtBpm(S.project.bpm),
        onblur: done,
        onkeydown: (ev) => {
          if (ev.key === 'Enter') input.blur();
          if (ev.key === 'Escape') { input.value = ''; input.blur(); }
          ev.stopPropagation();
        },
      });
      function done() {
        const v = parseFloat(input.value);
        if (isFinite(v) && v >= 20 && v <= 300) {
          S.project.bpm = Math.round(v * 100) / 100;
          S.commit('调整速度');
        }
        input.replaceWith(lcdBpm);
        lcdBpm.textContent = MC.fmtBpm(S.project.bpm);
      }
      lcdBpm.replaceWith(input);
      input.focus();
      input.select();
    });
    box.addEventListener('wheel', (e) => {
      e.preventDefault();
      S.project.bpm = clamp(Math.round((S.project.bpm + (e.deltaY < 0 ? 1 : -1)) * 10) / 10, 20, 300);
      S.commit('调整速度');
    }, { passive: false });

    // TAP 测速
    const tapBtn = $('#btnTap');
    let taps = [];
    tapBtn.addEventListener('click', () => {
      const now = performance.now();
      taps = taps.filter((t) => now - t < 2400);
      taps.push(now);
      tapBtn.classList.add('hit');
      setTimeout(() => tapBtn.classList.remove('hit'), 120);
      if (taps.length >= 3) {
        const spans = [];
        for (let i = 1; i < taps.length; i++) spans.push(taps[i] - taps[i - 1]);
        const avg = spans.reduce((a, b) => a + b, 0) / spans.length;
        S.project.bpm = clamp(Math.round(60000 / avg), 20, 300);
        S.commit('敲击测速');
        ui.toast('测速结果：' + MC.fmtBpm(S.project.bpm) + ' BPM', 'ok');
      }
    });
  }

  /* ============================================================
     顶部下拉菜单
     ============================================================ */
  function wireMenus() {
    const nav = $('#menus');
    let openBtn = null;
    nav.addEventListener('pointerdown', (e) => {
      const btn = e.target.closest('.menu-btn');
      if (!btn) return;
      e.preventDefault();
      if (openBtn === btn) { ui.closePops(); openBtn = null; return; }
      open(btn);
    });
    nav.addEventListener('pointerover', (e) => {
      const btn = e.target.closest('.menu-btn');
      if (btn && openBtn && btn !== openBtn) open(btn);
    });
    document.addEventListener('mousedown', (e) => {
      if (!nav.contains(e.target)) openBtn = null;
    }, true);
    function open(btn) {
      openBtn = btn;
      $$('.menu-btn', nav).forEach((b) => b.classList.toggle('open', b === btn));
      const menus = MC.commands.buildMenus();
      ui.menu(menus[btn.dataset.menu] || [], 0, 0, btn);
      // 菜单关闭时去掉高亮
      const iv = setInterval(() => {
        if (!document.querySelector('.menu')) {
          btn.classList.remove('open');
          openBtn = null;
          clearInterval(iv);
        }
      }, 120);
    }
  }

  /* ============================================================
     底部面板：钢琴卷帘 / 混音台
     ============================================================ */
  app.showBottomTab = function (name) {
    S.ui.bottomTab = name;
    $$('#bottomTabs .tab').forEach((t) => t.classList.toggle('on', t.dataset.tab === name));
    $('#pianoroll').hidden = name !== 'pianoroll';
    $('#mixer').hidden = name !== 'mixer';
    $('#prToolbar').style.display = name === 'pianoroll' ? '' : 'none';
    $('#prZoomGroup').style.visibility = name === 'pianoroll' ? '' : 'hidden';
    $('#prClipInfo').style.visibility = name === 'pianoroll' ? '' : 'hidden';
    if (name === 'pianoroll') MC.pianoroll.redraw();
  };

  /* ---------- 上下分栏拖动 ---------- */
  function wireSplitter() {
    const sp = $('#splitter');
    const center = $('#center');
    sp.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      sp.classList.add('drag');
      sp.setPointerCapture(e.pointerId);
      const move = (ev) => {
        const r = center.getBoundingClientRect();
        const pct = clamp((ev.clientY - r.top) / r.height, 0.12, 0.75);
        center.style.setProperty('--arr-h', (pct * 100).toFixed(2) + '%');
      };
      const up = () => {
        sp.classList.remove('drag');
        sp.removeEventListener('pointermove', move);
        sp.removeEventListener('pointerup', up);
        MC.pianoroll.redraw();
        MC.arrange.redraw();
      };
      sp.addEventListener('pointermove', move);
      sp.addEventListener('pointerup', up);
    });
    sp.addEventListener('dblclick', () => {
      center.style.removeProperty('--arr-h');
      MC.pianoroll.redraw();
      MC.arrange.redraw();
    });
  }

  /* ---------- 焦点跟踪 ---------- */
  function wireFocus() {
    const sync = () => {
      $('#arrange').classList.toggle('focused', S.ui.focus === 'arrange');
      $('#bottom').classList.toggle('focused', S.ui.focus === 'pianoroll');
    };
    $('#arrange').addEventListener('pointerdown', () => { S.setFocus('arrange'); });
    $('#bottom').addEventListener('pointerdown', () => { S.setFocus('pianoroll'); });
    bus.on('ui', (a) => { if (!a || a.key === 'focus') sync(); });
    sync();
  }

  /* ============================================================
     状态栏
     ============================================================ */
  let stHint, stCursor, stSel, stTyping, stAudio;
  app.setCursorInfo = (text) => { stCursor.textContent = text; };
  app.setHint = (text) => { stHint.textContent = text; };

  function updateSelInfo() {
    const nn = S.sel.notes.size, nc = S.sel.clips.size;
    stSel.textContent = nn ? '已选 ' + nn + ' 个音符' : nc ? '已选 ' + nc + ' 个片段' : '';
    // 工具栏片段信息
    const track = S.activeTrack(), clip = S.activeClip();
    const box = $('#prClipInfo');
    if (track && clip) {
      box.innerHTML = '';
      box.appendChild(h('i', { style: { background: track.color } }));
      box.appendChild(h('b', { text: track.name }));
      box.appendChild(document.createTextNode(
        (clip.name || '未命名片段') + ' · 第 ' + (Math.round(clip.start / S.barTicks()) + 1) + ' 小节 · ' +
        clip.notes.length + ' 音符'));
    } else {
      box.innerHTML = track ? '' : '';
      if (track) box.textContent = '没有片段 — 双击编排区空白处新建';
    }
    stTyping.hidden = !S.ui.typing;
  }

  /* ============================================================
     工具按钮 / 开关按钮状态同步
     ============================================================ */
  const TOOL_TIPS = {
    'tool.select': ['选择 (V)', '点击选中音符，拖动移动，Ctrl+拖动复制，框选多选'],
    'tool.draw': ['画笔 (B)', '点击网格写入音符，按住横向拖动调整长度'],
    'tool.erase': ['橡皮 (E)', '点击或划过音符将其删除；任何工具下右键也可删除'],
    'tool.slice': ['切割 (X)', '在音符上划一刀，把它分成两个'],
    'tool.mute': ['静音 (M)', '点击音符静音 / 取消静音'],
  };
  function wireToolbar() {
    $$('#prToolbar .tool').forEach((btn) => {
      const id = btn.dataset.cmd;
      const tip = TOOL_TIPS[id];
      if (tip) { btn.dataset.tip = tip[0]; btn.dataset.desc = tip[1]; }
      btn.addEventListener('click', () => {
        // 命令由全局 data-cmd 派发，这里只保证立即刷新视觉
        setTimeout(syncToolButtons, 0);
      });
    });
    // 开关类按钮提示
    const tipMap = {
      'view.scaleHL': ['音阶高亮', '把调外音的行调暗，写谱更直观'],
      'view.scaleLock': ['音阶锁定', '写入的音符自动吸附到调内音'],
      'view.ghost': ['幽灵音符', '淡淡显示其他片段的音符，方便对照'],
      'view.follow': ['播放跟随', '播放时视图自动跟着播放头滚动'],
      'transport.typing': ['键盘演奏 (`)', '用电脑键盘弹琴：A S D F… 是白键，W E T Y U 是黑键'],
      'edit.undo': ['撤销', 'Ctrl+Z'],
      'edit.redo': ['重做', 'Ctrl+Y'],
      'view.browser': ['素材库面板', 'F5'],
      'view.inspector': ['属性面板', 'F6'],
      'view.agent': ['编曲 Agent 面板', 'F8'],
      'agent.run': ['运行编曲 Agent（面板内 Ctrl+Enter）', ''],
      'view.theme': ['切换深浅色主题', ''],
      'help.shortcuts': ['键盘快捷键', 'F1'],
      'transport.toStart': ['回到开头', 'Home'],
      'transport.toggle': ['播放 / 暂停', '空格'],
      'transport.stop': ['停止', '回到本次播放的起点'],
      'transport.record': ['录音', 'R — 用电脑键盘或琴键演奏并录入当前轨道'],
      'transport.loop': ['循环播放', 'L — 在标尺上 Shift+拖动可设置循环范围'],
      'transport.metronome': ['节拍器', 'K'],
      'view.maximize': ['最大化编辑区', 'F7'],
      'note.quantize': ['量化', 'Ctrl+Q — 把选中音符对齐到网格'],
    };
    $$('[data-cmd]').forEach((btn) => {
      const tip = tipMap[btn.dataset.cmd];
      if (tip && !btn.dataset.tip) {
        btn.dataset.tip = tip[0];
        if (tip[1]) btn.dataset.desc = tip[1];
      }
    });
    $('#btnNoteTools').addEventListener('click', (e) => {
      MC.commands.noteToolsMenu(e.currentTarget);
    });
    syncToolButtons();
  }
  function syncToolButtons() {
    $$('#prToolbar .tool').forEach((btn) => {
      btn.classList.toggle('on', btn.dataset.cmd === 'tool.' + S.ui.tool);
    });
    const toggles = {
      'view.scaleHL': S.ui.scaleHL, 'view.scaleLock': S.ui.scaleLock,
      'view.ghost': S.ui.ghost, 'view.follow': S.ui.follow,
      'transport.typing': S.ui.typing,
    };
    $$('#prToolbar [data-cmd], .menubar-right [data-cmd]').forEach((btn) => {
      if (btn.dataset.cmd in toggles) btn.classList.toggle('on', toggles[btn.dataset.cmd]);
    });
  }

  /* ---------- 走带按钮状态 ---------- */
  function syncTransport() {
    const T = MC.transport;
    document.getElementById('app').classList.toggle('playing', T.playing);
    document.getElementById('app').classList.toggle('recording', T.recording);
    $$('.tbtn-toggle').forEach((btn) => {
      if (btn.dataset.cmd === 'transport.loop') btn.classList.toggle('on', S.project.loop.on);
      if (btn.dataset.cmd === 'transport.metronome') btn.classList.toggle('on', S.ui.metronome);
    });
  }

  /* ============================================================
     下拉框：拍号 / 调式 / 网格 / 长度 / 和弦
     ============================================================ */
  function fillSelects() {
    const selTs = $('#selTimeSig');
    selTs.innerHTML = '';
    for (const ts of MC.TIME_SIGS) {
      selTs.appendChild(h('option', { value: ts, text: ts }));
    }
    selTs.addEventListener('change', () => {
      const [n, d] = selTs.value.split('/').map(Number);
      S.project.timeSig = [n, d];
      S.commit('修改拍号');
    });

    const selKey = $('#selKey');
    MC.KEY_NAMES.forEach((name, i) => selKey.appendChild(h('option', { value: i, text: name.split(' ')[0] })));
    selKey.addEventListener('change', () => { S.project.key = +selKey.value; S.commit('修改调式'); });

    const selScale = $('#selScale');
    for (const sc of MC.SCALES) selScale.appendChild(h('option', { value: sc.id, text: sc.short }));
    selScale.addEventListener('change', () => { S.project.scale = selScale.value; S.commit('修改调式'); });

    const selSnap = $('#prSnap');
    for (const sn of MC.SNAPS) selSnap.appendChild(h('option', { value: sn.id, text: sn.name }));
    selSnap.value = S.ui.snap;
    selSnap.addEventListener('change', () => S.setUI('snap', selSnap.value));

    const selLen = $('#prLen');
    for (const L of MC.LENGTHS) selLen.appendChild(h('option', { value: L.ticks, text: L.name }));
    selLen.value = String(S.ui.noteLen);
    selLen.addEventListener('change', () => { S.ui.noteLen = +selLen.value; });

    const selChord = $('#prChord');
    for (const c of MC.CHORDS) selChord.appendChild(h('option', { value: c.id, text: c.name }));
    selChord.value = S.ui.chord;
    selChord.addEventListener('change', () => {
      S.setUI('chord', selChord.value);
      ui.toast(S.ui.chord === 'none' ? '和弦画笔关闭' : '和弦画笔：' + selChord.options[selChord.selectedIndex].text);
    });

    $('#arrSnap').addEventListener('change', (e) => S.setUI('arrSnap', e.target.value));

    bus.on('project', (a) => {
      if (a && a.transient) return;
      syncSelects();
    });
    bus.on('ui', syncToolButtons);

    function syncSelects() {
      selTs.value = S.project.timeSig.join('/');
      selKey.value = String(S.project.key);
      selScale.value = S.project.scale;
      lcdBpm.textContent = MC.fmtBpm(S.project.bpm);
      syncTransport();
      syncCorner();
    }
    syncSelects();
  }

  function syncCorner() {
    $('#prCorner').textContent = MC.keyLabel(S.project.key, S.project.scale);
  }

  /* ============================================================
     工程名称 / 保存状态 / 主题
     ============================================================ */
  function wireProject() {
    const input = $('#projectName');
    input.addEventListener('input', () => {
      S.project.name = input.value;
      document.title = (input.value || '未命名') + ' · Music Composer III';
      bus.emit('project', { transient: true });
    });
    input.addEventListener('change', () => S.commit('重命名工程'));
    bus.on('project', (a) => {
      if (a && a.transient) return;
      if (document.activeElement !== input) input.value = S.project.name;
      document.title = S.project.name + ' · Music Composer III';
    });

    const state = $('#saveState');
    const update = () => {
      if (S.saveFailed) {
        state.textContent = '无法自动保存';
        state.className = 'save-state dirty';
      } else if (S.unsaved) {
        state.textContent = '编辑中…';
        state.className = 'save-state dirty';
      } else {
        state.textContent = '已自动保存';
        state.className = 'save-state';
      }
    };
    bus.on('saved', update);
    bus.on('project', update);
  }

  /* ============================================================
     帮助：快捷键 / 关于
     ============================================================ */
  app.showShortcuts = function () {
    const secs = [
      ['走带', [['播放 / 暂停', 'Space'], ['停止', '■ 按钮'], ['录音', 'R'], ['循环', 'L'], ['节拍器', 'K'], ['回到开头', 'Home'], ['键盘演奏', '`']]],
      ['编辑', [['撤销 / 重做', 'Ctrl+Z / Ctrl+Y'], ['剪切 / 复制 / 粘贴', 'Ctrl+X/C/V'], ['创建副本', 'Ctrl+D'], ['删除', 'Delete'], ['全选', 'Ctrl+A'], ['量化', 'Ctrl+Q'], ['分割', 'Ctrl+E']]],
      ['工具', [['选择', 'V'], ['画笔', 'B'], ['橡皮', 'E'], ['切割', 'X'], ['静音', 'M']]],
      ['音符微调', [['左右移动', '← →'], ['升降半音', '↑ ↓'], ['八度移调', 'Ctrl+↑ ↓'], ['调整长度', 'Shift+← →']]],
      ['视图', [['横向缩放', 'Ctrl+滚轮'], ['网格滚动', '滚轮 / Shift+滚轮'], ['缩放到全曲', 'Ctrl+0'], ['素材库 / 属性面板', 'F5 / F6'], ['最大化编辑区', 'F7']]],
      ['键盘演奏（` 开启）', [['白键', 'A S D F G H J K'], ['黑键', 'W E T Y U'], ['高八度音', 'O L P ;'], ['八度 - / +', 'Z / X'], ['力度 - / +', 'C / V']]],
    ];
    const grid = h('div', { class: 'help-grid' });
    for (const [title, rows] of secs) {
      const secEl = h('div', { class: 'help-sec' }, h('h4', { text: title }));
      for (const [label, key] of rows) {
        secEl.appendChild(h('div', { class: 'help-row' },
          h('span', { text: label }),
          h('span', { class: 'keys' }, h('kbd', { text: key }))));
      }
      grid.appendChild(secEl);
    }
    ui.modal({ title: '键盘快捷键', body: grid, width: 660, buttons: [{ label: '关闭', kind: 'primary' }] });
  };

  /** 「关于」：内容由主机用 Rust 维护并渲染成 Markdown HTML（与当前版本功能同步）；离线时退回内置文案 */
  app.showAbout = async function () {
    let html = '', version = '';
    try {
      if (MC.agent && MC.agent.online) {
        const r = await MC.agent.api('/api/about', { timeout: 6000 });
        if (r && r.html) { html = r.html; version = r.version || ''; }
      }
    } catch (e) { /* 离线：用内置文案 */ }
    const box = h('div', { class: 'about' },
      h('div', { class: 'brand-logo' }, MC.iconEl('note')),
      h('h3', { text: 'Music Composer III' + (version ? ' · ' + version : '') }));
    if (html) {
      box.appendChild(h('div', { class: 'md about-md', html }));
    } else {
      box.appendChild(h('p', { text: '本机安装的编曲工作站：钢琴卷帘 / 编排 / 混音，数百个内置采样音色（可导入自己的音色），编曲 Agent + 本地作曲引擎。' }));
      box.appendChild(h('p', { class: 'dim', text: '启动本地主机（music-composer-iii.exe）后可查看完整说明。' }));
    }
    ui.modal({ title: '关于', body: box, width: 640, buttons: [{ label: '开始创作', kind: 'primary' }] });
  };

  /* ============================================================
     空状态：先新建 / 打开工程，再显示乐谱界面
     ============================================================ */
  app.projectOpen = false;

  app.setProjectOpen = function (open) {
    open = !!open;
    const changed = app.projectOpen !== open;
    app.projectOpen = open;
    document.body.classList.toggle('no-project', !open);
    const wl = $('#welcome');
    if (wl) wl.hidden = open;
    if (MC.agent && MC.agent.renderWorkspace) MC.agent.renderWorkspace();
    if (open && changed) {
      // 面板从 visibility:hidden 恢复后画布尺寸才有效，下一帧重画一次
      requestAnimationFrame(() => {
        bus.emit('ui');
        if (MC.pianoroll && MC.pianoroll.redraw) MC.pianoroll.redraw();
        if (MC.arrange && MC.arrange.redraw) MC.arrange.redraw();
      });
    }
  };

  /** 欢迎页按钮：新建 / 打开 / 资料库 / 继续上次 / 演示工程 */
  app.wireWelcome = function () {
    const btnNew = $('#welcomeNew'), btnOpen = $('#welcomeOpen'), btnDemo = $('#welcomeDemo'), btnResume = $('#welcomeResume'), btnLib = $('#welcomeLibrary');
    if (btnNew) btnNew.addEventListener('click', () => app.newProjectDialog());
    if (btnOpen) btnOpen.addEventListener('click', () => MC.commands.run('file.open'));
    if (btnDemo) btnDemo.addEventListener('click', () => MC.commands.run('file.demo'));
    if (btnLib) btnLib.addEventListener('click', () => app.openFromLibrary());
    const saved = S.savedProject();
    if (saved && btnResume) {
      const tracks = Array.isArray(saved.tracks) ? saved.tracks.length : 0;
      let notes = 0;
      for (const t of saved.tracks || []) for (const c of t.clips || []) notes += (c.notes || []).length;
      btnResume.hidden = false;
      btnResume.textContent = '继续上次的工程：' + (saved.name || '未命名工程') + '（' + tracks + ' 轨 · ' + notes + ' 个音符）';
      btnResume.addEventListener('click', () => {
        if (S.loadSaved()) {
          app.setProjectOpen(true);
          ui.toast('已恢复上次的工程', 'ok');
        }
      });
    }
  };

  /** 从本机资料库（Rust 主机）挑选一个已有工程打开 */
  app.openFromLibrary = async function () {
    if (!MC.agent || !MC.agent.online) {
      ui.toast('未连接本地主机，读不到资料库。先启动主机或直接打开工程文件。', 'warn', 3200);
      return;
    }
    let list = [];
    try {
      list = await MC.agent.listProjects();
    } catch (e) {
      ui.toast('读取资料库失败：' + e.message, 'error');
      return;
    }
    if (!list.length) {
      ui.toast('资料库里还没有工程，先从「新建工程」开始吧', 'warn');
      return;
    }
    const box = h('div', { class: 'welcome-proj-list' });
    const modal = ui.modal({ title: '从资料库打开工程', width: 560, body: box, buttons: [{ label: '取消' }] });
    list.slice(0, 60).forEach((p) => {
      const when = String(p.updated_at || '').slice(0, 16).replace('T', ' ');
      const item = h('button', { class: 'welcome-proj', type: 'button' },
        h('span', { class: 'wp-name', text: p.name || p.id }),
        h('span', { class: 'wp-meta', text: (p.versions || 0) + ' 个版本 · ' + (p.last_note_count || 0) + ' 音' + (when ? ' · ' + when : '') }));
      item.addEventListener('click', async () => {
        try {
          await MC.agent.openProject(p.id);
          modal.close();
          ui.toast('已打开：' + (p.name || p.id), 'ok');
        } catch (e) {
          ui.toast('打开失败：' + e.message, 'error');
        }
      });
      box.appendChild(item);
    });
  };

  /** 新建工程：打开对话框，让用户手动选择 Agent 工作区 */
  app.newProjectDialog = function () {
    if (S.unsaved && app.projectOpen) {
      ui.confirm('新建工程', '当前工程有未保存的修改，新建后会丢失。继续吗？', '新建', true).then((ok) => { if (ok) show(); });
    } else {
      show();
    }

    function show() {
      const nameInput = h('input', { type: 'text', value: '未命名工程', maxlength: 40, spellcheck: 'false' });
      const wsInput = h('input', { type: 'text', placeholder: '选择或粘贴一个文件夹路径…', spellcheck: 'false' });
      const pickBtn = h('button', { class: 'btn sm', type: 'button', text: '选择文件夹…' });
      const hint = h('div', { class: 'newproj-hint', text: 'Agent 的文件工具与后续编辑都在这个工作区里进行（会自动创建目录）。' });
      pickBtn.addEventListener('click', async () => {
        if (!MC.agent || !MC.agent.online) {
          ui.toast('未连接主机，无法打开系统文件夹选择器；可以直接粘贴路径', 'warn', 3000);
          wsInput.focus();
          return;
        }
        pickBtn.disabled = true;
        try {
          const p = await MC.agent.pickFolder('选择新工程的工作区');
          if (p) wsInput.value = p;
        } catch (e) {
          ui.toast('选择文件夹失败：' + e.message, 'error');
        } finally {
          pickBtn.disabled = false;
        }
      });
      const body = h('div', { class: 'newproj' },
        h('label', { class: 'field' }, h('span', { class: 'field-lbl', text: '工程名称' }), nameInput),
        h('label', { class: 'field' }, h('span', { class: 'field-lbl', text: 'Agent 工作区' }), h('div', { class: 'newproj-row' }, wsInput, pickBtn)),
        hint);
      const modal = ui.modal({
        title: '新建工程',
        width: 580,
        body,
        buttons: [
          { label: '取消' },
          {
            label: '创建',
            kind: 'primary',
            action: () => {
              (async () => {
                const ws = wsInput.value.trim();
                if (!ws) {
                  ui.toast('请先选择工作区目录', 'warn');
                  wsInput.focus();
                  return;
                }
                let finalWs = ws;
                if (MC.agent && MC.agent.online) {
                  try { finalWs = await MC.agent.prepareWorkspace(ws); }
                  catch (e) { ui.toast('工作区不可用：' + e.message, 'error'); return; }
                }
                if (MC.agent) {
                  MC.agent.workspace = finalWs;
                  MC.agent.pendingWorkspace = finalWs;
                  MC.agent.renderWorkspace();
                }
                S.load(Object.assign(S.newProject(), { name: nameInput.value.trim() || '未命名工程' }));
                app.setProjectOpen(true);
                modal.close();
                ui.toast('已新建工程，工作区：' + finalWs, 'ok', 2600);
              })();
              return false;
            },
          },
        ],
      });
      setTimeout(() => nameInput.focus(), 30);
    }
  };

  /** Blob → base64（分块，避免大数组爆栈） */
  async function blobToBase64(blob) {
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let bin = '';
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk));
    return btoa(bin);
  }

  /** 导出：选文件夹，把 MIDI / WAV / MP3 写进去（编曲结束后用） */
  app.exportDialog = function () {
    if (!app.projectOpen) { ui.toast('先新建或打开一个工程', 'warn'); return; }
    if (!S.songEnd()) { ui.toast('工程里还没有内容', 'warn'); return; }
    if (!MC.agent || !MC.agent.online) { ui.toast('未连接本地主机，无法写入文件夹', 'error'); return; }

    const nameInput = h('input', { type: 'text', value: (S.project.name || '导出'), maxlength: 60, spellcheck: 'false' });
    const dirInput = h('input', { type: 'text', placeholder: '选择保存文件夹…', spellcheck: 'false' });
    const pick = h('button', { class: 'btn sm', type: 'button', text: '选择文件夹…' });
    const status = h('div', { class: 'newproj-hint', text: '' });
    const fmt = (label, hint, checked) => {
      const cb = h('input', { type: 'checkbox' });
      cb.checked = checked;
      return { cb, row: h('label', { class: 'exp-fmt' }, cb, h('span', { class: 'exp-name', text: label }), h('span', { class: 'exp-hint', text: hint })) };
    };
    const wav = fmt('WAV', '无损音频（主机渲染）', true);
    const mp3 = fmt('MP3', '192 kbps（界面编码）', true);
    const midi = fmt('MIDI', '标准 SMF 乐谱', true);

    pick.addEventListener('click', async () => {
      pick.disabled = true;
      try {
        const p = await MC.agent.pickFolder('选择导出文件夹');
        if (p) { dirInput.value = p; status.textContent = ''; }
      } catch (e) {
        ui.toast('选择文件夹失败：' + e.message, 'error');
      } finally {
        pick.disabled = false;
      }
    });

    const body = h('div', { class: 'newproj export-dlg' },
      h('label', { class: 'field' }, h('span', { class: 'field-lbl', text: '文件名' }), nameInput),
      h('label', { class: 'field' }, h('span', { class: 'field-lbl', text: '保存到文件夹' }), h('div', { class: 'newproj-row' }, dirInput, pick)),
      h('div', { class: 'field' }, h('span', { class: 'field-lbl', text: '格式' }), h('div', { class: 'exp-fmts' }, wav.row, mp3.row, midi.row)),
      status);

    let busy = false;
    const modal = ui.modal({
      title: '导出 MIDI / WAV / MP3',
      width: 640,
      body,
      buttons: [
        { label: '取消' },
        {
          label: '导出',
          kind: 'primary',
          action: () => {
            if (busy) return false;
            (async () => {
              const dir = dirInput.value.trim();
              if (!dir) { ui.toast('请先选择保存文件夹', 'warn'); dirInput.focus(); return; }
              if (!wav.cb.checked && !mp3.cb.checked && !midi.cb.checked) { ui.toast('至少选择一种格式', 'warn'); return; }
              const base = (nameInput.value.trim() || '导出').replace(/[\\/:*?"<>|]/g, '_');
              busy = true;
              const done = [];
              try {
                await MC.agent.syncProject();
                const pid = MC.agent.projectId;
                if (!pid) throw new Error('工程还没有保存到主机');
                if (wav.cb.checked) {
                  status.textContent = '正在渲染 WAV…';
                  const r = await MC.agent.api('/api/export/audio', { method: 'POST', body: { project_id: pid, dir, name: base }, timeout: 300000 });
                  done.push('WAV（' + ((r.bytes || 0) / 1048576).toFixed(1) + ' MB）');
                }
                if (midi.cb.checked) {
                  status.textContent = '正在导出 MIDI…';
                  await MC.agent.api('/api/export/midi', { method: 'POST', body: { project_id: pid, dir, name: base }, timeout: 60000 });
                  done.push('MIDI');
                }
                if (mp3.cb.checked) {
                  status.textContent = '正在渲染音频…';
                  await new Promise((r) => setTimeout(r, 60));
                  status.textContent = '正在编码 MP3（可能需要几秒）…';
                  const blob = await MC.audio.renderMp3Blob(192);
                  status.textContent = '正在写入 MP3…';
                  const b64 = await blobToBase64(blob);
                  await MC.agent.api('/api/files/save', { method: 'POST', body: { dir, files: [{ name: base + '.mp3', data_base64: b64 }] }, timeout: 300000 });
                  done.push('MP3（' + (blob.size / 1048576).toFixed(1) + ' MB）');
                }
                status.textContent = '已保存：' + done.join(' · ');
                modal.close();
                ui.toast('已导出到 ' + dir + '：' + done.join(' · '), 'ok', 3200);
              } catch (e) {
                status.textContent = '导出失败：' + e.message;
                ui.toast('导出失败：' + e.message, 'error');
              } finally {
                busy = false;
              }
            })();
            return false;
          },
        },
      ],
    });
    setTimeout(() => nameInput.focus(), 30);
  };

  /* ============================================================
     音频状态 / 首次交互解锁
     ============================================================ */
  function wireAudioUnlock() {
    const update = () => {
      const on = MC.audio.running();
      stAudio.classList.toggle('st-on', on);
      stAudio.querySelector('span').textContent = on ? '音频就绪' : '点击任意处启用音频';
    };
    const unlock = () => {
      if (MC.audio.ensure()) {
        MC.audio.ctx.resume().then(update);
      }
      update();
    };
    document.addEventListener('pointerdown', unlock);
    document.addEventListener('keydown', unlock);
    update();
  }

  /* ============================================================
     启动
     ============================================================ */
  function boot() {
    stHint = $('#stHint');
    stCursor = $('#stCursor');
    stSel = $('#stSel');
    stTyping = $('#stTyping');
    stAudio = $('#stAudio');
    lcdPos = $('#lcdPos');
    lcdTime = $('#lcdTime');
    lcdBpm = $('#lcdBpm');
    masterVol = $('#masterVol');
    masterDb = $('#masterDb');
    masterMeter = $$('#masterMeter .mm-bar i');

    // 数据：空状态启动 —— 先显示欢迎页，新建 / 打开 / 继续之后才出现乐谱界面
    S.bootBlank();

    // 各模块
    MC.pianoroll.init();
    MC.arrange.init();
    MC.mixer.init();
    MC.panels.init();
    // 编曲 Agent（连接本地 Rust 主机；离线时面板只读）
    if (MC.agent) MC.agent.init();
    // 本机安装的全量音色库（异步加载；失败时保留 15 个内置合成音色）
    if (MC.timbres) MC.timbres.boot();

    // 空状态：还没有工程时隐藏编排区 / 钢琴卷帘，只留欢迎页
    app.wireWelcome();
    app.setProjectOpen(false);
    bus.on('project', (a) => {
      if (!a || a.transient) return;
      if (a.loaded || a.live || (S.project && S.project.tracks.length)) app.setProjectOpen(true);
    });

    // 走带栏
    masterVol.value = S.project.master;
    masterVol.addEventListener('input', () => {
      S.project.master = +masterVol.value;
      masterDb.textContent = MC.fmtDb(+masterVol.value) + ' dB';
      bus.emit('project', { transient: true });
    });
    masterVol.addEventListener('change', () => S.commit('调整主音量'));
    masterDb.textContent = MC.fmtDb(S.project.master) + ' dB';
    bus.on('project', (a) => {
      if (a && a.transient) return;
      if (+masterVol.value !== S.project.master) {
        masterVol.value = S.project.master;
        masterDb.textContent = MC.fmtDb(S.project.master) + ' dB';
      }
    });

    // 编排区缩放按钮
    $('#arrZoomIn').addEventListener('click', () => MC.arrange.zoomX(1.3));
    $('#arrZoomOut').addEventListener('click', () => MC.arrange.zoomX(1 / 1.3));
    $('#arrZoomFit').addEventListener('click', () => MC.arrange.zoomFit());

    // data-cmd 全局派发
    document.addEventListener('click', (e) => {
      const btn = e.target.closest('[data-cmd]');
      if (btn && !btn.disabled) MC.commands.run(btn.dataset.cmd);
    });

    // 底部标签
    $$('#bottomTabs .tab').forEach((tab) => {
      tab.addEventListener('click', () => app.showBottomTab(tab.dataset.tab));
    });
    app.showBottomTab('pianoroll');

    wireBpm();
    wireMenus();
    wireSplitter();
    wireFocus();
    wireToolbar();
    fillSelects();
    wireProject();
    wireAudioUnlock();

    // 面板开合恢复
    if (MC.prefs.get('browser') === false) document.getElementById('browser').style.display = 'none';
    if (MC.prefs.get('inspector') === false) document.getElementById('inspector').style.display = 'none';
    if (MC.prefs.get('agent') === false) document.getElementById('agent').style.display = 'none';
    // 首次运行：记录 Agent 面板默认开启；窄屏时收起属性面板给它让位
    if (MC.prefs.get('agent') === undefined) {
      MC.prefs.set('agent', true);
      if (window.innerWidth < 1500 && MC.prefs.get('inspector') !== false) document.getElementById('inspector').style.display = 'none';
    }

    // 事件联动
    bus.on('transport', syncTransport);
    bus.on('selection', updateSelInfo);
    bus.on('ui', (a) => {
      if (!a || a.key === 'typing') updateSelInfo();
      if (!a || a.key === 'snap') $('#prSnap').value = S.ui.snap;
    });
    bus.on('project', () => updateSelInfo());
    syncTransport();
    updateSelInfo();
    syncCorner();
    app.setHint('提示：空格播放 · B 画笔写音符 · 双击编排区空白新建片段 · ` 开启键盘演奏');

    // 缩放自适应
    window.addEventListener('resize', () => {
      MC.pianoroll.redraw();
      MC.arrange.redraw();
    });

    // 初始缩放：编排区显示全曲
    requestAnimationFrame(() => {
      MC.arrange.zoomFit();
      MC.pianoroll.zoomFit();
    });

    frame();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();

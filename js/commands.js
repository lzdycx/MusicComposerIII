/* ============================================================
   Music Composer III — commands.js
   命令注册表：菜单内容 + 快捷键
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ, bus = MC.bus, h = MC.h;
  const S = MC.store, ui = MC.ui;

  const CMD = (MC.commands = { map: {}, menus: {} });

  function reg(id, label, key, run, opts) {
    CMD.map[id] = Object.assign({ id, label, key, run }, opts || {});
  }
  CMD.run = function (id) {
    const c = CMD.map[id];
    if (!c) return;
    if (c.enabled && !c.enabled()) return;
    c.run();
  };

  const T = () => MC.transport;

  /* ============================================================
     文件
     ============================================================ */
  reg('file.new', '新建工程', 'Ctrl+N', () => {
    // 新建时先让用户选工作区（不再静默用资料库默认 workspace）
    if (MC.app && MC.app.newProjectDialog) MC.app.newProjectDialog();
  });
  reg('file.open', '打开文件…', 'Ctrl+O', async () => {
    // 兼容：工程 / 乐谱 JSON，以及标准 MIDI 文件
    const f = await MC.pickFile('.json,.mid,.midi,application/json,audio/midi');
    if (!f) return;
    const name = f.name.toLowerCase();
    try {
      if (name.endsWith('.mid') || name.endsWith('.midi')) {
        const proj = MC.midi.parseBytes(new Uint8Array(await f.arrayBuffer()));
        if (!proj) throw new Error('无法识别的 MIDI 文件');
        S.load(proj);
        if (MC.app && MC.app.setProjectOpen) MC.app.setProjectOpen(true);
        ui.toast('已打开 MIDI：' + f.name, 'ok');
        return;
      }
      const data = JSON.parse(await f.text());
      const looksProject = Array.isArray(data.tracks) && data.tracks.some((t) => t && Array.isArray(t.clips));
      if (looksProject) {
        S.load(data);
        if (MC.app && MC.app.setProjectOpen) MC.app.setProjectOpen(true);
        ui.toast('已打开工程：' + f.name, 'ok');
        return;
      }
      // 乐谱 v3 JSON：交给主机转成工程（与 Agent 的乐谱格式一致）
      const r = await MC.agent.api('/api/import/score', { method: 'POST', body: { score: data } });
      if (!r || !r.project) throw new Error('不是有效的工程或乐谱 JSON');
      S.load(r.project);
      if (MC.app && MC.app.setProjectOpen) MC.app.setProjectOpen(true);
      ui.toast('已打开乐谱：' + f.name, 'ok');
    } catch (err) {
      ui.toast('打开失败：' + err.message, 'error');
    }
  });
  reg('file.save', '保存工程文件', 'Ctrl+S', () => {
    S.flushSave();
    MC.download(MC.safeFileName(S.project.name) + '.mc.json', JSON.stringify(S.project, null, 2), 'application/json');
    ui.toast('工程文件已下载保存', 'ok');
  });
  reg('file.demo', '载入演示工程', '', () => {
    MC.loadDemo();
    ui.toast('已载入演示工程', 'ok');
  });
  reg('file.export', '导出 MIDI / WAV / MP3…', 'Ctrl+Shift+E', () => {
    if (MC.app && MC.app.exportDialog) MC.app.exportDialog();
  });
  reg('file.exportWav', '导出 WAV 音频…', 'Ctrl+R', () => MC.audio.exportWav());
  reg('file.exportMidi', '导出 MIDI 文件…', '', () => MC.midi.export());
  reg('file.importMidi', '导入 MIDI 文件…', '', () => MC.midi.import());

  /* ============================================================
     编辑
     ============================================================ */
  reg('edit.undo', '撤销', 'Ctrl+Z', () => {
    const label = S.undo();
    if (label) ui.toast('已撤销：' + label);
  }, { enabled: () => S.undoStack.length > 0 });
  reg('edit.redo', '重做', 'Ctrl+Y', () => {
    const label = S.redo();
    if (label) ui.toast('已重做：' + label);
  }, { enabled: () => S.redoStack.length > 0 });

  const inPR = () => S.ui.focus === 'pianoroll';
  reg('edit.cut', '剪切', 'Ctrl+X', () => {
    if (inPR()) {
      if (S.copyNotes()) { S.deleteNotes(); ui.toast('已剪切音符'); }
    } else if (S.copyClips()) { S.deleteClips(); ui.toast('已剪切片段'); }
  });
  reg('edit.copy', '复制', 'Ctrl+C', () => {
    if (inPR()) {
      const n = S.copyNotes();
      ui.toast(n ? '已复制 ' + n + ' 个音符' : '没有选中的音符', n ? 'ok' : 'warn');
    } else {
      const n = S.copyClips();
      ui.toast(n ? '已复制 ' + n + ' 个片段' : '没有选中的片段', n ? 'ok' : 'warn');
    }
  });
  reg('edit.paste', '粘贴', 'Ctrl+V', () => {
    const cb = S.clipboard;
    if (!cb) { ui.toast('剪贴板是空的', 'warn'); return; }
    if (cb.type === 'notes') {
      const tick = MC.pianoroll.cursor ? MC.pianoroll.cursor.tick : T().tick;
      const n = S.pasteNotes(Math.max(0, Math.round(tick)));
      ui.toast(n ? '已粘贴 ' + n + ' 个音符' : '无法粘贴', n ? 'ok' : 'warn');
    } else {
      const tick = Math.max(0, Math.round(T().tick));
      const n = S.pasteClips(tick);
      ui.toast(n ? '已粘贴 ' + n + ' 个片段' : '无法粘贴', n ? 'ok' : 'warn');
    }
  });
  reg('edit.duplicate', '创建副本', 'Ctrl+D', () => {
    if (inPR()) {
      const n = S.duplicateNotes();
      if (!n) ui.toast('没有选中的音符', 'warn');
    } else {
      const n = S.duplicateClips();
      if (!n) ui.toast('没有选中的片段', 'warn');
    }
  });
  reg('edit.delete', '删除', 'Delete', () => {
    if (inPR()) {
      const n = S.deleteNotes();
      if (n) ui.toast('已删除 ' + n + ' 个音符');
    } else {
      const n = S.deleteClips();
      if (n) ui.toast('已删除 ' + n + ' 个片段');
    }
  });
  reg('edit.selectAll', '全选', 'Ctrl+A', () => {
    if (inPR()) S.selectAllNotes();
    else S.selectAllClips();
  });
  reg('edit.split', '在播放头处分割', 'Ctrl+E', () => {
    if (inPR()) {
      const clip = S.activeClip();
      if (!clip) return;
      const rel = Math.round(T().tick) - clip.start;
      let count = 0;
      const add = [];
      for (const n of clip.notes) {
        if (n.s < rel && n.s + n.l > rel) {
          const rn = { id: MC.nextId(), p: n.p, s: rel, l: n.s + n.l - rel, v: n.v };
          if (n.m) rn.m = true;
          add.push(rn);
          n.l = rel - n.s;
          count++;
        }
      }
      for (const rn of add) clip.notes.push(rn);
      if (count) { S.commit('切割音符'); ui.toast('已在播放头处切割 ' + count + ' 个音符', 'ok'); }
      else ui.toast('播放头处没有可切割的音符', 'warn');
    } else {
      const n = S.splitClipsAt(Math.round(T().tick));
      ui.toast(n ? '已分割 ' + n + ' 个片段' : '播放头处没有片段', n ? 'ok' : 'warn');
    }
  });

  /* ---------- 音符处理 ---------- */
  reg('note.quantize', '量化', 'Ctrl+Q', () => {
    if (!S.transform('quantize')) ui.toast('没有可处理的音符', 'warn');
    else ui.toast('已量化', 'ok');
  });
  reg('note.humanize', '人性化', '', () => { if (!S.transform('humanize')) ui.toast('没有可处理的音符', 'warn'); });
  reg('note.legato', '连奏（填满缝隙）', '', () => { if (!S.transform('legato')) ui.toast('没有可处理的音符', 'warn'); });
  reg('note.staccato', '断奏（长度减半）', '', () => { if (!S.transform('staccato')) ui.toast('没有可处理的音符', 'warn'); });
  reg('note.reverse', '时间反向', '', () => { if (!S.transform('reverse')) ui.toast('没有可处理的音符', 'warn'); });
  reg('note.invert', '音高倒影', '', () => { if (!S.transform('invert')) ui.toast('没有可处理的音符', 'warn'); });
  reg('note.double', '时值加倍', '', () => { if (!S.transform('stretch', 2)) ui.toast('没有可处理的音符', 'warn'); });
  reg('note.halve', '时值减半', '', () => { if (!S.transform('stretch', 0.5)) ui.toast('没有可处理的音符', 'warn'); });
  reg('note.velUp', '力度 +10', '', () => { S.transform('velocity', 10); });
  reg('note.velDown', '力度 -10', '', () => { S.transform('velocity', -10); });
  reg('note.octUp', '高八度', 'Ctrl+Up', () => { S.transform('transpose', 12); });
  reg('note.octDown', '低八度', 'Ctrl+Down', () => { S.transform('transpose', -12); });
  reg('note.semiUp', '升高半音', '', () => { S.transform('transpose', 1); });
  reg('note.semiDown', '降低半音', '', () => { S.transform('transpose', -1); });

  /* ============================================================
     视图
     ============================================================ */
  reg('view.theme', '切换深浅色主题', '', () => {
    MC.theme.set(MC.theme.name === 'dark' ? 'light' : 'dark');
  });
  reg('view.browser', '显示 / 隐藏素材库', 'F5', () => {
    const el = document.getElementById('browser');
    const hidden = el.style.display === 'none';
    el.style.display = hidden ? '' : 'none';
    MC.prefs.set('browser', hidden);
  });
  reg('view.inspector', '显示 / 隐藏属性面板', 'F6', () => {
    const el = document.getElementById('inspector');
    const hidden = el.style.display === 'none';
    el.style.display = hidden ? '' : 'none';
    MC.prefs.set('inspector', hidden);
  });
  reg('view.agent', '显示 / 隐藏编曲 Agent', 'F8', () => {
    const el = document.getElementById('agent');
    if (!el) return;
    const hidden = el.style.display === 'none';
    el.style.display = hidden ? '' : 'none';
    MC.prefs.set('agent', hidden);
  });
  reg('agent.run', '运行编曲 Agent', 'Ctrl+Enter', () => MC.agent && MC.agent.run());
  reg('agent.accept', '接受 Agent 结果', '', () => MC.agent && MC.agent.accept(), { enabled: () => MC.agent && !!MC.agent.pending });
  reg('agent.reject', '拒绝 Agent 结果', '', () => MC.agent && MC.agent.reject(), { enabled: () => MC.agent && !!MC.agent.pending });
  reg('agent.settings', '编曲 Agent 设置…', '', () => MC.agent && MC.agent.settingsDialog());
  reg('agent.compose', 'Agent：独立作曲', '', () => MC.agent && MC.agent.focus('compose'));
  reg('agent.polish', 'Agent：辅助润色', '', () => MC.agent && MC.agent.focus('polish'));
  reg('agent.track', 'Agent：指定音轨编辑', '', () => MC.agent && MC.agent.focus('edit_track'));
  reg('view.scaleHL', '音阶高亮', '', () => S.setUI('scaleHL', !S.ui.scaleHL));
  reg('view.scaleLock', '音阶锁定', '', () => {
    S.setUI('scaleLock', !S.ui.scaleLock);
    ui.toast(S.ui.scaleLock ? '音阶锁定：写谱自动吸附到调内音' : '音阶锁定已关闭');
  });
  reg('view.ghost', '显示幽灵音符', '', () => S.setUI('ghost', !S.ui.ghost));
  reg('view.follow', '播放跟随', '', () => S.setUI('follow', !S.ui.follow));
  reg('view.zoomIn', '横向放大', '=', () => { MC.pianoroll.zoomX(1.25); MC.arrange.zoomX(1.25); });
  reg('view.zoomOut', '横向缩小', '-', () => { MC.pianoroll.zoomX(1 / 1.25); MC.arrange.zoomX(1 / 1.25); });
  reg('view.zoomFit', '缩放到合适大小', 'Ctrl+0', () => { MC.pianoroll.zoomFit(); MC.arrange.zoomFit(); });
  reg('view.maximize', '最大化编辑区', 'F7', () => {
    document.querySelector('.center').classList.toggle('max-bottom');
  });

  /* ============================================================
     轨道
     ============================================================ */
  reg('track.add', '添加轨道', 'Ctrl+T', () => {
    const tr = S.addTrack('piano');
    ui.toast('已添加轨道：' + tr.name + '（在左侧素材库可更换乐器）', 'ok');
  });
  reg('track.duplicate', '复制轨道', '', () => {
    if (S.sel.trackId != null) S.duplicateTrack(S.sel.trackId);
  }, { enabled: () => S.sel.trackId != null });
  reg('track.remove', '删除轨道', '', async () => {
    const tr = S.activeTrack();
    if (!tr) return;
    const noteCount = tr.clips.reduce((a, c) => a + c.notes.length, 0);
    if (noteCount) {
      const ok = await ui.confirm('删除轨道', '轨道「' + tr.name + '」里有 ' + noteCount + ' 个音符，删除后可用撤销恢复。确定删除吗？', '删除', true);
      if (!ok) return;
    }
    S.removeTrack(tr.id);
    ui.toast('已删除轨道', 'ok');
  }, { enabled: () => S.sel.trackId != null });
  reg('track.up', '轨道上移', '', () => { if (S.sel.trackId != null) S.moveTrack(S.sel.trackId, -1); });
  reg('track.down', '轨道下移', '', () => { if (S.sel.trackId != null) S.moveTrack(S.sel.trackId, 1); });
  reg('track.mute', '切换静音', 'T', () => {
    const tr = S.activeTrack();
    if (tr) { tr.mute = !tr.mute; S.commit('切换静音'); }
  });
  reg('track.solo', '切换独奏', '', () => {
    const tr = S.activeTrack();
    if (tr) { tr.solo = !tr.solo; S.commit('切换独奏'); }
  });

  /* ============================================================
     走带
     ============================================================ */
  reg('transport.toggle', '播放 / 暂停', 'Space', () => T().togglePlay());
  reg('transport.stop', '停止', '', () => T().stop());
  reg('transport.record', '录音', 'R', () => T().toggleRecord());
  reg('transport.toStart', '回到开头', 'Home', () => T().toStart());
  reg('transport.toEnd', '跳到结尾', 'End', () => T().toEnd());
  reg('transport.loop', '循环播放', 'L', () => {
    S.project.loop.on = !S.project.loop.on;
    S.commit('切换循环');
  });
  reg('transport.metronome', '节拍器', 'K', () => {
    S.setUI('metronome', !S.ui.metronome);
    ui.toast(S.ui.metronome ? '节拍器开' : '节拍器关');
  });
  reg('transport.countIn', '录音预备拍', '', () => S.setUI('countIn', !S.ui.countIn));
  reg('transport.recQuantize', '录音自动量化', '', () => S.setUI('recQuantize', !S.ui.recQuantize));
  reg('transport.typing', '电脑键盘演奏', '`', () => {
    S.setUI('typing', !S.ui.typing);
    if (!S.ui.typing) MC.audio.allNotesOff();
  });

  /* ============================================================
     工具
     ============================================================ */
  const TOOLS = [
    ['select', '选择', 'V'], ['draw', '画笔', 'B'], ['erase', '橡皮', 'E'],
    ['slice', '切割', 'X'], ['mute', '静音', 'M'],
  ];
  for (const [id, name, key] of TOOLS) {
    reg('tool.' + id, name + '工具', key, () => S.setUI('tool', id));
  }

  /* ============================================================
     帮助
     ============================================================ */
  reg('help.shortcuts', '键盘快捷键', 'F1', () => MC.app.showShortcuts());
  reg('help.about', '关于 Music Composer III', '', () => MC.app.showAbout());

  /* ============================================================
     菜单内容
     ============================================================ */
  function item(id) {
    const c = CMD.map[id];
    return {
      label: c.label, key: c.key, icon: c.icon,
      disabled: c.enabled && !c.enabled(),
      action: () => CMD.run(id),
    };
  }
  function check(id, on) {
    const c = CMD.map[id];
    return { label: c.label, key: c.key, checked: on, action: () => CMD.run(id) };
  }

  CMD.buildMenus = function () {
    const P = S.project;
    CMD.menus = {
      file: [
        item('file.new'), item('file.open'), item('file.save'), { sep: true },
        item('file.export'), item('file.importMidi'), { sep: true },
        item('file.demo'),
      ],
      edit: [
        item('edit.undo'), item('edit.redo'), { sep: true },
        item('edit.cut'), item('edit.copy'), item('edit.paste'), item('edit.duplicate'),
        item('edit.delete'), item('edit.selectAll'), { sep: true },
        item('edit.split'), item('note.quantize'),
        {
          label: '音符处理', icon: 'wand', sub: [
            item('note.quantize'), item('note.humanize'), { sep: true },
            item('note.legato'), item('note.staccato'), item('note.reverse'), item('note.invert'), { sep: true },
            item('note.double'), item('note.halve'), { sep: true },
            item('note.octUp'), item('note.octDown'), item('note.semiUp'), item('note.semiDown'),
            item('note.velUp'), item('note.velDown'),
          ],
        },
      ],
      view: [
        check('view.browser', document.getElementById('browser').style.display !== 'none'),
        check('view.inspector', document.getElementById('inspector').style.display !== 'none'),
        check('view.agent', document.getElementById('agent').style.display !== 'none'),
        item('view.maximize'), { sep: true },
        check('view.scaleHL', S.ui.scaleHL),
        check('view.scaleLock', S.ui.scaleLock),
        check('view.ghost', S.ui.ghost),
        check('view.follow', S.ui.follow), { sep: true },
        item('view.zoomIn'), item('view.zoomOut'), item('view.zoomFit'), { sep: true },
        item('view.theme'),
      ],
      track: [
        item('track.add'), item('track.duplicate'), item('track.remove'), { sep: true },
        item('track.up'), item('track.down'), { sep: true },
        check('track.mute', !!(S.activeTrack() && S.activeTrack().mute)),
        check('track.solo', !!(S.activeTrack() && S.activeTrack().solo)),
      ],
      transport: [
        item('transport.toggle'), item('transport.stop'), item('transport.record'), { sep: true },
        check('transport.loop', P.loop.on),
        check('transport.metronome', S.ui.metronome), { sep: true },
        check('transport.countIn', S.ui.countIn),
        check('transport.recQuantize', S.ui.recQuantize), { sep: true },
        item('transport.toStart'), item('transport.toEnd'), { sep: true },
        check('transport.typing', S.ui.typing),
      ],
      tools: TOOLS.map(([id, name]) => ({
        label: name, key: CMD.map['tool.' + id].key, checked: S.ui.tool === id,
        action: () => CMD.run('tool.' + id),
      })),
      agent: [
        item('agent.compose'), item('agent.polish'), item('agent.track'), { sep: true },
        item('agent.run'), item('agent.accept'), item('agent.reject'), { sep: true },
        item('agent.settings'), check('view.agent', document.getElementById('agent').style.display !== 'none'),
      ],
      help: [
        item('help.shortcuts'), item('help.about'),
      ],
    };
    return CMD.menus;
  };

  /* ============================================================
     音符处理弹出菜单（工具栏「处理」按钮）
     ============================================================ */
  CMD.noteToolsMenu = function (anchor) {
    ui.menu([
      item('note.quantize'), item('note.humanize'), { sep: true },
      item('note.legato'), item('note.staccato'), item('note.reverse'), item('note.invert'), { sep: true },
      item('note.double'), item('note.halve'), { sep: true },
      item('note.octUp'), item('note.octDown'), item('note.semiUp'), item('note.semiDown'), { sep: true },
      item('note.velUp'), item('note.velDown'),
    ], 0, 0, anchor);
  };

  /* ============================================================
     快捷键 + 电脑键盘演奏
     ---------------------------------------------------------
     键盘演奏映射（typing 开启时）：
       下行 z 排：a s d f g h j k  = C D E F G A B C(+1)
       黑键     ：w e   t y u     = C# D#  F# G# A#
       o l p    ：高八度 D E +C#
       z / x    ：八度 - / +        c / v：力度 - / +
     ============================================================ */
  const KEYMAP = {
    a: 0, w: 1, s: 2, e: 3, d: 4, f: 5, t: 6, g: 7, y: 8, h: 9, u: 10, j: 11,
    k: 12, o: 13, l: 14, p: 15, ';': 16,
  };
  let typingVel = 100;
  const downKeys = new Set();

  function typingPitch(key) {
    if (!(key in KEYMAP)) return null;
    return 12 * (S.ui.octave + 1) + KEYMAP[key];
  }

  function isEditableTarget(e) {
    const t = e.target;
    return t && (t.tagName === 'INPUT' || t.tagName === 'SELECT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
  }

  const KEYBINDS = {
    'space': 'transport.toggle',
    'home': 'transport.toStart', 'end': 'transport.toEnd',
    'ctrl+z': 'edit.undo', 'ctrl+shift+z': 'edit.redo', 'ctrl+y': 'edit.redo',
    'ctrl+x': 'edit.cut', 'ctrl+c': 'edit.copy', 'ctrl+v': 'edit.paste',
    'ctrl+d': 'edit.duplicate', 'ctrl+a': 'edit.selectAll', 'ctrl+e': 'edit.split',
    'ctrl+q': 'note.quantize', 'ctrl+t': 'track.add', 'ctrl+s': 'file.save',
    'ctrl+o': 'file.open', 'ctrl+n': 'file.new', 'ctrl+r': 'file.exportWav', 'ctrl+shift+e': 'file.export',
    'ctrl+0': 'view.zoomFit', 'ctrl+up': 'note.octUp', 'ctrl+down': 'note.octDown',
    'delete': 'edit.delete', 'backspace': 'edit.delete',
    'f1': 'help.shortcuts', 'f5': 'view.browser', 'f6': 'view.inspector', 'f7': 'view.maximize', 'f8': 'view.agent',
    '=': 'view.zoomIn', '+': 'view.zoomIn', '-': 'view.zoomOut',
    'l': 'transport.loop', 'k': 'transport.metronome', 't': 'track.mute', 'r': 'transport.record',
    '`': 'transport.typing',
    'v': 'tool.select', 'b': 'tool.draw', 'e': 'tool.erase', 'x': 'tool.slice', 'm': 'tool.mute',
  };

  function comboOf(e) {
    let s = '';
    if (e.ctrlKey || e.metaKey) s += 'ctrl+';
    if (e.shiftKey) s += 'shift+';
    if (e.altKey) s += 'alt+';
    let k = e.key.toLowerCase();
    if (k === ' ') k = 'space';
    s += k;
    return s;
  }

  document.addEventListener('keydown', (e) => {
    if (isEditableTarget(e)) return;
    const combo = comboOf(e);

    // 键盘演奏模式：字母键让给演奏
    if (S.ui.typing && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const k = e.key.toLowerCase();
      if (k in KEYMAP) {
        if (!downKeys.has(k) && !e.repeat) {
          downKeys.add(k);
          const p = typingPitch(k);
          if (p != null && p <= 127) MC.audio.noteOn(p, typingVel);
        }
        e.preventDefault();
        return;
      }
      if (k === 'z' || k === 'x') {
        MC.audio.allNotesOff();
        S.setUI('octave', clampOct(S.ui.octave + (k === 'z' ? -1 : 1)));
        ui.toast('演奏八度：' + S.ui.octave);
        e.preventDefault();
        return;
      }
      if (k === 'c' || k === 'v') {
        typingVel = Math.max(20, Math.min(127, typingVel + (k === 'c' ? -10 : 10)));
        ui.toast('演奏力度：' + typingVel);
        e.preventDefault();
        return;
      }
    }

    // 方向键微调
    if (!e.ctrlKey && !e.metaKey && (combo === 'left' || combo === 'right' || combo === 'up' || combo === 'down' ||
        combo === 'shift+left' || combo === 'shift+right')) {
      if (handleArrows(combo, e)) { e.preventDefault(); return; }
    }

    const id = KEYBINDS[combo];
    if (id) {
      CMD.run(id);
      e.preventDefault();
    }
  });
  document.addEventListener('keyup', (e) => {
    const k = e.key.toLowerCase();
    if (downKeys.has(k)) {
      downKeys.delete(k);
      const p = typingPitch(k);
      if (p != null) MC.audio.noteOff(p);
    }
  });
  window.addEventListener('blur', () => {
    downKeys.clear();
    MC.audio.allNotesOff();
  });

  function clampOct(o) { return Math.max(1, Math.min(7, o)); }

  function handleArrows(combo, e) {
    if (S.ui.focus === 'pianoroll') {
      const g = S.snapTicks() || 120;
      if (combo === 'left') return S.transform('nudge', -g);
      if (combo === 'right') return S.transform('nudge', g);
      if (combo === 'shift+left') return S.transform('length', -g);
      if (combo === 'shift+right') return S.transform('length', g);
      if (combo === 'up') return S.transform('transpose', 1);
      if (combo === 'down') return S.transform('transpose', -1);
    } else {
      const items = S.selClips();
      if (!items.length) return false;
      const g = S.arrSnapTicks() || S.beatTicks();
      if (combo === 'left' || combo === 'right') {
        const d = (combo === 'left' ? -1 : 1) * g;
        const minStart = Math.min(...items.map((it) => it.clip.start));
        const shift = Math.max(d, -minStart);
        if (!shift) return true;
        for (const it of items) it.clip.start += shift;
        S.commit('移动片段', true);
        return true;
      }
      if (combo === 'up' || combo === 'down') {
        const tracks = S.project.tracks;
        const dir = combo === 'up' ? -1 : 1;
        let moved = false;
        for (const it of items) {
          const i = tracks.indexOf(it.track);
          const j = i + dir;
          if (j < 0 || j >= tracks.length) continue;
          const idx = it.track.clips.indexOf(it.clip);
          if (idx >= 0) it.track.clips.splice(idx, 1);
          tracks[j].clips.push(it.clip);
          it.track = tracks[j];
          if (it.clip.id === S.sel.clipId) S.sel.trackId = tracks[j].id;
          moved = true;
        }
        if (moved) S.commit('移动片段', true);
        return true;
      }
    }
    return false;
  }
})();

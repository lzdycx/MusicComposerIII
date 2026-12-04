/* ============================================================
   Music Composer III — store.js
   数据模型：工程 → 轨道 → 片段 → 音符；选择状态；撤销 / 重做；自动保存
   ------------------------------------------------------------
   project = { name, bpm, timeSig:[分子,分母], key, scale, master, loop:{on,start,end}, tracks:[] }
   track   = { id, name, inst, color, vol, pan, rev, dly, mute, solo, clips:[] }
   clip    = { id, name, start, len, notes:[] }          start / len 为绝对 tick
   note    = { id, p, s, l, v, m? }                      p 音高，s 相对片段起点的 tick，l 长度，v 力度，m 静音
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ, bus = MC.bus, clamp = MC.clamp;

  const S = (MC.store = {
    project: null,
    /** 选择状态（不进入撤销历史） */
    sel: { trackId: null, clipId: null, notes: new Set(), clips: new Set() },
    /** 界面状态（不进入撤销历史） */
    ui: {
      tool: 'select',        // select | draw | erase | slice | mute
      snap: '1/16',          // 钢琴卷帘吸附网格
      arrSnap: 'bar',        // 编排区吸附：bar | beat | grid | off
      noteLen: PPQ,          // 新音符默认长度
      velocity: 100,         // 新音符默认力度
      chord: 'none',         // 和弦画笔
      scaleHL: true,         // 音阶高亮
      scaleLock: false,      // 音阶锁定
      ghost: true,           // 显示其他轨道的幽灵音符
      follow: true,          // 播放时跟随播放头
      typing: false,         // 电脑键盘演奏
      octave: 4,             // 键盘演奏的八度
      metronome: false,
      countIn: true,         // 录音前预备一小节
      recQuantize: true,     // 录音自动量化
      focus: 'pianoroll',    // 键盘操作的目标：pianoroll | arrange
      bottomTab: 'pianoroll',
    },
    clipboard: null,
    undoStack: [],
    redoStack: [],
    saved: '',
    unsaved: false,
    saveFailed: false,
  });

  /* ---------------------------------------------------------
     工厂
     --------------------------------------------------------- */
  S.newProject = function () {
    return {
      name: '未命名工程', bpm: 120, timeSig: [4, 4], key: 0, scale: 'major', master: 0.8,
      loop: { on: false, start: 0, end: PPQ * 16 }, tracks: [],
    };
  };
  S.makeNote = function (p, s, l, v) {
    return { id: MC.nextId(), p, s, l, v: v == null ? 100 : v };
  };
  S.makeClip = function (start, len, name) {
    return { id: MC.nextId(), name: name || '', start, len, notes: [] };
  };
  S.cloneClip = function (c) {
    return {
      id: MC.nextId(), name: c.name, start: c.start, len: c.len,
      notes: c.notes.map((n) => Object.assign({}, n, { id: MC.nextId() })),
    };
  };

  const COLOR_ORDER = [6, 2, 4, 9, 0, 8, 5, 1, 3, 7, 10, 11];
  function nextColor() {
    const used = new Set(S.project.tracks.map((t) => t.color));
    for (const i of COLOR_ORDER) if (!used.has(MC.TRACK_COLORS[i])) return MC.TRACK_COLORS[i];
    return MC.TRACK_COLORS[COLOR_ORDER[S.project.tracks.length % 12]];
  }
  function uniqueName(base) {
    const names = new Set(S.project.tracks.map((t) => t.name));
    if (!names.has(base)) return base;
    for (let i = 2; ; i++) if (!names.has(base + ' ' + i)) return base + ' ' + i;
  }

  /* ---------------------------------------------------------
     时间 / 查询
     --------------------------------------------------------- */
  S.beatTicks = () => (PPQ * 4) / S.project.timeSig[1];
  S.barTicks = () => S.beatTicks() * S.project.timeSig[0];
  /** 钢琴卷帘吸附步长（0 = 关闭） */
  S.snapTicks = function () {
    const s = MC.SNAPS.find((x) => x.id === S.ui.snap);
    return s ? s.ticks : 120;
  };
  /** 编排区吸附步长（0 = 关闭） */
  S.arrSnapTicks = function () {
    const m = S.ui.arrSnap;
    return m === 'bar' ? S.barTicks() : m === 'beat' ? S.beatTicks() : m === 'grid' ? S.snapTicks() : 0;
  };
  S.songEnd = function () {
    let e = 0;
    for (const t of S.project.tracks) for (const c of t.clips) if (c.start + c.len > e) e = c.start + c.len;
    return e;
  };
  S.track = (id) => S.project.tracks.find((t) => t.id === id) || null;
  S.activeTrack = () => S.track(S.sel.trackId);
  S.findClip = function (id) {
    for (const track of S.project.tracks) {
      const clip = track.clips.find((c) => c.id === id);
      if (clip) return { track, clip };
    }
    return null;
  };
  S.activeClip = function () {
    const tr = S.activeTrack();
    return (tr && tr.clips.find((c) => c.id === S.sel.clipId)) || null;
  };
  S.selNotes = function () {
    const c = S.activeClip();
    return c ? c.notes.filter((n) => S.sel.notes.has(n.id)) : [];
  };
  S.selClips = function () {
    const out = [];
    for (const track of S.project.tracks) for (const clip of track.clips) if (S.sel.clips.has(clip.id)) out.push({ track, clip });
    return out;
  };
  S.isDrum = (track) => !!(track && MC.INST[track.inst] && MC.INST[track.inst].drums);
  S.anySolo = () => S.project.tracks.some((t) => t.solo);
  /** 轨道当前是否不发声（被静音，或有其他轨道独奏） */
  S.isSilent = (track) => track.mute || (S.anySolo() && !track.solo);

  /* ---------------------------------------------------------
     界面状态 / 选择
     --------------------------------------------------------- */
  S.setUI = function (key, val) {
    if (S.ui[key] === val) return;
    S.ui[key] = val;
    bus.emit('ui', { key });
  };
  S.setFocus = (name) => S.setUI('focus', name);

  function clipAtPlayhead(tr) {
    if (!tr.clips.length) return null;
    const tk = MC.transport ? MC.transport.tick : 0;
    return tr.clips.find((c) => tk >= c.start && tk < c.start + c.len) ||
      tr.clips.reduce((a, b) => (b.start < a.start ? b : a));
  }
  S.selectTrack = function (id) {
    if (S.sel.trackId === id) return;
    S.sel.trackId = id;
    const tr = S.track(id);
    const c = tr ? clipAtPlayhead(tr) : null;
    S.sel.clipId = c ? c.id : null;
    S.sel.notes.clear();
    bus.emit('selection');
  };
  S.setActiveClip = function (id) {
    const f = id == null ? null : S.findClip(id);
    if (f) {
      if (S.sel.clipId === id && S.sel.trackId === f.track.id) return;
      S.sel.trackId = f.track.id;
      S.sel.clipId = id;
    } else {
      if (S.sel.clipId == null) return;
      S.sel.clipId = null;
    }
    S.sel.notes.clear();
    bus.emit('selection');
  };
  S.setNoteSel = function (ids) {
    S.sel.notes = new Set(ids);
    bus.emit('selection');
  };
  S.setClipSel = function (ids) {
    S.sel.clips = new Set(ids);
    bus.emit('selection');
  };

  /** 数据变化后修正失效的选择 */
  S.fixSelection = function () {
    const P = S.project;
    if (!S.track(S.sel.trackId)) S.sel.trackId = P.tracks.length ? P.tracks[0].id : null;
    const tr = S.activeTrack();
    const clip = tr && tr.clips.find((c) => c.id === S.sel.clipId);
    if (!clip) {
      const c = tr ? clipAtPlayhead(tr) : null;
      S.sel.clipId = c ? c.id : null;
      S.sel.notes.clear();
    } else if (S.sel.notes.size) {
      const ids = new Set(clip.notes.map((n) => n.id));
      for (const id of Array.from(S.sel.notes)) if (!ids.has(id)) S.sel.notes.delete(id);
    }
    if (S.sel.clips.size) {
      const all = new Set();
      for (const t of P.tracks) for (const c of t.clips) all.add(c.id);
      for (const id of Array.from(S.sel.clips)) if (!all.has(id)) S.sel.clips.delete(id);
    }
  };

  /* ---------------------------------------------------------
     撤销 / 重做 / 自动保存
     --------------------------------------------------------- */
  const MAX_UNDO = 100;
  const SAVE_KEY = 'mc3.project';

  const autosave = MC.debounce(function () {
    try {
      localStorage.setItem(SAVE_KEY, S.saved);
      S.unsaved = false;
      S.saveFailed = false;
    } catch (e) {
      S.saveFailed = true;
    }
    bus.emit('saved');
  }, 700);
  S.flushSave = () => autosave.flush();
  S.saveNow = function () { autosave(); autosave.flush(); };
  function touch() {
    S.unsaved = true;
    autosave();
  }

  /**
   * 提交一次修改：把修改前的状态压入撤销栈，并通知各视图刷新。
   * @param label 撤销菜单中显示的名称
   * @param merge 为 true 时，短时间内连续的同名操作合并为一步（方向键微调、滑杆拖动等）
   */
  S.commit = function (label, merge) {
    const cur = JSON.stringify(S.project);
    if (cur !== S.saved) {
      const top = S.undoStack[S.undoStack.length - 1];
      const now = Date.now();
      if (merge && top && top.label === label && now - top.time < 900) {
        top.time = now;
      } else {
        S.undoStack.push({ state: S.saved, label: label || '编辑', time: now });
        if (S.undoStack.length > MAX_UNDO) S.undoStack.shift();
      }
      S.redoStack.length = 0;
      S.saved = cur;
      touch();
      bus.emit('history');
    }
    bus.emit('project');
    return true;
  };

  function restore(state) {
    S.project = JSON.parse(state);
    S.saved = state;
    S.fixSelection();
    touch();
    bus.emit('project', { restored: true });
    bus.emit('selection');
    bus.emit('history');
  }
  S.undo = function () {
    const e = S.undoStack.pop();
    if (!e) return null;
    S.redoStack.push({ state: S.saved, label: e.label, time: 0 });
    restore(e.state);
    return e.label;
  };
  S.redo = function () {
    const e = S.redoStack.pop();
    if (!e) return null;
    S.undoStack.push({ state: S.saved, label: e.label, time: 0 });
    restore(e.state);
    return e.label;
  };

  /* ---------------------------------------------------------
     载入 / 校验
     --------------------------------------------------------- */
  function num(v, lo, hi, def) {
    v = +v;
    return isFinite(v) ? clamp(v, lo, hi) : def;
  }
  /**
   * 保留工程里已有的 id（数字或主机返回的字符串都可以），只给缺失的补新 id。
   * 以前这里无条件 nextId()，导致每次 S.load / S.preview 都把 id 换一遍：
   * Agent 的变更集按 id 匹配不上，接受后看起来「什么都没写进工程」。
   */
  function keepId(v) {
    return v == null || v === '' ? MC.nextId() : v;
  }
  function normalize(p) {
    p = p && typeof p === 'object' ? p : {};
    const out = S.newProject();
    out.name = String(p.name || out.name).slice(0, 60);
    out.bpm = Math.round(num(p.bpm, 20, 300, 120) * 100) / 100;
    if (Array.isArray(p.timeSig)) {
      const n = Math.round(num(p.timeSig[0], 1, 16, 4));
      const d = [1, 2, 4, 8, 16].indexOf(+p.timeSig[1]) >= 0 ? +p.timeSig[1] : 4;
      out.timeSig = [n, d];
    }
    out.key = ((Math.round(num(p.key, 0, 11, 0)) % 12) + 12) % 12;
    out.scale = MC.SCALES.some((s) => s.id === p.scale) ? p.scale : 'major';
    out.master = num(p.master, 0, 1, 0.8);
    const bar = ((PPQ * 4) / out.timeSig[1]) * out.timeSig[0];
    const L = p.loop || {};
    const ls = Math.max(0, Math.round(num(L.start, 0, 1e9, 0)));
    const le = Math.round(num(L.end, 0, 1e9, ls + bar * 4));
    out.loop = { on: !!L.on, start: ls, end: le > ls ? le : ls + bar * 4 };
    out.tracks = (Array.isArray(p.tracks) ? p.tracks : []).map(function (t, i) {
      t = t || {};
      const inst = typeof t.inst === 'string' && t.inst ? t.inst : 'piano';
      return {
        id: keepId(t.id),
        name: String(t.name || '轨道 ' + (i + 1)).slice(0, 40),
        inst,
        color: /^#[0-9a-f]{6}$/i.test(t.color) ? t.color.toLowerCase() : MC.TRACK_COLORS[COLOR_ORDER[i % 12]],
        vol: num(t.vol, 0, 1, 0.7),
        pan: num(t.pan, -1, 1, 0),
        rev: num(t.rev, 0, 1, MC.instInfo(inst).rev),
        dly: num(t.dly, 0, 1, 0),
        mute: !!t.mute,
        solo: !!t.solo,
        clips: (Array.isArray(t.clips) ? t.clips : []).map(function (c) {
          c = c || {};
          return {
            id: keepId(c.id),
            name: String(c.name || '').slice(0, 40),
            start: Math.max(0, Math.round(num(c.start, 0, 1e9, 0))),
            len: Math.max(1, Math.round(num(c.len, 1, 1e9, bar))),
            notes: (Array.isArray(c.notes) ? c.notes : []).map(function (n) {
              n = n || {};
              const o = {
                id: keepId(n.id),
                p: Math.round(num(n.p, 0, 127, 60)),
                s: Math.round(num(n.s, -1e9, 1e9, 0)),
                l: Math.max(1, Math.round(num(n.l, 1, 1e9, 120))),
                v: Math.round(num(n.v, 1, 127, 100)),
              };
              if (n.m) o.m = true;
              return o;
            }),
          };
        }),
      };
    });
    return out;
  }

  /** 载入一个工程（清空撤销历史） */
  S.load = function (proj) {
    S.project = normalize(proj);
    S.undoStack = [];
    S.redoStack = [];
    S.saved = JSON.stringify(S.project);
    S.sel = { trackId: null, clipId: null, notes: new Set(), clips: new Set() };
    S.fixSelection();
    touch();
    bus.emit('project', { loaded: true });
    bus.emit('selection');
    bus.emit('history');
  };

  /** 实时预览：把主机推来的工程贴到界面上，不动撤销栈（Agent 运行中的流式显示） */
  S.preview = function (proj) {
    if (!proj || !Array.isArray(proj.tracks)) return;
    const keepSel = S.sel;
    S.project = normalize(proj);
    S.sel = keepSel;
    S.fixSelection();
    bus.emit('project', { live: true });
  };
  /** 启动时读取上次自动保存的工程；没有则返回 false */
  S.loadSaved = function () {
    try {
      const raw = localStorage.getItem(SAVE_KEY);
      if (!raw) return false;
      const p = JSON.parse(raw);
      if (!p || !Array.isArray(p.tracks)) return false;
      S.load(p);
      return true;
    } catch (e) {
      return false;
    }
  };
  /**
   * 空状态启动：给各模块一个合法的空工程，但不触发自动保存、也不动本机已有存档。
   * 乐谱界面在「新建 / 打开 / 继续上次」之后才由 app.setProjectOpen(true) 显示。
   */
  S.bootBlank = function () {
    S.project = S.newProject();
    S.saved = JSON.stringify(S.project);
    S.undoStack = [];
    S.redoStack = [];
    S.sel = { trackId: null, clipId: null, notes: new Set(), clips: new Set() };
    S.unsaved = false;
    S.saveFailed = false;
  };
  /** 本机自动保存的工程（欢迎页「继续上次」用），没有则返回 null */
  S.savedProject = function () {
    try {
      const raw = localStorage.getItem(SAVE_KEY);
      if (!raw) return null;
      const p = JSON.parse(raw);
      if (!p || !Array.isArray(p.tracks)) return null;
      return p;
    } catch (e) {
      return null;
    }
  };

  /* ---------------------------------------------------------
     轨道
     --------------------------------------------------------- */
  S.addTrack = function (instId, name) {
    const inst = MC.instInfo(instId);
    const tr = {
      id: MC.nextId(), name: name || uniqueName(inst.name), inst: inst.id, color: nextColor(),
      vol: 0.7, pan: 0, rev: inst.rev, dly: 0, mute: false, solo: false, clips: [],
    };
    S.project.tracks.push(tr);
    S.sel.trackId = tr.id;
    S.sel.clipId = null;
    S.sel.notes.clear();
    S.sel.clips.clear();
    S.commit('添加轨道');
    bus.emit('selection');
    return tr;
  };
  S.removeTrack = function (id) {
    const list = S.project.tracks;
    const i = list.findIndex((t) => t.id === id);
    if (i < 0) return;
    list.splice(i, 1);
    if (S.sel.trackId === id) S.sel.trackId = list.length ? list[Math.min(i, list.length - 1)].id : null;
    S.fixSelection();
    S.commit('删除轨道');
    bus.emit('selection');
  };
  S.duplicateTrack = function (id) {
    const list = S.project.tracks;
    const i = list.findIndex((t) => t.id === id);
    if (i < 0) return null;
    const src = list[i];
    const tr = Object.assign({}, src, { id: MC.nextId(), name: uniqueName(src.name + ' 副本'), clips: src.clips.map(S.cloneClip) });
    list.splice(i + 1, 0, tr);
    S.sel.trackId = tr.id;
    S.sel.clipId = null;
    S.sel.clips.clear();
    S.fixSelection();
    S.commit('复制轨道');
    bus.emit('selection');
    return tr;
  };
  S.moveTrack = function (id, dir) {
    const list = S.project.tracks;
    const i = list.findIndex((t) => t.id === id);
    const j = i + dir;
    if (i < 0 || j < 0 || j >= list.length) return;
    const t = list[i];
    list[i] = list[j];
    list[j] = t;
    S.commit('调整轨道顺序');
  };

  /* ---------------------------------------------------------
     片段
     --------------------------------------------------------- */
  S.addClip = function (track, start, len, name) {
    const c = S.makeClip(start, len, name);
    track.clips.push(c);
    return c;
  };
  S.removeClips = function (ids) {
    const set = new Set(ids);
    for (const t of S.project.tracks) t.clips = t.clips.filter((c) => !set.has(c.id));
    S.fixSelection();
  };
  /** 在绝对位置 tick 处把片段一分为二，返回右半部分 */
  S.splitClip = function (track, clip, tick) {
    const at = tick - clip.start;
    if (at <= 0 || at >= clip.len) return null;
    const right = { id: MC.nextId(), name: clip.name, start: tick, len: clip.len - at, notes: [] };
    const keep = [];
    for (const n of clip.notes) {
      if (n.s >= at) {
        n.s -= at;
        right.notes.push(n);
      } else {
        if (n.s + n.l > at) n.l = at - n.s;
        keep.push(n);
      }
    }
    clip.notes = keep;
    clip.len = at;
    track.clips.push(right);
    return right;
  };

  /** 扩展片段使其覆盖 [from, to)（绝对 tick，按小节对齐，只增不减） */
  S.extendClip = function (clip, from, to) {
    const bar = S.barTicks();
    if (from < clip.start) {
      const ns = Math.max(0, Math.floor(from / bar) * bar);
      const d = clip.start - ns;
      if (d > 0) {
        clip.start = ns;
        clip.len += d;
        for (const n of clip.notes) n.s += d;
      }
    }
    if (to > clip.start + clip.len) clip.len = Math.ceil((to - clip.start) / bar) * bar;
  };

  /**
   * 在钢琴卷帘 tick 处输入音符时，决定音符应写入哪个片段：
   *   1. 落在当前片段内 → 当前片段
   *   2. 落在同轨道其他片段内 → 切换到那个片段
   *   3. 落在空白处 → 能无遮挡地延伸当前片段就延伸，否则在该小节新建片段
   */
  S.clipForInput = function (track, tick) {
    const act = S.sel.trackId === track.id ? S.activeClip() : null;
    if (act && tick >= act.start && tick < act.start + act.len) return act;
    const inside = track.clips.find((c) => tick >= c.start && tick < c.start + c.len);
    if (inside) {
      S.setActiveClip(inside.id);
      return inside;
    }
    if (act) {
      const lo = Math.min(act.start, tick), hi = Math.max(act.start + act.len, tick + 1);
      const blocked = track.clips.some((c) => c !== act && c.start < hi && c.start + c.len > lo);
      if (!blocked) {
        S.extendClip(act, tick, tick + 1);
        return act;
      }
    }
    const bar = S.barTicks();
    const clip = S.addClip(track, Math.floor(tick / bar) * bar, bar);
    S.setActiveClip(clip.id);
    return clip;
  };

  /* ---------------------------------------------------------
     音符
     --------------------------------------------------------- */
  S.addNote = function (clip, p, s, l, v) {
    const n = S.makeNote(p, s, l, v);
    clip.notes.push(n);
    return n;
  };
  S.removeNotes = function (clip, ids) {
    const set = ids instanceof Set ? ids : new Set(ids);
    clip.notes = clip.notes.filter((n) => !set.has(n.id));
    for (const id of set) S.sel.notes.delete(id);
  };

  function spanOf(clip, list) {
    let lo = Infinity, hi = -Infinity;
    for (const n of list) {
      if (clip.start + n.s < lo) lo = clip.start + n.s;
      if (clip.start + n.s + n.l > hi) hi = clip.start + n.s + n.l;
    }
    return [lo, hi];
  }

  /** 处理对象：选中的音符；没有选中时为当前片段的全部音符 */
  S.targets = function () {
    const c = S.activeClip();
    if (!c) return [];
    const sel = c.notes.filter((n) => S.sel.notes.has(n.id));
    return sel.length ? sel : c.notes.slice();
  };

  /** 对音符做批量处理，成功返回 true */
  S.transform = function (kind, arg) {
    const clip = S.activeClip();
    const list = S.targets();
    if (!clip || !list.length) return false;
    const g = S.snapTicks() || 120;
    let label = '';
    let merge = false;
    switch (kind) {
      case 'quantize':
        for (const n of list) n.s = Math.max(-clip.start, Math.round((clip.start + n.s) / g) * g - clip.start);
        label = '量化';
        break;
      case 'humanize':
        for (const n of list) {
          n.s = Math.max(-clip.start, n.s + Math.round((Math.random() - 0.5) * 30));
          n.v = clamp(n.v + Math.round((Math.random() - 0.5) * 24), 1, 127);
        }
        label = '人性化';
        break;
      case 'legato': {
        const starts = Array.from(new Set(list.map((n) => n.s))).sort((a, b) => a - b);
        for (const n of list) {
          const next = starts.find((s) => s > n.s);
          if (next != null) n.l = next - n.s;
        }
        label = '连奏';
        break;
      }
      case 'staccato':
        for (const n of list) n.l = Math.max(30, Math.round(n.l / 2));
        label = '断奏';
        break;
      case 'reverse': {
        let lo = Infinity, hi = -Infinity;
        for (const n of list) { lo = Math.min(lo, n.s); hi = Math.max(hi, n.s + n.l); }
        for (const n of list) n.s = lo + (hi - (n.s + n.l));
        label = '时间反向';
        break;
      }
      case 'invert': {
        let lo = 127, hi = 0;
        for (const n of list) { lo = Math.min(lo, n.p); hi = Math.max(hi, n.p); }
        for (const n of list) n.p = lo + hi - n.p;
        label = '音高倒影';
        break;
      }
      case 'transpose': {
        const d = arg | 0;
        if (list.some((n) => n.p + d < 0 || n.p + d > 127)) return false;
        for (const n of list) n.p += d;
        label = '移调';
        merge = true;
        break;
      }
      case 'stretch': {
        let lo = Infinity;
        for (const n of list) lo = Math.min(lo, n.s);
        for (const n of list) {
          n.s = Math.round(lo + (n.s - lo) * arg);
          n.l = Math.max(15, Math.round(n.l * arg));
        }
        label = arg > 1 ? '时值加倍' : '时值减半';
        break;
      }
      case 'nudge': {
        const lo = spanOf(clip, list)[0];
        const d = Math.max(arg, -lo);
        if (!d) return false;
        for (const n of list) n.s += d;
        label = '移动音符';
        merge = true;
        break;
      }
      case 'length':
        for (const n of list) n.l = Math.max(Math.min(n.l, g), n.l + arg);
        label = '调整音符长度';
        merge = true;
        break;
      case 'setLength':
        for (const n of list) n.l = Math.max(15, arg | 0);
        label = '调整音符长度';
        break;
      case 'velocity':
        for (const n of list) n.v = clamp(n.v + arg, 1, 127);
        label = '调整力度';
        merge = true;
        break;
      case 'setVelocity':
        for (const n of list) n.v = clamp(arg | 0, 1, 127);
        label = '调整力度';
        merge = true;
        break;
      case 'mute': {
        const to = !list.every((n) => n.m);
        for (const n of list) { if (to) n.m = true; else delete n.m; }
        label = to ? '静音音符' : '取消静音';
        break;
      }
      default:
        return false;
    }
    const span = spanOf(clip, list);
    S.extendClip(clip, span[0], span[1]);
    S.commit(label, merge);
    return true;
  };

  S.deleteNotes = function () {
    const clip = S.activeClip();
    if (!clip || !S.sel.notes.size) return 0;
    const n = S.sel.notes.size;
    S.removeNotes(clip, new Set(S.sel.notes));
    S.commit('删除音符');
    bus.emit('selection');
    return n;
  };
  S.selectAllNotes = function () {
    const clip = S.activeClip();
    if (clip) S.setNoteSel(clip.notes.map((n) => n.id));
  };
  S.copyNotes = function () {
    const list = S.selNotes();
    if (!list.length) return 0;
    let lo = Infinity, hi = -Infinity;
    for (const n of list) { lo = Math.min(lo, n.s); hi = Math.max(hi, n.s + n.l); }
    S.clipboard = {
      type: 'notes', span: hi - lo,
      notes: list.map((n) => ({ p: n.p, s: n.s - lo, l: n.l, v: n.v, m: n.m })),
    };
    return list.length;
  };

  /**
   * 在绝对位置 tick 处写入一组音符并选中它们。
   * @param notes [{p, s, l, v, m?}]  s 为相对 tick 的偏移
   */
  S.insertNotes = function (tick, notes, label) {
    const tr = S.activeTrack();
    if (!tr || !notes.length) return 0;
    tick = Math.max(0, Math.round(tick));
    const clip = S.clipForInput(tr, tick);
    const ids = [];
    let end = tick + 1;
    for (const n of notes) {
      const m = S.addNote(clip, clamp(n.p, 0, 127), tick - clip.start + n.s, n.l, n.v);
      if (n.m) m.m = true;
      ids.push(m.id);
      end = Math.max(end, tick + n.s + n.l);
    }
    S.extendClip(clip, tick, end);
    S.sel.notes = new Set(ids);
    S.commit(label || '插入音符');
    bus.emit('selection');
    return ids.length;
  };
  S.pasteNotes = function (tick) {
    const cb = S.clipboard;
    if (!cb || cb.type !== 'notes') return 0;
    return S.insertNotes(tick, cb.notes, '粘贴音符');
  };
  /** 把选中的音符紧接着再复制一份 */
  S.duplicateNotes = function () {
    const clip = S.activeClip();
    const list = S.selNotes();
    if (!clip || !list.length) return 0;
    const g = S.snapTicks() || 1;
    let lo = Infinity, hi = -Infinity;
    for (const n of list) { lo = Math.min(lo, n.s); hi = Math.max(hi, n.s + n.l); }
    const shift = Math.ceil((hi - lo) / g) * g;
    const ids = [];
    for (const n of list) {
      const m = S.addNote(clip, n.p, n.s + shift, n.l, n.v);
      if (n.m) m.m = true;
      ids.push(m.id);
    }
    S.extendClip(clip, clip.start + lo + shift, clip.start + hi + shift);
    S.sel.notes = new Set(ids);
    S.commit('创建音符副本');
    bus.emit('selection');
    return ids.length;
  };

  /* ---------------------------------------------------------
     片段的批量编辑（编排区）
     --------------------------------------------------------- */
  S.deleteClips = function () {
    const n = S.sel.clips.size;
    if (!n) return 0;
    S.removeClips(Array.from(S.sel.clips));
    S.commit('删除片段');
    bus.emit('selection');
    return n;
  };
  S.selectAllClips = function () {
    const ids = [];
    for (const t of S.project.tracks) for (const c of t.clips) ids.push(c.id);
    S.setClipSel(ids);
  };
  S.copyClips = function () {
    const items = S.selClips();
    if (!items.length) return 0;
    const tracks = S.project.tracks;
    let lo = Infinity, hi = -Infinity, top = Infinity;
    for (const it of items) {
      lo = Math.min(lo, it.clip.start);
      hi = Math.max(hi, it.clip.start + it.clip.len);
      top = Math.min(top, tracks.indexOf(it.track));
    }
    S.clipboard = {
      type: 'clips', span: hi - lo,
      clips: items.map((it) => ({
        row: tracks.indexOf(it.track) - top, start: it.clip.start - lo, len: it.clip.len, name: it.clip.name,
        notes: it.clip.notes.map((n) => ({ p: n.p, s: n.s, l: n.l, v: n.v, m: n.m })),
      })),
    };
    return items.length;
  };
  S.pasteClips = function (tick) {
    const cb = S.clipboard;
    const tracks = S.project.tracks;
    if (!cb || cb.type !== 'clips' || !tracks.length) return 0;
    const base = Math.max(0, tracks.findIndex((t) => t.id === S.sel.trackId));
    const ids = [];
    for (const c of cb.clips) {
      const tr = tracks[Math.min(tracks.length - 1, base + c.row)];
      const clip = S.addClip(tr, tick + c.start, c.len, c.name);
      for (const n of c.notes) {
        const m = S.addNote(clip, n.p, n.s, n.l, n.v);
        if (n.m) m.m = true;
      }
      ids.push(clip.id);
    }
    S.sel.clips = new Set(ids);
    S.commit('粘贴片段');
    bus.emit('selection');
    return ids.length;
  };
  /** 把选中的片段紧接着再复制一份 */
  S.duplicateClips = function () {
    const items = S.selClips();
    if (!items.length) return 0;
    let lo = Infinity, hi = -Infinity;
    for (const it of items) { lo = Math.min(lo, it.clip.start); hi = Math.max(hi, it.clip.start + it.clip.len); }
    const ids = [];
    let activeCopy = null;
    for (const it of items) {
      const c = S.cloneClip(it.clip);
      c.start += hi - lo;
      it.track.clips.push(c);
      ids.push(c.id);
      if (it.clip.id === S.sel.clipId) activeCopy = c;
    }
    S.sel.clips = new Set(ids);
    if (activeCopy) { S.sel.clipId = activeCopy.id; S.sel.notes.clear(); }
    S.commit('创建片段副本');
    bus.emit('selection');
    return ids.length;
  };
  /** 在 tick 处分割片段：优先处理选中的片段，否则处理当前轨道上跨过该位置的片段 */
  S.splitClipsAt = function (tick) {
    let items = S.selClips().filter((it) => tick > it.clip.start && tick < it.clip.start + it.clip.len);
    if (!items.length) {
      const tr = S.activeTrack();
      if (tr) items = tr.clips.filter((c) => tick > c.start && tick < c.start + c.len).map((clip) => ({ track: tr, clip }));
    }
    let n = 0;
    for (const it of items) if (S.splitClip(it.track, it.clip, tick)) n++;
    if (n) {
      S.fixSelection();
      S.commit('分割片段');
      bus.emit('selection');
    }
    return n;
  };
})();

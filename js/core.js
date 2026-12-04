/* ============================================================
   Music Composer III — core.js
   通用工具、事件总线、乐理常量、主题色表
   ============================================================ */
(function () {
  'use strict';
  const MC = (window.MC = window.MC || {});

  /** 每个四分音符的 tick 数（时间的最小单位） */
  MC.PPQ = 480;

  /* ---------------------------------------------------------
     基础工具
     --------------------------------------------------------- */
  MC.clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);

  let idSeq = 1;
  MC.nextId = () => idSeq++;

  MC.debounce = function (fn, ms) {
    let t = 0;
    const d = function () {
      clearTimeout(t);
      t = setTimeout(() => { t = 0; fn(); }, ms);
    };
    d.flush = function () {
      if (t) { clearTimeout(t); t = 0; fn(); }
    };
    return d;
  };

  MC.$ = (sel, root) => (root || document).querySelector(sel);
  MC.$$ = (sel, root) => Array.from((root || document).querySelectorAll(sel));

  function append(el, kid) {
    if (kid == null || kid === false) return;
    if (Array.isArray(kid)) { for (const k of kid) append(el, k); return; }
    el.appendChild(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }

  /**
   * 创建 DOM 元素：h('div', { class: 'a', onclick: fn, style: { '--c': '#fff' } }, 子节点…)
   * 注意：range 滑杆的 value 请在 min/max/step 之后设置。
   */
  MC.h = function (tag, props) {
    const el = document.createElement(tag);
    if (props) {
      for (const k in props) {
        const v = props[k];
        if (v == null || v === false) continue;
        if (k === 'class') el.className = v;
        else if (k === 'text') el.textContent = v;
        else if (k === 'html') el.innerHTML = v;
        else if (k === 'style') {
          if (typeof v === 'string') el.style.cssText = v;
          else for (const s in v) { if (s.startsWith('--')) el.style.setProperty(s, v[s]); else el.style[s] = v[s]; }
        } else if (k === 'data') {
          for (const d in v) el.dataset[d] = v[d];
        } else if (k.length > 2 && k.startsWith('on') && typeof v === 'function') {
          el.addEventListener(k.slice(2), v);
        } else if (k in el && k.indexOf('-') < 0) {
          el[k] = v;
        } else {
          el.setAttribute(k, v === true ? '' : v);
        }
      }
    }
    for (let i = 2; i < arguments.length; i++) append(el, arguments[i]);
    return el;
  };

  /* ---------------------------------------------------------
     事件总线
       project   工程数据变化（{transient:true} 表示拖动过程中的临时变化）
       selection 选中的轨道 / 片段 / 音符变化
       ui        工具、吸附等界面状态变化
       transport 播放 / 停止 / 录音状态变化
       seek      播放头被手动移动
       history   撤销 / 重做栈变化
       saved     自动保存完成
       theme     主题切换
       live      实时演奏的按键变化
       audio     音频引擎状态变化
     --------------------------------------------------------- */
  const listeners = {};
  MC.bus = {
    on(ev, fn) { (listeners[ev] = listeners[ev] || []).push(fn); },
    emit(ev, arg) {
      const list = listeners[ev];
      if (!list) return;
      for (const fn of list) {
        try { fn(arg || {}); } catch (err) { console.error('[bus:' + ev + ']', err); }
      }
    },
  };

  /* ---------------------------------------------------------
     乐理
     --------------------------------------------------------- */
  MC.NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
  const FLAT_NAMES = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
  MC.KEY_NAMES = ['C', 'C# / Db', 'D', 'D# / Eb', 'E', 'F', 'F# / Gb', 'G', 'G# / Ab', 'A', 'A# / Bb', 'B'];
  const mod12 = (n) => ((n % 12) + 12) % 12;

  /** MIDI 音高 → 音名，60 = C4 */
  MC.noteName = (p) => MC.NOTE_NAMES[mod12(p)] + (Math.floor(p / 12) - 1);
  const BLACK = [0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 1, 0];
  MC.isBlack = (p) => BLACK[mod12(p)] === 1;

  MC.SCALES = [
    { id: 'major', name: '自然大调', short: '大调', steps: [0, 2, 4, 5, 7, 9, 11] },
    { id: 'minor', name: '自然小调', short: '小调', steps: [0, 2, 3, 5, 7, 8, 10] },
    { id: 'harmMinor', name: '和声小调', short: '和声小调', steps: [0, 2, 3, 5, 7, 8, 11] },
    { id: 'melMinor', name: '旋律小调', short: '旋律小调', steps: [0, 2, 3, 5, 7, 9, 11] },
    { id: 'pentaMajor', name: '大调五声（宫调式）', short: '五声大调', steps: [0, 2, 4, 7, 9] },
    { id: 'pentaMinor', name: '小调五声（羽调式）', short: '五声小调', steps: [0, 3, 5, 7, 10] },
    { id: 'blues', name: '布鲁斯', short: '布鲁斯', steps: [0, 3, 5, 6, 7, 10] },
    { id: 'dorian', name: '多利亚', short: '多利亚', steps: [0, 2, 3, 5, 7, 9, 10] },
    { id: 'phrygian', name: '弗里几亚', short: '弗里几亚', steps: [0, 1, 3, 5, 7, 8, 10] },
    { id: 'lydian', name: '利底亚', short: '利底亚', steps: [0, 2, 4, 6, 7, 9, 11] },
    { id: 'mixolydian', name: '混合利底亚', short: '混合利底亚', steps: [0, 2, 4, 5, 7, 9, 10] },
    { id: 'chromatic', name: '半音阶（全部音）', short: '半音阶', steps: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] },
  ];
  MC.scaleById = (id) => MC.SCALES.find((s) => s.id === id) || MC.SCALES[0];

  /** 12 个音级中哪些属于该调式 */
  MC.scaleMask = function (key, scaleId) {
    const m = new Array(12).fill(false);
    for (const s of MC.scaleById(scaleId).steps) m[mod12(key + s)] = true;
    return m;
  };

  /** 把音高吸附到最近的调内音（距离相同时取较低者） */
  MC.snapToScale = function (p, key, scaleId) {
    const m = MC.scaleMask(key, scaleId);
    for (let d = 0; d < 7; d++) {
      if (p - d >= 0 && m[mod12(p - d)]) return p - d;
      if (p + d <= 127 && m[mod12(p + d)]) return p + d;
    }
    return p;
  };

  /** 是否为小调色彩（第三级为小三度） */
  MC.isMinorish = (scaleId) => MC.scaleById(scaleId).steps.indexOf(3) >= 0 && MC.scaleById(scaleId).steps.indexOf(4) < 0;

  /** 用于配和弦的七声音阶：非七声音阶退回到同主音的大调 / 小调 */
  MC.harmonyScale = function (scaleId) {
    const sc = MC.scaleById(scaleId);
    if (sc.steps.length === 7) return sc;
    return MC.scaleById(MC.isMinorish(scaleId) ? 'minor' : 'major');
  };

  /** 该调是否习惯用降号记谱 */
  MC.useFlats = function (key, scaleId) {
    const rel = MC.isMinorish(scaleId) ? mod12(key + 3) : mod12(key);
    return [5, 10, 3, 8, 1].indexOf(rel) >= 0;
  };
  MC.pcName = (pc, flats) => (flats ? FLAT_NAMES : MC.NOTE_NAMES)[mod12(pc)];
  MC.keyLabel = (key, scaleId) => MC.pcName(key, MC.useFlats(key, scaleId)) + ' ' + MC.scaleById(scaleId).short;

  /** 和弦画笔可选的和弦类型 */
  MC.CHORDS = [
    { id: 'none', name: '单音', steps: [0] },
    { id: 'diatonic', name: '调内三和弦（自动）', steps: null },
    { id: 'maj', name: '大三和弦', steps: [0, 4, 7] },
    { id: 'min', name: '小三和弦 m', steps: [0, 3, 7] },
    { id: 'dim', name: '减三和弦 dim', steps: [0, 3, 6] },
    { id: 'aug', name: '增三和弦 aug', steps: [0, 4, 8] },
    { id: 'sus2', name: '挂二和弦 sus2', steps: [0, 2, 7] },
    { id: 'sus4', name: '挂四和弦 sus4', steps: [0, 5, 7] },
    { id: 'maj7', name: '大七和弦 maj7', steps: [0, 4, 7, 11] },
    { id: 'min7', name: '小七和弦 m7', steps: [0, 3, 7, 10] },
    { id: 'dom7', name: '属七和弦 7', steps: [0, 4, 7, 10] },
    { id: 'add9', name: '加九和弦 add9', steps: [0, 4, 7, 14] },
    { id: 'power', name: '强力和弦 5', steps: [0, 7, 12] },
    { id: 'oct', name: '八度叠加', steps: [0, 12] },
  ];

  /** 以 pitch 为根音，按和弦画笔类型返回要画出的全部音高 */
  MC.chordPitches = function (pitch, chordId, key, scaleId) {
    if (chordId === 'diatonic') {
      const steps = MC.scaleById(scaleId).steps;
      const n = steps.length;
      const root = MC.snapToScale(pitch, key, scaleId);
      const rel = mod12(root - key);
      const idx = steps.indexOf(rel);
      if (idx < 0) return [pitch];
      const tonic = root - rel;
      const deg = (d) => tonic + steps[(idx + d) % n] + 12 * Math.floor((idx + d) / n);
      return [deg(0), deg(2), deg(4)];
    }
    const ch = MC.CHORDS.find((c) => c.id === chordId);
    return (ch && ch.steps ? ch.steps : [0]).map((s) => pitch + s);
  };

  const QUALITY = {
    '0,4,7': '', '0,3,7': 'm', '0,3,6': 'dim', '0,4,8': 'aug',
    '0,4,7,11': 'maj7', '0,4,7,10': '7', '0,3,7,10': 'm7', '0,3,6,10': 'm7b5',
    '0,3,6,9': 'dim7', '0,3,7,11': 'mM7', '0,4,8,11': 'maj7#5', '0,4,8,10': 'aug7',
  };
  const ROMAN = ['I', 'II', 'III', 'IV', 'V', 'VI', 'VII'];

  /**
   * 生成调内和弦。
   * @param key     主音 0-11
   * @param steps7  七声音阶的音程
   * @param degree  级数 0-6
   * @param seventh 是否为七和弦
   * @param octave  根音所在八度（3 → C3..B3）
   */
  MC.buildChord = function (key, steps7, degree, seventh, octave, flats) {
    const tones = seventh ? [0, 2, 4, 6] : [0, 2, 4];
    const iv = tones.map((d) => {
      const i = degree + d;
      return steps7[i % 7] + 12 * Math.floor(i / 7) - steps7[degree];
    });
    const rootPc = mod12(key + steps7[degree]);
    const root = 12 * (octave + 1) + rootPc;
    const q = QUALITY[iv.join(',')];
    let roman = ROMAN[degree];
    if (iv[1] === 3) roman = roman.toLowerCase();
    if (iv[1] === 3 && iv[2] === 6) roman += '°';
    if (iv[1] === 4 && iv[2] === 8) roman += '+';
    if (seventh) roman += '7';
    return {
      pitches: iv.map((x) => root + x),
      name: MC.pcName(rootPc, flats) + (q == null ? '?' : q),
      roman,
      notes: iv.map((x) => MC.pcName(rootPc + x, flats)).join(' '),
      degree,
    };
  };

  /* ---------------------------------------------------------
     时间网格
     --------------------------------------------------------- */
  MC.SNAPS = [
    { id: '1/1', name: '1/1 全音符', ticks: 1920 },
    { id: '1/2', name: '1/2 二分', ticks: 960 },
    { id: '1/4', name: '1/4 四分', ticks: 480 },
    { id: '1/8', name: '1/8 八分', ticks: 240 },
    { id: '1/16', name: '1/16 十六分', ticks: 120 },
    { id: '1/32', name: '1/32 三十二分', ticks: 60 },
    { id: '1/4T', name: '1/4 三连音', ticks: 320 },
    { id: '1/8T', name: '1/8 三连音', ticks: 160 },
    { id: '1/16T', name: '1/16 三连音', ticks: 80 },
    { id: 'off', name: '关闭吸附', ticks: 0 },
  ];
  MC.LENGTHS = [
    { ticks: 1920, name: '全音符' },
    { ticks: 1440, name: '附点二分' },
    { ticks: 960, name: '二分音符' },
    { ticks: 720, name: '附点四分' },
    { ticks: 480, name: '四分音符' },
    { ticks: 360, name: '附点八分' },
    { ticks: 240, name: '八分音符' },
    { ticks: 120, name: '十六分音符' },
    { ticks: 60, name: '三十二分音符' },
  ];
  MC.TIME_SIGS = ['4/4', '3/4', '2/4', '6/8', '5/4', '7/8', '12/8', '2/2'];

  /** tick → “小节.拍.十六分”（均从 1 开始） */
  MC.fmtPos = function (tick, ts) {
    const beat = (MC.PPQ * 4) / ts[1];
    const bar = beat * ts[0];
    const b = Math.floor(tick / bar);
    const r = tick - b * bar;
    const bt = Math.floor(r / beat);
    const s = Math.floor((r - bt * beat) / (MC.PPQ / 4));
    return (b + 1) + '.' + (bt + 1) + '.' + (s + 1);
  };
  MC.fmtTime = function (sec) {
    sec = Math.max(0, sec);
    const m = Math.floor(sec / 60);
    const s = sec - m * 60;
    return String(m).padStart(2, '0') + ':' + s.toFixed(2).padStart(5, '0');
  };
  MC.fmtBpm = (bpm) => (Math.abs(bpm - Math.round(bpm)) < 0.005 ? String(Math.round(bpm)) : bpm.toFixed(1));

  /* ---------------------------------------------------------
     音量：推子位置 (0..1) ↔ 增益 / 分贝
     0.8 = 0 dB，1.0 ≈ +3.9 dB
     --------------------------------------------------------- */
  MC.posToGain = (p) => Math.pow(Math.max(0, p) / 0.8, 2);
  MC.dbToPos = (db) => 0.8 * Math.sqrt(Math.pow(10, db / 20));
  MC.fmtDb = function (p) {
    if (p <= 0.004) return '-∞';
    const d = 20 * Math.log10(MC.posToGain(p));
    return (d > 0.05 ? '+' : '') + d.toFixed(1);
  };
  MC.fmtPan = (v) => (Math.abs(v) < 0.015 ? '居中' : (v < 0 ? '左 ' : '右 ') + Math.round(Math.abs(v) * 100));
  MC.fmtPct = (v) => Math.round(v * 100) + '%';

  /* ---------------------------------------------------------
     颜色
     --------------------------------------------------------- */
  MC.TRACK_COLORS = ['#ff6b6b', '#ff9f43', '#ffd166', '#9be564', '#2ed8a3', '#35d0e6',
    '#5aa8ff', '#8f8cff', '#c28bff', '#ff8fd0', '#f78c6b', '#a8b5c8'];

  function rgb(hex) {
    if (hex[0] !== '#') {
      // 兼容 rgb(r,g,b) 格式（mix 的输出可能再次作为输入）
      const m = /rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/.exec(hex);
      return m ? [+m[1], +m[2], +m[3]] : [0, 0, 0];
    }
    const n = parseInt(hex.slice(1), 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  }
  MC.rgba = function (hex, a) {
    const c = rgb(hex);
    return 'rgba(' + c[0] + ',' + c[1] + ',' + c[2] + ',' + a + ')';
  };
  /** 两个 #rrggbb 颜色按比例 t 混合（t=0 → a，t=1 → b） */
  MC.mix = function (a, b, t) {
    const x = rgb(a), y = rgb(b);
    return 'rgb(' + Math.round(x[0] + (y[0] - x[0]) * t) + ',' + Math.round(x[1] + (y[1] - x[1]) * t) + ',' +
      Math.round(x[2] + (y[2] - x[2]) * t) + ')';
  };

  /* ---------------------------------------------------------
     文件
     --------------------------------------------------------- */
  MC.download = function (name, data, mime) {
    const blob = data instanceof Blob ? data : new Blob([data], { type: mime || 'application/octet-stream' });
    const url = URL.createObjectURL(blob);
    const a = MC.h('a', { href: url, download: name });
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 4000);
  };
  MC.pickFile = function (accept) {
    return new Promise((resolve) => {
      const inp = MC.h('input', { type: 'file', accept });
      inp.addEventListener('change', () => resolve(inp.files[0] || null));
      inp.click();
    });
  };
  MC.safeFileName = (s) => String(s || '未命名').replace(/[<>:"/|?*]/g, '_').trim() || '未命名';

  /* ---------------------------------------------------------
     本地偏好设置（主题、面板开合等）
     --------------------------------------------------------- */
  const PREF_KEY = 'mc3.prefs';
  let prefs = {};
  try { prefs = JSON.parse(localStorage.getItem(PREF_KEY) || '{}') || {}; } catch (e) { prefs = {}; }
  MC.prefs = {
    get: (k, d) => (k in prefs ? prefs[k] : d),
    set(k, v) {
      prefs[k] = v;
      try { localStorage.setItem(PREF_KEY, JSON.stringify(prefs)); } catch (e) { /* 存储不可用时忽略 */ }
    },
  };

  /* ---------------------------------------------------------
     画布用主题色表（DOM 部分的颜色在 css/base.css 中）
     --------------------------------------------------------- */
  const THEMES = {
    dark: {
      rowW: '#1c2027', rowB: '#171a20', rowOut: '#111317', rowRoot: 'rgba(110,139,255,0.13)',
      lineRow: 'rgba(255,255,255,0.035)', lineOct: 'rgba(255,255,255,0.13)',
      bar: 'rgba(255,255,255,0.26)', beat: 'rgba(255,255,255,0.11)', sub: 'rgba(255,255,255,0.05)',
      altBar: 'rgba(255,255,255,0.022)',
      shade: 'rgba(6,7,10,0.5)', ghost: 'rgba(170,180,200,0.2)',
      sel: '#ffffff', selMix: '#ffffff', selAmt: 0.45,
      noteBase: '#20242c', noteText: 'rgba(0,0,0,0.72)', noteMuted: '#4a505c', noteMutedText: 'rgba(255,255,255,0.4)',
      marquee: 'rgba(110,139,255,0.16)', marqueeLine: '#93a8ff',
      velBg: '#15181d',
      rulerBg: '#1a1e25', rulerTick: 'rgba(255,255,255,0.32)', rulerTickDim: 'rgba(255,255,255,0.14)',
      text: '#a4acbb', textDim: '#6c7586',
      loop: '#3ddc97', loopOff: 'rgba(255,255,255,0.2)', loopFill: 'rgba(61,220,151,0.07)', loopStrip: 'rgba(0,0,0,0.25)',
      keyW: '#e8ebf0', keyWHover: '#ccd4e6', keyLine: '#a9b0bd', keyB: '#20232a', keyBHover: '#3c4354',
      keyOn: '#6e8bff', keyOnB: '#5571e6', keyText: '#2b3140', keyTextDim: '#8a92a2',
      keyDrumBg: '#1a1e25', keyHover: 'rgba(255,255,255,0.07)', keyEdge: '#0d0f13',
      arrBg: '#14171c', laneSel: 'rgba(110,139,255,0.065)', lineLane: 'rgba(255,255,255,0.06)',
      clipText: 'rgba(0,0,0,0.8)', clipDim: '#69707e',
      accent: '#6e8bff', rec: '#ff4d5e',
    },
    light: {
      rowW: '#ffffff', rowB: '#eff2f6', rowOut: '#dfe4eb', rowRoot: 'rgba(70,98,230,0.1)',
      lineRow: 'rgba(20,30,60,0.05)', lineOct: 'rgba(20,30,60,0.2)',
      bar: 'rgba(20,30,60,0.36)', beat: 'rgba(20,30,60,0.16)', sub: 'rgba(20,30,60,0.07)',
      altBar: 'rgba(20,30,60,0.025)',
      shade: 'rgba(110,120,140,0.26)', ghost: 'rgba(60,70,95,0.2)',
      sel: '#10131a', selMix: '#000000', selAmt: 0.25,
      noteBase: '#ffffff', noteText: 'rgba(0,0,0,0.72)', noteMuted: '#b5bcc8', noteMutedText: 'rgba(0,0,0,0.4)',
      marquee: 'rgba(70,98,230,0.14)', marqueeLine: '#4662e6',
      velBg: '#f3f5f8',
      rulerBg: '#e8ecf1', rulerTick: 'rgba(20,30,60,0.42)', rulerTickDim: 'rgba(20,30,60,0.18)',
      text: '#4d5669', textDim: '#8791a3',
      loop: '#16a865', loopOff: 'rgba(20,30,60,0.22)', loopFill: 'rgba(22,168,101,0.08)', loopStrip: 'rgba(20,30,60,0.06)',
      keyW: '#ffffff', keyWHover: '#dde4f6', keyLine: '#b4bbc8', keyB: '#2a2e38', keyBHover: '#4a5163',
      keyOn: '#4662e6', keyOnB: '#3350d6', keyText: '#2b3140', keyTextDim: '#8a92a2',
      keyDrumBg: '#e8ecf1', keyHover: 'rgba(20,30,60,0.07)', keyEdge: '#c6cdd8',
      arrBg: '#f3f5f8', laneSel: 'rgba(70,98,230,0.07)', lineLane: 'rgba(20,30,60,0.09)',
      clipText: 'rgba(0,0,0,0.8)', clipDim: '#9aa2b0',
      accent: '#4662e6', rec: '#e0364a',
    },
  };

  const startTheme = document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';
  MC.theme = {
    name: startTheme,
    c: THEMES[startTheme],
    font: '"Segoe UI", "Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", sans-serif',
    set(name) {
      this.name = name === 'light' ? 'light' : 'dark';
      this.c = THEMES[this.name];
      document.documentElement.dataset.theme = this.name;
      MC.prefs.set('theme', this.name);
      MC.bus.emit('theme');
    },
  };
})();

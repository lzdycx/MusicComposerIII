/* ============================================================
   Music Composer III — timbres.js
   本机安装的采样音色库（内置可再分发音色库 + 用户导入的音色）。

   · 主机提供：GET /api/timbres?full=1（目录）、GET /api/timbres/{id}（采样明细）、
     GET /timbres/<file>（32 kHz MP3 采样，可被 decodeAudioData 解码）
   · 未连接主机时退回 15 个内置合成音色（instruments.js），界面不报错
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC;
  const $ = (s) => document.querySelector(s);

  /** 音色库前缀 → 中文分组名 */
  const BANK_TITLES = {
    gm: 'General MIDI（FluidR3）',
    natural: '实录（VSCO 2 / VCSL）',
    nat: '实录（VSCO 2 / VCSL）',
    vcsl: '实录（VCSL）',
    electronic: '电子扩展（mc2）',
    mc2: '电子扩展（mc2）',
    techno: 'Techno（DSP）',
    tec: 'Techno（DSP）',
    ms20: 'Korg MS-20（DSP）',
    tx81z: 'Yamaha TX81Z（FM）',
    phonk: 'Phonk（DSP）',
    phk: 'Phonk（DSP）',
    funk: 'Funk（实录 + DSP）',
    fnk: 'Funk（实录 + DSP）',
    drums: '鼓与打击（实录）',
    user: '我的音色（导入）',
  };

  const CAT_ICON = [
    [/底鼓|kick/i, 'drum'], [/军鼓|snare/i, 'drum'], [/镲|hat|cymbal/i, 'drum'], [/通鼓|tom|打击|perc/i, 'drum'],
    [/鼓|drum/i, 'drum'], [/贝斯|bass/i, 'wave'], [/弦乐|string|提琴/i, 'waves'], [/铜管|brass|萨克斯|sax|簧|管/i, 'wind'],
    [/笛|flute|吹/i, 'wind'], [/吉他|guitar|拨弦|纠弦|竖琴/i, 'guitar'], [/钢片|钟|bell|槌|琴/i, 'note'],
    [/风琴|organ|簧键/i, 'piano'], [/铺底|pad|纹理|氛围|环境/i, 'waves'], [/主音|lead|合成|synth/i, 'saw'],
    [/人声|vocal|合唱|choir/i, 'mic'], [/钢琴|piano|键盘|keys/i, 'piano'], [/音效|fx|拟音/i, 'wand'],
  ];

  function iconFor(cat, isDrum) {
    for (const [re, ic] of CAT_ICON) if (re.test(cat || '')) return ic;
    return isDrum ? 'drum' : 'note';
  }

  /** 默认混响发送：按类别给一个合理值 */
  function reverbFor(cat, isDrum) {
    if (isDrum) return 0.08;
    if (/弦乐|string|pad|铺底|纹理|氛围|环境|choir|合唱/i.test(cat || '')) return 0.36;
    if (/贝斯|bass|底鼓|kick/i.test(cat || '')) return 0.03;
    if (/主音|lead|笛|flute/i.test(cat || '')) return 0.24;
    if (/钢琴|piano|吉他|guitar|拨弦/i.test(cat || '')) return 0.2;
    return 0.16;
  }

  const T = (MC.timbres = {
    installed: false,
    version: '',
    sampleFormat: '',
    banks: [],          // [{id,title,count}]
    list: [],           // 目录条目
    byId: new Map(),    // id → 条目
    detailCache: new Map(),
    ready: null,
  });

  /** 目录条目 → 与内置音色同构的对象（供 MC.INST / 界面 / 混音台使用） */
  function toInst(t) {
    const bank = t.bank || '';
    return {
      id: t.id,
      name: t.name,
      cat: 'bank:' + bank,
      bank,
      bankTitle: BANK_TITLES[bank] || bank,
      icon: iconFor(t.category, t.is_drum),
      rev: reverbFor(t.category, t.is_drum),
      gm: 0,
      drums: !!t.is_drum,
      drum: t.drum || null,
      sampled: true,
      envelope: t.envelope || 'decay',
      range: t.range || [0, 127],
      zones: t.zones || 0,
      category: t.category,
      genres: t.genres || [],
      tags: t.tags || [],
      description: t.description || '',
      // 音高覆盖图谱（主机算好）：kind = one_shot / single / sparse / full / kit / synth，note 给人看
      pitchMap: t.pitch_map || null,
      user: !!t.user,
    };
  }

  /** 注册进 MC.INST / MC.INSTRUMENTS（原位追加，内置合成音色保留在最前） */
  function register(list) {
    for (const t of list) {
      if (!t || !t.id || MC.INST[t.id]) continue;
      const inst = toInst(t);
      MC.INSTRUMENTS.push(inst);
      MC.INST[inst.id] = inst;
      T.byId.set(inst.id, inst);
      T.list.push(inst);
    }
    rebuildBanks();
  }

  /** 把之前登记的采样音色全部摘掉（重新加载 / 删除导入音色后重建列表） */
  function unregisterAll() {
    for (const inst of T.list) {
      delete MC.INST[inst.id];
    }
    const sampled = new Set(T.list.map((i) => i.id));
    MC.INSTRUMENTS = MC.INSTRUMENTS.filter((i) => !sampled.has(i.id));
    T.byId.clear();
    T.list = [];
  }

  function rebuildBanks() {
    // 音色库分组（保持出现顺序，按数量排序）
    const counts = new Map();
    for (const inst of T.list) counts.set(inst.bank, (counts.get(inst.bank) || 0) + 1);
    T.banks = Array.from(counts, ([id, count]) => ({ id, title: BANK_TITLES[id] || id, count })).sort((a, b) => b.count - a.count);
    MC.INST_CATS = (MC.INST_CATS || []).filter((c) => !c.id.startsWith('bank:'));
    for (const b of T.banks) MC.INST_CATS.push({ id: 'bank:' + b.id, name: b.title });
  }

  /** 拉取目录；失败时保持内置音色 */
  T.load = async function () {
    if (T.ready) return T.ready;
    T.ready = (async () => {
      try {
        const res = await fetch('/api/timbres?full=1', { headers: { accept: 'application/json' } });
        if (!res.ok) throw new Error('HTTP ' + res.status);
        const data = await res.json();
        if (!data || !data.installed) {
          T.installed = false;
          return false;
        }
        T.installed = true;
        T.version = data.version || '';
        T.sampleFormat = data.sample_format || '';
        T.userRoot = data.user_root || '';
        register(data.instruments || []);
        updateFoot();
        MC.bus.emit('timbres', { count: T.list.length, banks: T.banks });
        return true;
      } catch (e) {
        T.installed = false;
        return false;
      }
    })();
    return T.ready;
  };

  /** 重新拉取目录（导入 / 删除音色后）：已登记的采样音色先摘掉再按新目录重建 */
  T.reload = async function () {
    if (!T.installed) return T.load();
    try {
      const res = await fetch('/api/timbres?full=1', { headers: { accept: 'application/json' }, cache: 'no-store' });
      if (!res.ok) throw new Error('HTTP ' + res.status);
      const data = await res.json();
      if (!data || !data.installed) return false;
      unregisterAll();
      T.detailCache.clear();
      T.userRoot = data.user_root || '';
      register(data.instruments || []);
      updateFoot();
      MC.bus.emit('timbres', { count: T.list.length, banks: T.banks, reloaded: true });
      if (MC.panels && MC.panels.refresh) MC.panels.refresh();
      // 当前工程用到的音色预取一次（换过音色后第一次播放不等待解码）
      for (const tr of MC.store.project.tracks) {
        if (MC.INST[tr.inst] && MC.INST[tr.inst].sampled) T.warm(tr.inst, 60);
      }
      return true;
    } catch (e) {
      return false;
    }
  };

  /** 导入音色：选文件夹 → 选导入方式 → 主机扫描 / 复制 / 热加载 → 重建列表 */
  T.import = async function () {
    if (!MC.agent || !MC.agent.online) { (MC.ui || window.MC.ui).toast('导入音色需要连接本地主机', 'error'); return; }
    const ui = MC.ui;
    let folder;
    try {
      const r = await MC.agent.api('/api/dialog/folder', { method: 'POST', body: { title: '选择装有 MP3 / WAV 的文件夹' }, timeout: 120000 });
      if (!r || !r.path) return;
      folder = r.path;
    } catch (e) { ui.toast('无法打开文件夹选择框：' + e.message, 'error'); return; }
    // 导入方式：自动识别（推荐）/ 全部按打击乐 / 全部按有音高并指定根音
    const modeSel = h('select', { class: 'sel' },
      h('option', { value: 'auto', text: '自动识别（文件名带音名 C4 / A#2 时合成多采样；否则检测根音，检测不到按打击乐）' }),
      h('option', { value: 'drum', text: '全部按打击乐导入（无音高：所有琴键同一声音）' }),
      h('option', { value: 'pitch', text: '全部按有音高导入，根音由下面指定' }));
    const rootSel = h('select', { class: 'sel', disabled: true });
    for (let p = 24; p <= 84; p++) rootSel.appendChild(h('option', { value: String(p), selected: p === 60, text: MC.noteName(p) + '（' + p + '）' }));
    modeSel.addEventListener('change', () => { rootSel.disabled = modeSel.value !== 'pitch'; });
    const nameInput = h('input', { type: 'text', placeholder: '单个文件 / 多采样时作为音色名（可留空）', maxlength: 40 });
    const body = h('div', { class: 'import-timbres' },
      h('p', { class: 'modal-text', text: '文件夹：' + folder }),
      h('label', { class: 'field' }, h('span', { class: 'field-lbl', text: '导入方式' }), modeSel),
      h('label', { class: 'field' }, h('span', { class: 'field-lbl', text: '根音' }), rootSel),
      h('label', { class: 'field' }, h('span', { class: 'field-lbl', text: '音色名' }), nameInput),
      h('p', { class: 'modal-text dim', text: '支持 MP3 / WAV。采样会复制到资料库 ' + (T.userRoot ? T.userRoot + '\\user' : 'timbres\\user') + '，导入后素材库「我的音色」分组立即可用，Agent 也能选到它。' }));
    const doImport = async () => {
      const req = { path: folder };
      if (modeSel.value === 'drum') req.is_drum = true;
      if (modeSel.value === 'pitch') { req.is_drum = false; req.root = Number(rootSel.value); }
      const nm = nameInput.value.trim();
      if (nm) req.name = nm;
      try {
        const r = await MC.agent.api('/api/timbres/import', { method: 'POST', body: req, timeout: 300000 });
        await T.reload();
        const list = (r && r.imported) || [];
        ui.toast(list.length === 1 ? '已导入音色：' + list[0].name : '已导入 ' + list.length + ' 个音色', 'ok', 3200);
      } catch (e) {
        ui.toast('导入失败：' + e.message, 'error', 6000);
      }
      return true;
    };
    ui.modal({ title: '导入音色', body, width: 560, buttons: [{ label: '取消' }, { label: '导入', kind: 'primary', action: doImport }] });
  };

  /** 删除一条导入的音色（采样文件一起删） */
  T.remove = async function (id) {
    const ui = MC.ui;
    const inst = MC.INST[id];
    const ok = await ui.confirm('删除音色', '确定删除「' + (inst ? inst.name : id) + '」？采样文件会一起删除，用到它的轨道会退回大钢琴。', '删除', true);
    if (!ok) return;
    try {
      await MC.agent.api('/api/timbres/' + encodeURIComponent(id), { method: 'DELETE', timeout: 30000 });
      await T.reload();
      let affected = 0;
      for (const tr of MC.store.project.tracks) if (tr.inst === id) { tr.inst = 'piano'; affected++; }
      if (affected) MC.store.commit('删除音色');
      ui.toast('已删除音色' + (affected ? '，' + affected + ' 条轨道改用大钢琴' : ''), 'ok');
    } catch (e) {
      ui.toast('删除失败：' + e.message, 'error');
    }
  };

  /** 音高图谱的角标文字（素材库 / 属性面板用）；全程覆盖的音色不提示 */
  function pitchBadge(pm) {
    if (!pm || !pm.warn) return '';
    return pm.label || '';
  }
  T.pitchBadge = pitchBadge;
  function h(tag, props) { return MC.h.apply(null, arguments); }

  function updateFoot() {
    const foot = $('#browserFoot');
    if (!foot || !T.installed) return;
    foot.dataset.timbres = '1';
  }

  /** 单个音色的采样明细（惰性加载 + 缓存） */
  T.detail = function (id) {
    if (T.detailCache.has(id)) return T.detailCache.get(id);
    const p = fetch('/api/timbres/' + encodeURIComponent(id), { headers: { accept: 'application/json' } })
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null);
    T.detailCache.set(id, p);
    return p;
  };

  /** 「最近音高采样」：鼓固定按 60 就近；等距取较低音高；跳过近静音采样 */
  T.pickZone = function (zones, isDrum, pitch) {
    const usable = (zones || []).filter((z) => (z.peak == null || z.peak > 0.0001));
    if (!usable.length) return null;
    const target = isDrum ? 60 : pitch;
    let best = usable[0];
    let bestKey = Infinity;
    for (const z of usable) {
      const d = Math.abs(z.pitch - target);
      const key = d * 1000 + z.pitch; // 等距时取较低音高
      if (key < bestKey) { bestKey = key; best = z; }
    }
    return best;
  };

  /** 试听 / 预取用：确保某音色的采样已解码 */
  T.warm = function (id, pitch) {
    const inst = MC.INST[id];
    if (!inst || !inst.sampled) return Promise.resolve(null);
    return T.detail(id).then((d) => {
      if (!d || !d.samples) return null;
      const zone = T.pickZone(d.samples, inst.drums, pitch == null ? 60 : pitch);
      if (!zone) return null;
      return MC.sampler.load(zone.url);
    });
  };

  /** 界面：按分组列出（搜索时平铺） */
  T.groups = function (query) {
    const q = (query || '').trim().toLowerCase();
    const src = q
      ? MC.INSTRUMENTS.filter((i) => i.sampled && (i.name.toLowerCase().includes(q) || i.id.includes(q) || (i.category || '').toLowerCase().includes(q) || (i.tags || []).join(' ').includes(q)))
      : MC.INSTRUMENTS.filter((i) => i.sampled);
    if (q) return [{ id: 'search', name: '搜索结果（' + src.length + '）', items: src }];
    const out = [];
    for (const b of T.banks) {
      const items = src.filter((i) => i.bank === b.id);
      if (items.length) out.push({ id: b.id, name: b.title + '（' + items.length + '）', items });
    }
    return out;
  };

  /** 启动：等目录就绪后通知界面刷新轨道列表 / 素材库 */
  T.boot = function () {
    T.load().then((ok) => {
      if (!ok) return;
      MC.bus.emit('project', { transient: true });
      if (MC.panels && MC.panels.refresh) MC.panels.refresh();
      // 预取当前工程用到的音色（只解码最常用的那个采样）
      for (const tr of MC.store.project.tracks) {
        if (MC.INST[tr.inst] && MC.INST[tr.inst].sampled) T.warm(tr.inst, 60);
      }
    });
  };
})();

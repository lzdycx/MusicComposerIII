/* ============================================================
   Music Composer III — agent.js
   编曲 Agent 面板与本地 Rust 主机的连接层（MC.agent）。
   ------------------------------------------------------------
   · 主机：music-composer-iii.exe serve（默认 http://127.0.0.1:4317；file:// 打开时自动探测）
   · 三种模式：compose 独立作曲 / polish 辅助润色 / edit_track 指定音轨编辑
   · 结果先预览（变更集），「接受」才以一步撤销写入 MC.store；「拒绝」通知主机回滚版本指针
   · 工程同步：每次提交后把当前工程快照同步到主机（PUT /api/project），Agent 以此为基线
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, S = MC.store, bus = MC.bus, ui = MC.ui, h = MC.h;
  const $ = (s) => document.querySelector(s);
  const PROJECT_KEY = 'mc3.agent.projectId';
  const DEFAULT_HOSTS = ['http://127.0.0.1:4317', 'http://127.0.0.1:4318', 'http://127.0.0.1:8765'];

  /* 与 Rust 侧 palette.rs 一致的风格表（主机离线时的回退；在线时以 /api/status 为准） */
  const FALLBACK_STYLES = [
    ['pop', '流行'], ['ballad', '抒情叙事曲'], ['rock', '摇滚'], ['metal', '金属 / 重型'], ['jazz', '爵士'], ['rnb', 'R&B / 灵魂'],
    ['hiphop', 'Hip-Hop / 节拍'], ['trap', 'Trap'], ['edm', '电子舞曲'], ['house', 'House / 浩室'], ['dnb', 'Drum & Bass'],
    ['ambient', '氛围'], ['folk', '民谣'], ['country', '乡村'], ['latin', '拉丁'], ['salsa', '萨尔萨'], ['blues', '蓝调'],
    ['funk', '放克'], ['reggae', '雷鬼'], ['orchestral', '管弦 / 影视'], ['epic', '史诗'], ['game', '游戏 / 芯片'],
    ['chiptune', '8-bit'], ['classical', '古典 / 室内乐'], ['lullaby', '摇篮曲 / 音乐盒'], ['gufeng', '国风'], ['lofi', 'Lo-Fi 学习节拍'],
  ];
  const FALLBACK_PRESETS = [['warm', '温暖'], ['fuller', '丰满'], ['groove', '律动'], ['smooth', '柔顺'], ['cinematic', '影视感']];
  const FALLBACK_OPS = [
    ['humanize', '人性化'], ['quantize', '量化'], ['legato', '连奏'], ['staccato', '断奏'], ['transpose', '移调'], ['octave_double', '八度叠加'],
    ['thicken', '加厚'], ['harmonize', '配和声'], ['add_drums', '加鼓'], ['add_bass', '加低音'], ['add_pad', '加铺底'], ['add_arp', '加琶音'],
    ['add_counter', '加对位'], ['add_chords', '加和弦伴奏'], ['vary_dynamics', '段落动态'], ['extend_ending', '延长收束'], ['thin', '稀疏化'],
    ['swing', '摇摆'], ['mix_balance', '声部平衡'], ['densify', '加密'], ['velocity', '力度'], ['arpeggiate', '分解'], ['chordify', '合拢'],
    ['regenerate', '按角色重生成'], ['to_bass', '改写为低音'], ['to_melody', '改写为旋律'], ['fix_ranges', '夹回音域'],
  ];
  const QUICK_TRACK_CHIPS = ['人性化', '量化', '连奏', '断奏', '升八度', '降八度', '加厚三度', '更密', '更稀疏', '更轻', '更重', '加混响', '分解琶音', '柱式和弦', '改写为低音线', '换一段旋律'];

  const A = (MC.agent = {
    base: '',
    online: false,
    status: null,
    projectId: null,
    mode: MC.prefs.get('agentMode', 'compose'),
    useLlm: MC.prefs.get('agentUseLlm', true),
    replace: true,
    preset: '',
    ops: new Set(['humanize', 'vary_dynamics']),
    trackIds: new Set(),
    job: null,
    pending: null,
    polling: null,
    log: [],
    styleList: FALLBACK_STYLES,
    presetList: FALLBACK_PRESETS,
    opList: FALLBACK_OPS,
    hostCandidates: [],
  });

  /* ---------------------------------------------------------
     工具
     --------------------------------------------------------- */
  function sameOriginBase() {
    if (location.protocol === 'http:' || location.protocol === 'https:') return location.origin;
    return null;
  }

  async function api(path, opts) {
    opts = opts || {};
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), opts.timeout || 30000);
    try {
      const res = await fetch(A.base + path, {
        method: opts.method || 'GET',
        headers: Object.assign({ 'content-type': 'application/json' }, opts.headers || {}),
        body: opts.body === undefined ? undefined : typeof opts.body === 'string' ? opts.body : JSON.stringify(opts.body),
        signal: ctrl.signal,
      });
      const text = await res.text();
      let json = null;
      try { json = JSON.parse(text); } catch (e) { /* 非 JSON */ }
      if (!res.ok) {
        const err = json && json.error ? json.error : { code: 'HTTP_' + res.status, message: text.slice(0, 200) };
        throw new Error(err.code ? err.code + '：' + err.message : err.message);
      }
      return json;
    } finally {
      clearTimeout(timer);
    }
  }
  A.api = api;
  A.tool = (name, params) => api('/api/tools/' + name, { method: 'POST', body: params || {} });

  function el(id) { return document.getElementById(id); }
  function countNotes(track) {
    let n = 0;
    for (const c of track.clips || []) n += (c.notes || []).length;
    return n;
  }

  /* ---------------------------------------------------------
     连接
     --------------------------------------------------------- */
  A.connect = async function () {
    const hosts = [];
    const so = sameOriginBase();
    if (so) hosts.push(so);
    const pref = MC.prefs.get('agentHost');
    if (pref) hosts.push(pref);
    for (const d of DEFAULT_HOSTS) if (!hosts.includes(d)) hosts.push(d);
    A.hostCandidates = hosts;
    for (const base of hosts) {
      try {
        const health = await probe(base + '/health');
        if (health && health.ok) { A.base = base; break; }
      } catch (e) { /* 下一个 */ }
    }
    if (!A.base) {
      offline('未连接主机。先运行 music-composer-iii.exe serve（默认 127.0.0.1:4317），再刷新本页即可使用 Agent。');
      return;
    }
    MC.prefs.set('agentHost', A.base);
    try {
      const st = await api('/api/status');
      A.status = st;
      A.online = true;
      setDot('on');
      if (st.compose_styles && st.compose_styles.length) A.styleList = st.compose_styles.map((s) => [s.id, s.title]);
      if (st.polish_presets && st.polish_presets.length) A.presetList = st.polish_presets.map((p) => [p.id, p.name]);
      if (st.polish_ops && st.polish_ops.length) A.opList = st.polish_ops.map((p) => [p.id, p.name]);
      updateLlmHint();
      el('agentFoot').textContent = '';
      el('agentFoot').append(
        h('span', { class: 'dot on' }),
        h('span', { text: A.base.replace('http://', '') + ' · v' + st.version }),
        h('a', { text: '设置', onclick: () => A.settingsDialog() }),
      );
      el('agentRun').disabled = false;
      // 模型档案单独加载：不挡住主机地址 / 按钮的就绪
      try { A.llm = await api('/api/llm'); } catch (e2) { A.llm = null; }
      updateModelChip();
      await syncOrLoad();
    } catch (e) {
      offline('主机响应异常：' + e.message + '。请重启 music-composer-iii.exe serve 后刷新。');
    }
  };

  function offline(msg) {
    A.online = false;
    A.base = '';
    setDot('err');
    el('agentFoot').textContent = msg;
    el('agentRun').disabled = true;
    const box = el('agentUseLlm');
    if (box) { box.disabled = true; box.checked = false; }
    if (el('agentLlmHint')) el('agentLlmHint').textContent = '';
  }

  // 健康探测（任意地址）
  async function probe(url) {
    const ctrl = new AbortController();
    const t = setTimeout(() => ctrl.abort(), 1500);
    try {
      const r = await fetch(url, { signal: ctrl.signal });
      return await r.json();
    } finally { clearTimeout(t); }
  }

  function setDot(state) {
    const d = el('agentDot');
    if (!d) return;
    d.className = 'agent-dot' + (state ? ' ' + state : '');
    d.dataset.tip = state === 'on' ? '主机已连接' : state === 'busy' ? '任务进行中' : '未连接主机';
  }

  function updateLlmHint() {
    const llm = A.status && A.status.llm;
    const box = el('agentUseLlm');
    if (!box) return;
    const configured = !!(llm && llm.configured);
    box.checked = A.useLlm && configured;
    box.disabled = !configured;
    const label = [llm && llm.provider, llm && llm.model].filter(Boolean).join(' · ');
    el('agentLlmHint').textContent = configured ? '模型：' + (label || llm.model || '') : (A.online ? '未配置大模型 → 使用本地引擎' : '');
    el('agentLlmHint').dataset.tip = configured ? '由所选 provider 驱动（与 DSH 同一份模型清单）；关闭则只用本地作曲 / 润色引擎' : '在「设置」里选择 DSH 里的 provider / 模型（会自动复用 DSH 已保存的 Key）';
  }

  /* ---------------------------------------------------------
     模型档案：面板上的切换按钮（就近切换，不必开设置）
     --------------------------------------------------------- */
  function activeProfile() {
    const llm = A.llm;
    if (!llm) return null;
    return (llm.profiles || []).find((p) => p.id === llm.active) || null;
  }

  function modelLabel() {
    const p = activeProfile();
    if (p) return p.name;
    const cur = A.llm && A.llm.current;
    if (cur && cur.model) return cur.model;
    return '本地引擎';
  }

  function updateModelChip() {
    const chip = el('agentModelChip');
    const name = el('agentModelName');
    if (!chip || !name) return;
    const p = activeProfile();
    name.textContent = modelLabel() + (A.llm && A.llm.reasoning_effort ? ' · 思考 ' + A.llm.reasoning_effort : '');
    chip.classList.toggle('on', !!(A.llm && A.llm.configured));
    chip.dataset.tip = (p ? '当前模型：' + p.name + '（' + (p.api || '') + '）' : (A.llm && A.llm.configured ? '当前模型：' + modelLabel() : '未配置大模型，正在用本地引擎')) + (A.llm && A.llm.reasoning_effort ? ' · 思考强度 ' + A.llm.reasoning_effort : '');
  }

  A.reloadLlm = async function () {
    try { A.llm = await api('/api/llm'); } catch (e) { A.llm = null; }
    updateModelChip();
    if (A.llm && A.status) {
      A.status.llm = Object.assign({}, A.status.llm, {
        configured: A.llm.configured,
        provider: A.llm.current.provider,
        model: A.llm.current.model,
        api: A.llm.current.api,
      });
      updateLlmHint();
    }
    return A.llm;
  };

  A.switchProfile = async function (id) {
    try {
      const r = await api('/api/llm/active', { method: 'POST', body: { profile_id: id } });
      A.llm = r;
      updateModelChip();
      await A.reloadLlm();
      const p = activeProfile();
      ui.toast('已切换到 ' + (p ? p.name : id), 'ok');
    } catch (e) { ui.toast('切换失败：' + e.message, 'error'); }
  };

  function modelMenu() {
    const chip = el('agentModelChip');
    const llm = A.llm || { profiles: [] };
    const items = [];
    if (!A.online) {
      items.push({ label: '主机未连接', disabled: true });
    } else if (!llm.profiles.length) {
      items.push({ label: '还没有模型档案', disabled: true });
      items.push({ sep: true });
      items.push({ label: '打开模型设置…', icon: 'sliders', action: () => A.settingsDialog() });
    } else {
      items.push({ title: '模型档案（点击切换）' });
      for (const p of llm.profiles) {
        items.push({
          label: p.name,
          dot: true,
          checked: p.id === llm.active,
          action: () => A.switchProfile(p.id),
        });
      }
      items.push({ sep: true });
      items.push({ sep: true });
      items.push({ label: '从 DSH 导入推荐档案', icon: 'download', action: async () => {
        try { A.llm = await api('/api/llm/import-dsh', { method: 'POST' }); updateModelChip(); ui.toast('已导入推荐档案', 'ok'); } catch (e) { ui.toast('导入失败：' + e.message, 'error'); }
      } });
      items.push({ label: '模型设置…', icon: 'sliders', action: () => A.settingsDialog() });
      // 思考强度：一键切换（按接口协议映射；网关不认该字段时主机会自动去掉重试）
      items.push({ sep: true });
      items.push({ title: '思考强度' });
      for (const [v, label] of EFFORT_LABELS) {
        items.push({ label, checked: (llm.reasoning_effort || '') === v, action: () => A.setEffort(v) });
      }
    }
    const r = chip.getBoundingClientRect();
    ui.menu(items, r.right - 240, r.bottom + 4, chip);
  }

  const EFFORT_LABELS = [['', '默认（由模型决定）'], ['none', '关闭思考'], ['low', '低 · 快'], ['medium', '中'], ['high', '高 · 深度思考']];
  A.setEffort = async function (v) {
    try {
      await api('/api/settings', { method: 'PUT', body: { llm: { reasoning_effort: v } } });
      await A.reloadLlm();
      ui.toast(v ? '思考强度：' + v : '思考强度：由模型决定', 'ok', 1800);
    } catch (e) { ui.toast('设置失败：' + e.message, 'error'); }
  };

  /* ---------------------------------------------------------
     面板初始化
     --------------------------------------------------------- */
  A.init = function () {
    if (!el('agent')) return;
    A.mode = 'assistant';
    if (el('agentRunLabel')) el('agentRunLabel').textContent = '发送';
    // 运行 / 取消 / 接受 / 拒绝 / 设置
    el('agentRun').addEventListener('click', () => A.run());
    el('agentCancel').addEventListener('click', () => A.cancel());
    el('agentAccept').addEventListener('click', () => A.accept());
    el('agentReject').addEventListener('click', () => A.reject());
    if (el('agentExport')) el('agentExport').addEventListener('click', () => { if (MC.app && MC.app.exportDialog) MC.app.exportDialog(); });
    el('agentSettings').addEventListener('click', () => A.settingsDialog());
    if (el('agentReset')) el('agentReset').addEventListener('click', () => A.resetContext());
    if (el('agentWs')) el('agentWs').addEventListener('click', async () => {
      if (!A.online) { ui.toast('未连接本地主机', 'warn'); return; }
      try {
        const picked = await A.pickFolder('选择这个工程的工作区');
        if (!picked) return;
        const finalWs = await A.prepareWorkspace(picked);
        A.workspace = finalWs;
        if (A.projectId) A.setWorkspaceFor(A.projectId, finalWs);
        A.renderWorkspace();
        await A.syncProject();
        ui.toast('工作区已设为 ' + finalWs + '（工程文件会保存到那里）', 'ok', 2600);
      } catch (e) {
        ui.toast('设置工作区失败：' + e.message, 'error');
      }
    });
    if (el('agentModelChip')) el('agentModelChip').addEventListener('click', modelMenu);
    const brief = el('agentBrief');
    if (brief) {
      brief.addEventListener('keydown', (e) => {
        if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); A.run(); }
      });
    }
    // 工程变化：同步到主机
    const sync = MC.debounce(() => A.syncProject(), 1200);
    bus.on('project', (arg) => {
      if (A.applying) return;
      // 实时预览（live）只是把主机的乐谱贴到界面，不能再回写主机，否则会在任务跑动中
      // 反复生成「编辑器快照」版本，甚至把 agent 刚写入的版本覆盖掉。
      if (!arg || (!arg.transient && !arg.live)) sync();
    });
    A.projectId = localStorage.getItem(PROJECT_KEY) || null;
    A.renderWorkspace();
    // 主机连接（稍等界面完成首帧）
    setTimeout(() => A.connect(), 400);
  };

  A.setMode = function () { /* 统一助手：不再区分模式 */ };

  function populateCompose() {
    const style = el('agentStyle');
    if (!style) return;
    style.textContent = '';
    el('agentKey').textContent = '';
    el('agentScale').textContent = '';
    style.append(h('option', { value: '', text: '自动（按描述）' }), ...A.styleList.map(([id, name]) => h('option', { value: id, text: name })));
    const key = el('agentKey');
    key.append(h('option', { value: '', text: '自动' }), ...MC.KEY_NAMES.map((n, i) => h('option', { value: String(i), text: n })));
    const scale = el('agentScale');
    scale.append(h('option', { value: '', text: '自动' }), ...MC.SCALES.map((s) => h('option', { value: s.id, text: s.name })));
  }

  function renderPresets() {
    const box = el('agentPresets');
    if (!box) return;
    box.textContent = '';
    box.append(h('button', { class: 'agent-chip' + (A.preset === '' ? ' on' : ''), type: 'button', text: '自定义', onclick: () => { A.preset = ''; renderPresets(); } }));
    for (const [id, name] of A.presetList) {
      box.append(h('button', { class: 'agent-chip' + (A.preset === id ? ' on' : ''), type: 'button', text: name.split('：')[0], data: { tip: name }, onclick: () => { A.preset = A.preset === id ? '' : id; renderPresets(); } }));
    }
  }

  function renderOps() {
    const box = el('agentOps');
    if (!box) return;
    box.textContent = '';
    for (const [id, name] of A.opList) {
      const input = h('input', { type: 'checkbox' });
      input.checked = A.ops.has(id);
      input.addEventListener('change', () => { if (input.checked) A.ops.add(id); else A.ops.delete(id); if (A.ops.size) A.preset = ''; renderPresets(); });
      box.append(h('label', { class: 'check' }, input, h('span', { text: name.split('：')[0] }), h('span', { class: 'hint', text: (name.split('：')[1] || '').slice(0, 14) })));
    }
  }

  function renderTrackChips() {
    const box = el('agentTracks');
    if (!box) return;
    box.textContent = '';
    const tracks = S.project ? S.project.tracks : [];
    if (!tracks.length) { box.append(h('span', { class: 'agent-hint', text: '工程里还没有轨道' })); return; }
    for (const t of tracks) {
      const on = A.trackIds.has(t.id);
      box.append(h('button', {
        class: 'agent-chip' + (on ? ' on' : ''), type: 'button', style: { '--c': t.color },
        onclick: () => { if (on) A.trackIds.delete(t.id); else A.trackIds.add(t.id); renderTrackChips(); },
      }, h('span', { class: 'sw' }), h('span', { text: t.name })));
    }
  }

  function renderTrackSelect() {
    const sel = el('agentTrack');
    if (!sel) return;
    const cur = sel.value;
    sel.textContent = '';
    for (const t of S.project.tracks) sel.append(h('option', { value: t.id, text: t.name + '（' + MC.instInfo(t.inst).name + '，' + countNotes(t) + ' 音）' }));
    if (S.project.tracks.some((t) => t.id === cur)) sel.value = cur;
    else if (S.activeTrack()) sel.value = S.activeTrack().id;
    // 清掉已删除轨道的选择
    for (const id of Array.from(A.trackIds)) if (!S.track(id)) A.trackIds.delete(id);
  }

  /* ---------------------------------------------------------
     工作区（每个工程可以有自己的目录）
     --------------------------------------------------------- */
  const WS_KEY = 'mc3.workspace.';

  /** 弹出系统「选择文件夹」对话框（Rust 主机实现）；取消返回空串 */
  A.pickFolder = async function (title) {
    const r = await api('/api/dialog/folder', { method: 'POST', body: { title: title || '选择 Agent 工作区' }, timeout: 120000 });
    return (r && r.path) || '';
  };
  /** 校验 / 创建工作区目录，返回规范化后的绝对路径 */
  A.prepareWorkspace = async function (path) {
    const r = await api('/api/workspace/prepare', { method: 'POST', body: { path }, timeout: 15000 });
    return (r && r.path) || path;
  };
  A.workspaceFor = function (id) {
    if (!id) return '';
    try { return localStorage.getItem(WS_KEY + id) || ''; } catch (e) { return ''; }
  };
  A.setWorkspaceFor = function (id, path) {
    if (!id || !path) return;
    try { localStorage.setItem(WS_KEY + id, path); } catch (e) { /* 隐私模式忽略 */ }
  };
  /** 面板上的「工作区」提示；未指定时点击即可选择（旧工程会迁移过去） */
  A.renderWorkspace = function () {
    const box = el('agentWs');
    if (!box) return;
    const open = !(MC.app && MC.app.projectOpen === false);
    const ws = (A.workspace || '').trim();
    box.hidden = !open;
    box.classList.toggle('empty', !ws);
    box.textContent = !ws ? '未指定工作区 · 点击选择（工程文件会存到那里）' : '工作区：' + ws;
    box.title = ws || '点击选择工作区';
  };

  /* ---------------------------------------------------------
     工程同步
     --------------------------------------------------------- */
  /** 从资料库打开一个工程（欢迎页「从资料库打开」用） */
  A.listProjects = async function () {
    const r = await api('/api/projects');
    return (r && r.projects) || [];
  };
  A.openProject = async function (id) {
    const r = await api('/api/project?project_id=' + encodeURIComponent(id));
    if (!r || !r.project) throw new Error('工程内容为空');
    A.projectId = id;
    localStorage.setItem(PROJECT_KEY, id);
    // 工程自带工作区（工程文件就存在那里）；本地没记过时以主机记录为准
    if (r.workspace) {
      A.workspace = r.workspace;
      A.setWorkspaceFor(id, r.workspace);
    } else {
      A.workspace = A.workspaceFor(id);
    }
    A.renderWorkspace();
    S.load(r.project);
    if (MC.app && MC.app.setProjectOpen) MC.app.setProjectOpen(true);
    return r.project;
  };

  A.syncProject = async function () {
    if (!A.online) return;
    // 空状态（还没新建 / 打开工程）时不把空工程推给主机，避免覆盖宿主里的工程
    if (MC.app && MC.app.projectOpen === false) return;
    try {
      const r = await api('/api/project', { method: 'PUT', body: { project_id: A.projectId, project: S.project, workspace: A.workspace || '' }, timeout: 15000 });
      if (r && r.project_id && r.project_id !== A.projectId) {
        A.projectId = r.project_id;
        localStorage.setItem(PROJECT_KEY, A.projectId);
      }
      // 主机返回工程自己的工作区（重开应用 / 换机器时靠它恢复）
      if (r && r.workspace && !A.workspace) {
        A.workspace = r.workspace;
        A.setWorkspaceFor(A.projectId, r.workspace);
        A.renderWorkspace();
      }
      // 新建工程时选的工作区：等主机分配了 project_id 之后记到这个工程名下
      if (A.pendingWorkspace) {
        A.setWorkspaceFor(A.projectId, A.pendingWorkspace);
        A.pendingWorkspace = '';
        A.renderWorkspace();
      }
    } catch (e) { /* 离线时静默 */ }
  };

  async function syncOrLoad() {
    // 空状态：只记住工程 id，不把主机里的工程自动贴进界面（乐谱界面要用户自己新建 / 打开）
    if (MC.app && MC.app.projectOpen === false) {
      A.projectId = localStorage.getItem(PROJECT_KEY) || null;
      return;
    }
    const hasLocal = !!localStorage.getItem('mc3.project');
    if (!hasLocal) {
      // 本机没有工程：取主机最近的项目
      try {
        const r = await api('/api/project' + (A.projectId ? '?project_id=' + encodeURIComponent(A.projectId) : ''));
        if (r && !r.empty && r.project) {
          S.load(r.project);
          A.projectId = r.project_id;
          localStorage.setItem(PROJECT_KEY, A.projectId);
          if (r.workspace) {
            A.workspace = r.workspace;
            A.setWorkspaceFor(A.projectId, r.workspace);
          }
          A.renderWorkspace();
        } else if (r && r.project_id) {
          A.projectId = r.project_id;
        }
      } catch (e) { /* ignore */ }
    } else {
      await A.syncProject();
    }
  }

  /* ---------------------------------------------------------
     运行
     --------------------------------------------------------- */
  /** 统一助手：只有一个输入框，由模型自己选择作曲 / 润色 / 编辑音轨工具 */
  function buildRequest() {
    return {
      mode: 'assistant',
      brief: (el('agentBrief') ? el('agentBrief').value : '').trim(),
      project_id: A.projectId,
      project: S.project,
    };
  }

  /* ---------------------------------------------------------
     会话记录：自动吸底只在「用户本来就在底部」时生效
     （以前每来一条日志 / 每个流式增量都强制滚到底，用户往上翻就弹回去）
     --------------------------------------------------------- */
  const stickBottom = new WeakMap();
  const lastAutoTop = new WeakMap();

  function nearBottom(box) {
    return box.scrollHeight - box.scrollTop - box.clientHeight < 40;
  }
  function bindStick(box) {
    if (!box || stickBottom.has(box)) return;
    stickBottom.set(box, true);
    // 滚轮向上 = 用户要看历史：立刻停止跟随（不再等 scroll 事件，避免和流式追加抢时序）
    box.addEventListener('wheel', (e) => {
      if (e.deltaY < 0) stickBottom.set(box, false);
      else if (nearBottom(box)) stickBottom.set(box, true);
    }, { passive: true });
    box.addEventListener('scroll', () => {
      if (!box.isConnected) return;
      if (nearBottom(box)) { stickBottom.set(box, true); return; }
      // 自己滚到底不算；比上次自动贴底的位置更靠上 = 用户在往上拖
      const last = lastAutoTop.get(box);
      if (last == null || box.scrollTop < last - 4) stickBottom.set(box, false);
    }, { passive: true });
  }
  function autoStick(box) {
    if (!box) return;
    bindStick(box);
    if (stickBottom.get(box) === false) return;   // 用户正在向上翻，不打断
    box.scrollTop = box.scrollHeight;
    lastAutoTop.set(box, box.scrollTop);
  }
  function resetStick(box) {
    if (!box) return;
    bindStick(box);
    stickBottom.set(box, true);
    box.scrollTop = box.scrollHeight;
    lastAutoTop.set(box, box.scrollTop);
  }

  function logLine(level, msg) {
    // 流式占位消息（思考 / 正文增量）绝不能当普通日志：旧路径漏进一条就会刷满整屏
    const text = String(msg == null ? '' : msg);
    if (!text.trim() || text === '思考…' || text === '…') return;
    A.log.push({ level, msg: text });
    if (A.log.length > 300) A.log.shift();
    const box = el('agentLog');
    box.append(h('div', { class: 'ln ' + level }, h('span', { class: 'lv', text: level === 'tool' ? '工具' : level === 'warn' ? '提示' : level === 'error' ? '错误' : level === 'ok' ? '完成' : '信息' }), h('span', { text })));
    while (box.children.length > 300) box.removeChild(box.firstChild);
    autoStick(box);
  }

  /** 把这次提问作为用户气泡放进会话记录（会话式） */
  function logUser(text) {
    const box = el('agentLog');
    if (!box || !text) return;
    box.append(h('div', { class: 'msg-user' }, h('span', { class: 'who', text: '你' }), h('span', { text })));
    autoStick(box);
  }

  /** 流式思考：只显示字数（单位 c），不展示思考正文 */
  function thinkNode(box) {
    let node = box.querySelector('.ln.think-count.streaming');
    if (!node) {
      node = h('div', { class: 'ln think-count streaming' }, h('span', { class: 'lv', text: '思考' }), h('span', { class: 'txt', text: '0c' }));
      box.append(node);
    }
    return node;
  }
  function setThinkCount(node, n) {
    node.dataset.chars = String(n);
    const t = node.querySelector('.txt');
    if (t) t.textContent = n + 'c';
  }
  function appendThinking(delta) {
    const box = el('agentLog');
    if (!box || !delta) return;
    const node = thinkNode(box);
    setThinkCount(node, (Number(node.dataset.chars) || 0) + delta.length);
    autoStick(box);
  }

  /** 流式正文：一边接收一边以纯文本显示（定型后再换成主机渲染好的 Markdown HTML），标签上带累计字数 */
  function appendText(delta) {
    const box = el('agentLog');
    if (!box || !delta) return;
    let node = textNode(box);
    node.dataset.chars = String((Number(node.dataset.chars) || 0) + delta.length);
    node.dataset.text = (node.dataset.text || '') + delta;
    const body = node.querySelector('.txt');
    if (body) body.textContent = node.dataset.text;
    setCount(node);
    autoStick(box);
  }
  function textNode(box) {
    let node = box.querySelector('.ln.text-msg.streaming');
    if (!node) {
      node = h('div', { class: 'ln text-msg streaming', data: { chars: '0' } },
        h('span', { class: 'lv', text: '回复 ' }, h('span', { class: 'cnt', text: '0c' }), h('div', { class: 'txt md' })));
      box.append(node);
    }
    return node;
  }
  function setCount(node) {
    const c = node.querySelector('.cnt');
    if (c) c.textContent = (Number(node.dataset.chars) || 0) + 'c';
  }

  /** 一轮结束：把流式块定型，后续增量另起一块 */
  function sealStreams() {
    const box = el('agentLog');
    if (!box) return;
    box.querySelectorAll('.ln.think-count.streaming').forEach((n) => n.classList.remove('streaming'));
    box.querySelectorAll('.ln.text-count.streaming').forEach((n) => n.classList.remove('streaming'));
    box.querySelectorAll('.ln.text-msg.streaming').forEach((n) => n.classList.remove('streaming'));
  }
  /** 思考结束：只把字数定下来（单位 c），不展示正文 */
  function logThinking(text) {
    const box = el('agentLog');
    if (!box || !text) return;
    A.log.push({ level: 'think', msg: text });
    const node = thinkNode(box);
    setThinkCount(node, text.length);
    node.classList.remove('streaming');
    autoStick(box);
  }

  /** 正文结束：换成主机用 Rust 渲染好的 Markdown（没有 html 时退回纯文本） */
  function sealAssistant(text, html) {
    const box = el('agentLog');
    if (!box) return;
    let node = box.querySelector('.ln.text-msg.streaming');
    if (!node && text) {
      node = textNode(box);
      node.dataset.chars = String(text.length);
      node.dataset.text = text;
      setCount(node);
    }
    if (!node) return;
    node.classList.remove('streaming');
    const body = node.querySelector('.txt');
    if (body) {
      if (html) body.innerHTML = html;
      else body.textContent = node.dataset.text || text || '';
    }
    A.log.push({ level: 'assistant', msg: node.dataset.text || text || '' });
    autoStick(box);
  }

  function setBusy(busy) {
    el('agentRun').disabled = busy || !A.online;
    el('agentCancel').disabled = !busy;
    setDot(busy ? 'busy' : A.online ? 'on' : 'err');
  }

  A.run = async function () {
    if (!A.online) { ui.toast('未连接本地主机，请先运行 music-composer-iii.exe serve', 'error'); return; }
    if (A.pending) { ui.toast('请先接受或拒绝上一条结果'); return; }
    const req = buildRequest();
    if (!req.brief) { ui.toast('先说说你想做什么', 'warn'); if (el('agentBrief')) el('agentBrief').focus(); return; }
    const box = el('agentLog');
    resetStick(box);
    A.textSeen = 0;          // 新任务的 SSE 从序号 0 重放，去重水位也跟着归零
    A.lastStreamText = '';
    A.liveVersion = '';      // 实时预览跟踪：新任务开始前清空
    A.liveIds = new Set();
    A.turns = (A.turns || 0) + 1;
    const turnHint = el('agentTurnHint');
    if (turnHint) turnHint.textContent = '第 ' + A.turns + ' 轮';
    logUser(req.brief);
    logLine('info', '正在提交到本地主机…');
    setBusy(true);
    try {
      // DSH 风格内核：默认全权限（不询问），工作区由设置 / 主机决定
      req.permission = A.permission || 'bypass';
      if (A.workspace) req.workspace = A.workspace;
      const r = await api('/api/agent/run', { method: 'POST', body: req });
      A.job = { id: r.job_id, status: r.status };
      logLine('info', '任务 ' + r.job_id + ' 已排队');
      // 发送后清空输入框，避免同一段描述被误发第二次
      const briefBox = el('agentBrief');
      if (briefBox) briefBox.value = '';
      const instrBox = el('agentInstr');
      if (instrBox) instrBox.value = '';
      A.poll(r.job_id);
    } catch (e) {
      logLine('error', e.message);
      ui.toast(e.message, 'error');
      setBusy(false);
    }
  };

  A.poll = function (id) {
    let seen = 0;
    // 事件流：Host 用 SSE 把「模型步骤 / 工具调用 / 乐谱编辑」实时推过来
    A.watchStream(id);
    const alive = () => !!(A.job && A.job.id === id);
    const tick = async () => {
      if (!alive()) return;   // 已重置上下文 / 已换任务：不再轮询
      try {
        const j = await api('/api/agent/jobs/' + id);
        if (!alive()) return;
        const prog = j.progress || [];
        // Host 只回最近 200 条：窗口滚动过（旧条目被裁掉）时把游标跳到窗口起点，
        // 否则 seen 会永远停在 200，界面看起来「思考到一万多字就不动了」。
        const offset = Number.isFinite(j.progress_offset) ? j.progress_offset : 0;
        if (seen < offset) seen = offset;
        let lastMsg = '';
        for (let i = 0; i < prog.length; i++) {
          const gi = offset + i;
          if (gi < seen) continue;
          seen = gi + 1;
          const p = prog[i];
          const st = p.step || {};
          // 有 SSE 时文本/思考由事件流负责；SSE 断开后从 A.textSeen 续上，避免重复
          const fresh = gi >= (A.textSeen || 0);
          if (st.type === 'thinking_delta') { if (!A.stream && fresh) { appendThinking(st.text || ''); A.textSeen = gi + 1; } }
          else if (st.type === 'text_delta') { if (!A.stream && fresh) { appendText(st.text || ''); A.textSeen = gi + 1; } }
          else if (st.type === 'thinking') { if (!A.stream && fresh) { logThinking(st.text || ''); A.textSeen = gi + 1; } }
          else if (st.type === 'assistant') { if (!A.stream && fresh) { sealAssistant(st.text || '', st.html || ''); A.textSeen = gi + 1; } }
          else if (p.message === '思考…' || p.message === '…') { /* 流式占位：只走上面的字数/正文，不刷日志 */ }
          else { sealStreams(); lastMsg = p.message || ''; logLine(p.level || 'info', p.message || ''); }
        }
        if (j.status === 'succeeded') { sealStreams(); setBusy(false); A.job = j; A.showResult(j.result); return; }
        if (j.status === 'failed') sealStreams();
        if (j.status === 'failed' || j.status === 'cancelled') {
          setBusy(false);
          // 终态错误可能已经作为最后一条进度显示过，不再重复一遍
          const msg = j.error || ('任务' + j.status);
          if (msg !== lastMsg) logLine('error', msg);
          ui.toast(msg, 'error');
          return;
        }
      } catch (e) {
        if (!alive()) return;
        logLine('warn', '轮询失败：' + e.message + '，重试…');
      }
      if (!alive()) return;
      A.polling = setTimeout(tick, 450);
    };
    A.polling = setTimeout(tick, 300);
  };

  /** 订阅任务事件流：文本 / 思考增量也走这里（轮询窗口只有 200 条，不能当增量源） */
  A.watchStream = function (id) {
    if (!A.online || typeof EventSource === 'undefined') return;
    try { if (A.stream) A.stream.close(); } catch (e) { /* ignore */ }
    const url = A.base + '/api/agent/jobs/' + encodeURIComponent(id) + '/stream';
    let es;
    try { es = new EventSource(url); } catch (e) { return; }
    A.stream = es;
    const lastEdit = { version: '' };
    es.addEventListener('progress', (ev) => {
      let entry;
      try { entry = JSON.parse(ev.data); } catch (e) { return; }
      const step = entry.step || {};
      const idx = Number.isFinite(entry.index) ? entry.index : -1;
      const fresh = idx >= 0 && idx >= (A.textSeen || 0);
      if (step.type === 'thinking_delta') { if (fresh) { appendThinking(step.text || ''); A.textSeen = idx + 1; } }
      else if (step.type === 'text_delta') { if (fresh) { appendText(step.text || ''); A.textSeen = idx + 1; } }
      else if (step.type === 'thinking') { if (fresh) { logThinking(step.text || ''); A.textSeen = idx + 1; } }
      else if (step.type === 'assistant') {
        if (fresh) { sealAssistant(step.text || '', step.html || ''); A.textSeen = idx + 1; }
        if (step.text) A.lastStreamText = step.text;
      } else if (step.type === 'edit' && step.project_id) {
        // 同一次保存只取一次完整工程
        if (step.version_id && lastEdit.version === step.version_id) return;
        lastEdit.version = step.version_id || '';
        A.liveProject(step.project_id, step.version_id);
      }
    });
    es.addEventListener('done', () => { try { es.close(); } catch (e) { /* ignore */ } A.stream = null; });
    es.onerror = () => { try { es.close(); } catch (e) { /* ignore */ } A.stream = null; };
  };

  /** 面板顶部提示：正在实时预览第 n 次编辑 */
  function noteLive(n) {
    const panel = el('agent');
    if (!panel) return;
    let badge = el('agentLiveBadge');
    if (!badge) {
      badge = h('div', { class: 'agent-live', id: 'agentLiveBadge' });
      const body = el('agentBody');
      if (body) body.insertBefore(badge, body.firstChild);
    }
    badge.hidden = false;
    badge.textContent = '实时预览：模型已改动乐谱 ' + n + ' 次（尚未接受）';
  }
  /** 拉取主机当前工程并贴到界面（实时预览，可撤销操作不受影响） */
  A.liveProject = async function (projectId, versionId) {
    try {
      const r = await api('/api/project?project_id=' + encodeURIComponent(projectId) + (versionId ? '&version_id=' + encodeURIComponent(versionId) : ''));
      if (r && r.project) {
        if (A.projectId !== projectId) A.projectId = projectId;
        S.preview(r.project);
        // 记下预览到的版本与轨道：采纳时据此判断哪些轨是预览贴进来的（避免再追加一遍成重复轨）
        A.liveVersion = versionId ? String(versionId) : '';
        A.liveIds = new Set((r.project.tracks || []).map((t) => String(t.id)));
        A.liveEdits = (A.liveEdits || 0) + 1;
        const badge = el('agentLiveBadge');
        if (badge) { badge.hidden = false; badge.textContent = '实时预览 · 第 ' + A.liveEdits + ' 次编辑'; }
        MC.bus.emit('ui');
      }
    } catch (e) { /* 单次失败不影响主流程 */ }
  };

  A.cancel = async function () {
    if (!A.job) return;
    const btn = el('agentCancel');
    if (btn) { btn.disabled = true; btn.dataset.tip = '正在停止…'; }
    logLine('warn', '正在停止：取消标志已发出，模型请求会在 0.2 秒内被打断（含工具里嵌套的模型编辑）');
    try { await api('/api/agent/jobs/' + A.job.id + '/cancel', { method: 'POST', timeout: 8000 }); } catch (e) { logLine('error', e.message); if (btn) btn.disabled = false; }
  };

  /** 重置上下文：清空对话记录、待应用结果与正在跑的任务，开始一轮全新会话 */
  A.resetContext = async function () {
    // Rust 主机：取消未完成任务并清空任务登记表（主机离线时只清界面）
    let hostReset = false;
    try { await api('/api/agent/reset', { method: 'POST', timeout: 4000 }); hostReset = true; } catch (e) { /* ignore */ }
    if (!hostReset && A.pending) {
      try { await api('/api/agent/jobs/' + A.pending.job_id + '/reject', { method: 'POST' }); } catch (e) { /* ignore */ }
    }
    if (!hostReset && A.job && A.job.status !== 'succeeded') {
      try { await api('/api/agent/jobs/' + A.job.id + '/cancel', { method: 'POST' }); } catch (e) { /* ignore */ }
    }
    A.pending = null;
    const preview = el('agentPreview');
    if (preview) preview.hidden = true;
    if (A.polling) { clearTimeout(A.polling); A.polling = null; }
    try { if (A.stream) A.stream.close(); } catch (e) { /* ignore */ }
    A.stream = null;
    A.job = null;
    A.liveEdits = 0;
    A.liveVersion = '';
    A.liveIds = new Set();
    A.turns = 0;
    A.textSeen = 0;
    A.lastStreamText = '';
    A.log = [];
    const box = el('agentLog');
    if (box) { box.textContent = ''; resetStick(box); }
    const live = el('agentLiveBadge');
    if (live) { live.hidden = true; live.textContent = ''; }
    const hint = el('agentTurnHint');
    if (hint) hint.textContent = '新会话';
    setBusy(false);
    ui.toast('已重置上下文，开始新的会话', 'ok', 1800);
  };

  /* ---------------------------------------------------------
     结果预览 / 接受 / 拒绝
     --------------------------------------------------------- */
  A.showResult = function (r) {
    A.pending = r;
    const ch = r.changes || {};
    const add = ch.add_tracks || [], rep = ch.replace_tracks || [], del = ch.remove_track_ids || [];
    el('agentPreview').hidden = false;
    const badge = el('agentPreviewBadge');
    badge.textContent = r.llm_used ? '大模型 · ' + (r.report && r.report.model ? r.report.model : '') : '本地引擎';
    // 摘要按 Markdown 显示（主机用 Rust 渲染好的 HTML）；统计行用 textContent 追加，工程名不会被当成 HTML
    const sum = el('agentSummary');
    sum.classList.add('md');
    sum.textContent = '';
    if (r.summary_html) sum.innerHTML = r.summary_html; else sum.textContent = r.summary || '';
    sum.append(h('div', { class: 'agent-summary-meta', text: r.project_name + ' · ' + r.track_count + ' 轨 · ' + r.note_count + ' 音' }));
    const diff = el('agentDiff');
    diff.textContent = '';
    const row = (act, name, count, trackId, color) => h('div', {
      class: 'row-d' + (trackId ? ' click' : ''),
      onclick: trackId ? () => { const tr = findTrack(trackId); if (tr) { S.selectTrack(tr.id); if (tr.clips[0]) S.setActiveClip(tr.clips[0].id); } } : null,
    }, h('span', { class: 'act ' + act, text: act === 'add' ? '新增' : act === 'rep' ? '替换' : '删除' }), h('span', { class: 'nm', text: name }), h('span', { class: 'ct', text: count }));
    for (const t of del) { const tr = findTrack(t); diff.append(row('del', tr ? tr.name : t, tr ? countNotes(tr) + ' 音' : '')); }
    for (const t of rep) diff.append(row('rep', t.name + '（' + MC.instInfo(t.inst).name + '）', countNotes(t) + ' 音', t.id));
    for (const t of add) diff.append(row('add', t.name + '（' + MC.instInfo(t.inst).name + '）', countNotes(t) + ' 音', t.id));
    if (ch.meta) diff.append(row('rep', '工程设置（速度 / 调性 / 长度）', ''));
    const log = r.log || [];
    for (const l of log) logLine('info', l);
    logLine('ok', '结果已就绪：接受后写入工程（可撤销），拒绝则丢弃');
    el('agentAccept').disabled = false;
  };

  function num(v, lo, hi, d) { v = +v; return isFinite(v) ? MC.clamp(v, lo, hi) : d; }
  // 前端 id 是会话内数字，主机返回的是字符串：统一按字符串比较
  function findTrack(id) { return S.project.tracks.find((t) => String(t.id) === String(id)) || null; }
  function localId(id) { return typeof id === 'string' && /^\d+$/.test(id) ? +id : id; }
  function normTrack(t) {
    const inst = typeof t.inst === 'string' && t.inst ? t.inst : 'piano';
    return {
      id: MC.nextId(), name: String(t.name || '轨道').slice(0, 40), inst, color: /^#[0-9a-f]{6}$/i.test(t.color || '') ? t.color.toLowerCase() : MC.TRACK_COLORS[0],
      vol: num(t.vol, 0, 1, 0.7), pan: num(t.pan, -1, 1, 0), rev: num(t.rev, 0, 1, MC.instInfo(inst).rev), dly: num(t.dly, 0, 1, 0),
      mute: !!t.mute, solo: !!t.solo,
      clips: (Array.isArray(t.clips) ? t.clips : []).map((c) => ({
        id: MC.nextId(), name: String(c.name || '').slice(0, 40), start: Math.max(0, Math.round(num(c.start, 0, 1e9, 0))), len: Math.max(1, Math.round(num(c.len, 1, 1e9, MC.PPQ * 4))),
        notes: (Array.isArray(c.notes) ? c.notes : []).map((n) => ({ id: MC.nextId(), p: Math.round(num(n.p, 0, 127, 60)), s: Math.round(num(n.s, -1e9, 1e9, 0)), l: Math.max(1, Math.round(num(n.l, 1, 1e9, 120))), v: Math.round(num(n.v, 1, 127, 100)), m: !!n.m })),
      })),
    };
  }

  /** 把主机的变更集应用到 MC.store（一步撤销）。与 Rust 侧 ProjectChanges::apply 语义一致，
   *  但对「实时预览已经贴进来的轨道」是幂等的：同 id 原位覆盖，不再换 id 追加成两条一模一样的音轨。 */
  A.applyChanges = function (ch, label) {
    A.applying = true;
    try {
      const P = S.project;
      const live = A.liveIds || new Set();
      for (const id of ch.remove_track_ids || []) {
        const i = P.tracks.findIndex((t) => String(t.id) === String(id));
        if (i >= 0) P.tracks.splice(i, 1);
      }
      for (const t of ch.replace_tracks || []) {
        const i = P.tracks.findIndex((x) => String(x.id) === String(t.id));
        if (i >= 0) { const keep = P.tracks[i]; P.tracks[i] = normTrack(t); P.tracks[i].id = keep.id; P.tracks[i].color = keep.color; }
        else { const nt = normTrack(t); nt.id = localId(t.id) || MC.nextId(); P.tracks.push(nt); }
      }
      const usedColors = new Set(P.tracks.map((t) => t.color));
      const usedNames = new Set(P.tracks.map((t) => t.name));
      for (const t of ch.add_tracks || []) {
        const i = P.tracks.findIndex((x) => String(x.id) === String(t.id));
        if (i >= 0 && live.has(String(t.id))) {
          // 实时预览已经把这条轨贴进来了：以主机最终版本为准原位覆盖
          const keep = P.tracks[i];
          const nt = normTrack(t);
          nt.id = keep.id; nt.color = keep.color;
          P.tracks[i] = nt;
          continue;
        }
        const nt = normTrack(t);
        // 新轨沿用主机给的 id（数字字符串转回数字，保持前端 id 类型一致）；冲突时重新生成
        nt.id = i >= 0 ? MC.nextId() : localId(t.id);
        if (usedColors.has(nt.color)) { for (const c of MC.TRACK_COLORS) if (!usedColors.has(c)) { nt.color = c; break; } }
        usedColors.add(nt.color);
        let name = nt.name, k = 2;
        while (usedNames.has(name)) name = nt.name + ' ' + k++;
        nt.name = name;
        usedNames.add(name);
        P.tracks.push(nt);
      }
      const m = ch.meta;
      if (m) {
        if (m.name) P.name = String(m.name).slice(0, 60);
        if (m.bpm != null && isFinite(+m.bpm)) P.bpm = Math.round(MC.clamp(+m.bpm, 20, 300) * 100) / 100;
        if (m.time_sig && Array.isArray(m.time_sig)) P.timeSig = m.time_sig;
        if (m.key != null) P.key = ((Math.round(+m.key) % 12) + 12) % 12;
        if (m.scale && MC.SCALES.some((s) => s.id === m.scale)) P.scale = m.scale;
        if (m.loop) P.loop = { on: !!m.loop.on, start: Math.round(num(m.loop.start, 0, 1e9, 0)), end: Math.round(num(m.loop.end, 0, 1e9, P.loop.end)) };
      }
      // 选中第一条被改动的轨道
      const first = (ch.add_tracks && ch.add_tracks[0]) || (ch.replace_tracks && ch.replace_tracks[0]);
      const ft = first ? findTrack(first.id) : null;
      if (ft) S.sel.trackId = ft.id;
      S.fixSelection();
      S.commit(label || 'Agent 编曲', false);
      bus.emit('selection');
    } finally {
      A.applying = false;
    }
  };

  A.accept = async function () {
    if (!A.pending) return;
    const r = A.pending;
    const label = r.mode === 'compose' ? 'Agent 作曲' : r.mode === 'polish' ? 'Agent 润色' : 'Agent 编辑音轨';
    if (r.version_id && A.liveVersion && A.liveVersion === String(r.version_id)) {
      // 实时预览贴上来的就是最终版本：不再重放变更集（重放会把新增轨再加一遍），只记一步撤销
      A.applying = true;
      try { S.commit(label, false); bus.emit('selection'); } finally { A.applying = false; }
    } else {
      A.applyChanges(r.changes, label);
    }
    A.liveVersion = '';
    A.liveIds = new Set();
    A.pending = null;
    el('agentPreview').hidden = true;
    logLine('ok', '已应用到工程（可用 Ctrl+Z 撤销）');
    ui.toast('Agent 结果已应用：' + r.project_name, 'ok', 2600);
    try { await api('/api/agent/jobs/' + r.job_id + '/accept', { method: 'POST' }); } catch (e) { /* 主机离线不影响本地 */ }
    // 应用时的 project 事件被 applying 屏蔽了同步，这里补一次
    A.syncProject();
  };

  A.reject = async function () {
    if (!A.pending) return;
    const r = A.pending;
    A.pending = null;
    el('agentPreview').hidden = true;
    logLine('info', '已拒绝结果');
    try { await api('/api/agent/jobs/' + r.job_id + '/reject', { method: 'POST' }); } catch (e) { /* ignore */ }
  };

  /* ---------------------------------------------------------
     设置对话框（provider / 模型来自与 DSH 同一份清单）
     --------------------------------------------------------- */
  A.settingsDialog = async function () {
    let st = null;
    let cat = null;
    try { st = await api('/api/settings'); } catch (e) { /* 离线 */ }
    try { cat = await api('/api/models', { timeout: 20000 }); } catch (e) { /* 离线 */ }
    const mk = (label, input) => h('label', { class: 'field' }, h('span', { class: 'field-lbl', text: label }), input);
    const providers = (cat && cat.providers) || [];
    // ---------- 模型档案（MC3 自己的配置，独立于 DSH） ----------
    let llmState = null;
    try { llmState = await api('/api/llm'); } catch (e) { /* 离线 */ }
    const wsInput = h('input', { type: 'text', value: (st && st.workspace) || '', placeholder: '留空 = <资料库>/workspace' });
    const permSel = h('select', {},
      h('option', { value: 'bypass', text: '不询问（默认，全权限）' }),
      h('option', { value: 'workspace-write', text: '只改工作区' }),
      h('option', { value: 'read-only', text: '只读（不写工程）' }));
    if (st && st.agent_permission) permSel.value = st.agent_permission;
    A.permission = permSel.value;
    A.workspace = wsInput.value.trim();
    permSel.addEventListener('change', () => { A.permission = permSel.value; });
    wsInput.addEventListener('change', () => { A.workspace = wsInput.value.trim(); });
    const profSel = h('select', {});
    const profName = h('input', { type: 'text', placeholder: '档案名（留空自动命名）' });
    const profileHint = h('div', { class: 'hint', text: '' });
    function refreshProfiles(prefer) {
      profSel.innerHTML = '';
      const list = (llmState && llmState.profiles) || [];
      if (!list.length) {
        profSel.appendChild(h('option', { value: '', text: '（还没有档案，从下面挑一个模型保存）' }));
      }
      for (const p of list) {
        profSel.appendChild(h('option', { value: p.id, text: (p.key_set ? '● ' : '○ ') + p.name + (p.active ? '  ← 当前' : '') }));
      }
      const active = prefer || (llmState && llmState.active) || (list[0] && list[0].id) || '';
      if (active) profSel.value = active;
      const cur = list.find((p) => p.id === profSel.value);
      profileHint.textContent = cur
        ? '档案：' + cur.provider + ' · ' + cur.model + (cur.api ? '（' + cur.api + '）' : '') + (cur.key_set ? '' : '  ⚠ 没有 Key')
        : '保存后可在面板顶部的模型按钮里一键切换。';
    }
    refreshProfiles();
    profSel.addEventListener('change', async () => {
      if (!profSel.value) return;
      try {
        llmState = await api('/api/llm/active', { method: 'POST', body: { profile_id: profSel.value } });
        A.llm = llmState;
        updateModelChip();
        refreshProfiles(llmState.active);
        status.className = 'status ok';
        status.textContent = '已切换：' + ((llmState.profiles.find((p) => p.id === llmState.active) || {}).name || '');
      } catch (e) { status.className = 'status err'; status.textContent = '切换失败：' + e.message; }
    });
    const saveProfBtn = h('button', { class: 'btn sm', type: 'button', text: '保存为档案', onclick: async () => {
      try {
        llmState = await api('/api/llm/profiles/from-current', { method: 'POST', body: { name: profName.value.trim() } });
        A.llm = llmState;
        updateModelChip();
        refreshProfiles(llmState.active);
        profName.value = '';
        status.className = 'status ok'; status.textContent = '已保存档案';
      } catch (e) { status.className = 'status err'; status.textContent = '保存失败：' + e.message; }
    } });
    const delProfBtn = h('button', { class: 'btn sm', type: 'button', text: '删除档案', onclick: async () => {
      if (!profSel.value) return;
      try {
        llmState = await api('/api/llm/profiles/' + encodeURIComponent(profSel.value), { method: 'DELETE' });
        A.llm = llmState;
        updateModelChip();
        refreshProfiles();
        status.className = 'status ok'; status.textContent = '已删除';
      } catch (e) { status.className = 'status err'; status.textContent = '删除失败：' + e.message; }
    } });
    const importBtn = h('button', { class: 'btn sm', type: 'button', text: '从 DSH 导入', onclick: async () => {
      try {
        llmState = await api('/api/llm/import-dsh', { method: 'POST' });
        A.llm = llmState;
        updateModelChip();
        refreshProfiles(llmState.active);
        status.className = 'status ok'; status.textContent = '已导入 ' + llmState.profiles.length + ' 条档案';
      } catch (e) { status.className = 'status err'; status.textContent = '导入失败：' + e.message; }
    } });

    const cl = st && st.llm ? st.llm : {};
    // 有 Key 的排前面，其次按名字
    const ordered = providers.slice().sort((a, b) => (b.keyed === true) - (a.keyed === true) || String(a.name).localeCompare(String(b.name)));
    const provSel = h('select', {}, ...ordered.map((p) => h('option', {
      value: p.id,
      text: (p.keyed ? '● ' : '○ ') + p.name + (p.source === 'dsh' ? ' · DSH' : '') + '（' + p.models.length + '）',
      title: p.id + ' · ' + (p.api || '') + ' · ' + (p.baseUrl || ''),
    })));
    const modelSel = h('select', {});
    const apiSel = h('select', {},
      h('option', { value: '', text: '按 provider 自动' }),
      h('option', { value: 'openai-completions', text: 'openai-completions' }),
      h('option', { value: 'openai-responses', text: 'openai-responses' }),
      h('option', { value: 'anthropic-messages', text: 'anthropic-messages' }),
      h('option', { value: 'google-generative-ai', text: 'google-generative-ai' }));
    const endpoint = h('input', { type: 'text', value: cl.endpoint || '', placeholder: '留空 = 用 provider 的 baseUrl' });
    const key = h('input', { type: 'password', value: '', placeholder: 'sk-…（留空则用环境变量 / DSH 凭据）' });
    const temp = h('input', { type: 'number', min: '0', max: '2', step: '0.1', value: st ? String(cl.temperature) : '0.7' });
    const steps = h('input', { type: 'number', min: '1', max: '40', step: '1', value: st ? String(cl.max_steps) : '12' });
    // 思考强度：空 = 由模型决定；none / low / medium / high（主机按接口协议映射；网关不认该字段时自动去掉重试）
    const effort = h('select', {},
      h('option', { value: '', text: '默认（由模型决定）' }),
      h('option', { value: 'none', text: 'none · 关闭思考' }),
      h('option', { value: 'low', text: 'low · 快' }),
      h('option', { value: 'medium', text: 'medium' }),
      h('option', { value: 'high', text: 'high · 深度思考' }));
    if (st) effort.value = cl.reasoning_effort || '';
    // 无响应判定：流式请求连续这么久没有任何输出（思考 / 正文 / 工具参数增量）才判定卡住；正常的长思考会持续输出增量
    const stall = h('input', { type: 'number', min: '30', max: '3600', step: '30', value: st ? String(cl.stall_secs || 300) : '300' });
    const mode = h('select', {}, h('option', { value: 'compose', text: '独立作曲' }), h('option', { value: 'polish', text: '辅助润色' }), h('option', { value: 'edit_track', text: '指定音轨编辑' }), h('option', { value: 'local', text: '总用本地引擎' }));
    if (st) mode.value = st.default_mode;
    const routeHint = h('div', { class: 'hint', text: '' });
    const keyHint = h('div', { class: 'hint', text: '' });
    const status = h('div', { class: 'status', text: A.online ? '主机 ' + A.base : '未连接主机：设置需要主机在线' });
    const info = h('div', { class: 'info', text: st ? '主机     ' + A.base + '\n资料库   ' + (A.status ? A.status.library : '') + '\n模型目录 ' + (cat ? providers.length + ' 个 provider / ' + providers.reduce((n, p) => n + p.models.length, 0) + ' 个模型' + (cat.dsh && cat.dsh.profiles && cat.dsh.profiles.length ? '（已叠加 DSH：' + cat.dsh.profiles.join(' / ') + '）' : '') : '未知') + '\n网关令牌 ' + st.gateway_token + '\nMCP      music-composer-iii mcp' : '运行 music-composer-iii.exe serve 后可配置大模型。' });

    function currentProvider() { return providers.find((p) => p.id === provSel.value) || null; }

    function fillModels(preferId) {
      const p = currentProvider();
      modelSel.innerHTML = '';
      if (!p) return;
      const models = p.models || [];
      const want = preferId || (p.id === cl.provider ? cl.model : '');
      const supported = models.filter((m) => m.supported);
      const list = supported.length ? supported.concat(models.filter((m) => !m.supported)) : models;
      for (const m of list) {
        modelSel.appendChild(h('option', {
          value: m.id,
          text: m.name + '　' + m.id + (m.context ? ' · ' + Math.round(m.context / 1000) + 'k' : '') + (m.supported ? '' : '（接口暂不支持）'),
          disabled: m.supported ? null : 'disabled',
        }));
      }
      const hit = list.find((m) => m.id === want && m.supported) || list.find((m) => m.supported) || list[0];
      if (hit) modelSel.value = hit.id;
      syncRoute();
    }

    function syncRoute() {
      const p = currentProvider();
      const m = p && (p.models || []).find((x) => x.id === modelSel.value);
      const api = (apiSel.value || (m && m.api) || (p && p.api) || '');
      routeHint.textContent = p ? '实际请求：' + (api || '未知接口') + ' → ' + (endpoint.value.trim() || p.baseUrl || '（无地址）') + '  ·  ' + ((m && m.id) || '') : '';
      routeHint.className = 'hint' + (p && !(m ? m.supported : true) ? ' err' : '');
      const env = p && p.env && p.env.length ? p.env.join(' / ') : '';
      keyHint.textContent = p ? (p.keyed ? '已找到 Key（' + env + '，来自环境变量或 DSH 凭据）' : env ? '未找到 Key：请填下面的输入框，或设置环境变量 ' + env : '该 provider 无需 Key') : '';
      keyHint.className = 'hint' + (p && !p.keyed ? ' warn' : '');
    }

    provSel.addEventListener('change', () => { fillModels(''); });
    modelSel.addEventListener('change', syncRoute);
    apiSel.addEventListener('change', syncRoute);
    endpoint.addEventListener('input', syncRoute);

    if (st && cl.provider) provSel.value = cl.provider;
    if (!providers.some((p) => p.id === provSel.value) && providers.length) provSel.value = ordered[0].id;
    if (st && cl.api) apiSel.value = cl.api;
    fillModels();
    if (cat && cat.dsh && cat.dsh.defaultModel && Array.isArray(cat.dsh.defaultModel) && cat.dsh.defaultModel.length === 2) {
      const [dp, dm] = cat.dsh.defaultModel;
      if (providers.some((p) => p.id === dp)) {
        provSel.value = dp;
        fillModels(dm);
      }
    }

    const testBtn = h('button', { class: 'btn sm', type: 'button', text: '测试连接', onclick: async () => {
      status.className = 'status'; status.textContent = '正在测试…';
      try {
        const saved = await api('/api/settings', { method: 'PUT', body: { llm: { provider: provSel.value, api: apiSel.value, endpoint: endpoint.value.trim(), model: modelSel.value } } });
        A.status = Object.assign({}, A.status, { llm: saved.llm });
        const r = await api('/api/settings/test-llm', { method: 'POST', timeout: 70000 });
        status.className = 'status ok';
        status.textContent = '连接成功：' + [r.result.provider, r.result.model].filter(Boolean).join(' · ') + '（' + r.ms + ' ms）' + (r.result.reply ? '：' + r.result.reply : '');
      } catch (e) { status.className = 'status err'; status.textContent = '失败：' + e.message; }
    } });

    const m = ui.modal({
      title: '编曲 Agent 设置',
      width: 600,
      body: h('div', { class: 'agent-settings' },
        h('div', { class: 'insp-head' }, '模型档案（切换即生效，面板顶部也能一键切换）'),
        mk('当前档案', profSel), profileHint,
        h('div', { class: 'two' }, mk('另外保存当前选择为档案', profName), h('div', { class: 'btn-row', style: 'align-self:end' }, saveProfBtn, delProfBtn, importBtn)),
        h('div', { class: 'insp-head' }, '从目录新建档案（与 DSH 同一份清单，Key 自动复用）'),
        mk('provider', provSel), mk('模型 model', modelSel), routeHint, keyHint,
        mk('API Key（留空则用环境变量 / DSH 凭据；只写入本机 settings.json）', key),
        h('div', { class: 'two' }, mk('接口类型（高级）', apiSel), mk('接口地址（高级，留空用 baseUrl）', endpoint)),
        h('div', { class: 'two' }, mk('temperature', temp), mk('最大工具轮数', steps)),
        h('div', { class: 'two' }, mk('思考强度（按接口协议映射；网关不支持时自动忽略）', effort), mk('无响应判定：连续多少秒没有输出算卡住', stall)),
        h('div', { class: 'btn-row' }, testBtn), status,
        h('div', { class: 'insp-head' }, 'Agent 内核（工作区 / 权限）'),
        mk('工作区（Agent 的 cwd；文件工具只能在这里读写）', wsInput),
        mk('权限模式', permSel),
        h('div', { class: 'insp-head' }, '默认模式'), mk('运行 Agent 时默认使用', mode),
        h('div', { class: 'insp-head' }, '本机主机'), info,
      ),
      buttons: [
        { label: '取消' },
        { label: '保存', kind: 'primary', action: () => {
          (async () => {
          const body = { llm: { provider: provSel.value, api: apiSel.value, endpoint: endpoint.value.trim(), model: modelSel.value, temperature: +temp.value, max_steps: +steps.value, reasoning_effort: effort.value, stall_secs: +stall.value }, default_mode: mode.value, workspace: wsInput.value.trim(), agent_permission: permSel.value };
          if (key.value.trim()) body.llm.api_key = key.value.trim();
          try {
            const saved = await api('/api/settings', { method: 'PUT', body });
            A.status = Object.assign({}, A.status, { llm: saved.llm, default_mode: saved.default_mode });
            // 顺手把这次选择存成档案，下次可在面板顶部的模型按钮里切换
            try {
              const prof = await api('/api/llm/profiles', { method: 'POST', body: { provider: provSel.value, model: modelSel.value, api: apiSel.value, endpoint: endpoint.value.trim(), api_key: key.value.trim() } });
              A.llm = prof;
              updateModelChip();
            } catch (e2) { /* 档案失败不影响设置本身 */ }
            updateLlmHint();
            ui.toast('已保存：' + [saved.llm.resolved && saved.llm.resolved.provider, saved.llm.model].filter(Boolean).join(' · '), 'ok');
            m.close();
          } catch (e) { ui.toast('保存失败：' + e.message, 'error'); }
          })();
          return false;
        } },
      ],
    });
    setTimeout(() => provSel.focus(), 30);
    return m;
  };

  /* 供菜单 / 命令调用 */
  A.focus = function (mode) {
    const panel = el('agent');
    if (panel && panel.style.display === 'none') MC.commands.run('view.agent');
    A.setMode(mode || A.mode);
  };
})();

/* ============================================================
   Music Composer III — audio.js
   音频引擎：主链 / 轨道通道条 / 混响 / 延迟
   走带调度： lookahead 调度器、循环、节拍器
   实时演奏与录音、WAV 导出
   ------------------------------------------------------------
   信号流：
     发声体 → 轨道 input → 音量 → 声像 → 主增益 → 压缩 → 分析器 → 输出
                       ├→ 混响发送 → 共享混响 → 主增益
                       └→ 延迟发送 → 共享延迟 → 主增益
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ, bus = MC.bus, clamp = MC.clamp;
  const S = MC.store;

  const LOOKAHEAD = 0.12;   // 调度提前量（秒）
  const TICK_MS = 25;       // 调度器间隔（毫秒）

  const A = (MC.audio = {
    ctx: null,
    /** 首次需要声音时调用；返回 AudioContext（可能仍处于 suspended，需用户手势） */
    ensure() {
      if (!A.ctx) {
        const AC = window.AudioContext || window.webkitAudioContext;
        if (!AC) return null;
        A.ctx = new AC();
        buildMaster();
      }
      if (A.ctx.state === 'suspended') A.ctx.resume().catch(() => {});
      return A.ctx;
    },
    /** 当前是否可发声 */
    running() { return !!(A.ctx && A.ctx.state === 'running'); },
  });

  /* ---------------------------------------------------------
     主链：masterGain → 压缩 → 分析器 → 输出
     混响 / 延迟为全局共享总线
     --------------------------------------------------------- */
  let masterGain, comp, masterAnalyser, convolver, dlyInput, dlyNode, dlyFb, dlyOut;
  let meterBuf = null;

  function impulseResponse(ctx, seconds, decay) {
    const len = Math.floor(ctx.sampleRate * seconds);
    const buf = ctx.createBuffer(2, len, ctx.sampleRate);
    for (let ch = 0; ch < 2; ch++) {
      const d = buf.getChannelData(ch);
      for (let i = 0; i < len; i++) {
        d[i] = (Math.random() * 2 - 1) * Math.pow(1 - i / len, decay);
      }
    }
    return buf;
  }

  function buildMaster() {
    const ctx = A.ctx;
    masterGain = ctx.createGain();
    comp = ctx.createDynamicsCompressor();
    comp.threshold.value = -10;
    comp.knee.value = 18;
    comp.ratio.value = 4;
    comp.attack.value = 0.004;
    comp.release.value = 0.18;
    masterAnalyser = ctx.createAnalyser();
    masterAnalyser.fftSize = 1024;
    masterGain.connect(comp);
    comp.connect(masterAnalyser);
    masterAnalyser.connect(ctx.destination);
    meterBuf = new Float32Array(masterAnalyser.fftSize);

    // 混响：生成的指数衰减噪声脉冲响应
    convolver = ctx.createConvolver();
    convolver.buffer = impulseResponse(ctx, 1.9, 2.6);
    const revOut = ctx.createGain();
    revOut.gain.value = 0.85;
    convolver.connect(revOut);
    revOut.connect(masterGain);

    // 延迟：速度同步的附点八分，带低通反馈
    dlyInput = ctx.createGain();
    dlyNode = ctx.createDelay(2);
    dlyFb = ctx.createGain();
    dlyFb.gain.value = 0.36;
    const dlyFilt = ctx.createBiquadFilter();
    dlyFilt.type = 'lowpass';
    dlyFilt.frequency.value = 3400;
    dlyOut = ctx.createGain();
    dlyOut.gain.value = 0.8;
    dlyInput.connect(dlyNode);
    dlyNode.connect(dlyFb);
    dlyFb.connect(dlyFilt);
    dlyFilt.connect(dlyNode);
    dlyNode.connect(dlyOut);
    dlyOut.connect(masterGain);
    syncDelayTime();
    syncMaster();
  }

  function syncMaster() {
    if (!masterGain) return;
    masterGain.gain.setTargetAtTime(MC.posToGain(S.project.master), A.ctx.currentTime, 0.02);
  }
  function syncDelayTime() {
    if (!dlyNode) return;
    const beatSec = 60 / S.project.bpm;
    dlyNode.delayTime.setTargetAtTime(Math.min(1.9, beatSec * 0.75), A.ctx.currentTime, 0.05);
  }

  /* ---------------------------------------------------------
     轨道通道条
     --------------------------------------------------------- */
  const strips = new Map();
  function makeStrip(ctx) {
    const input = ctx.createGain();
    const vol = ctx.createGain();
    const pan = ctx.createStereoPanner ? ctx.createStereoPanner() : ctx.createGain();
    const analyser = ctx.createAnalyser();
    analyser.fftSize = 512;
    const revSend = ctx.createGain();
    const dlySend = ctx.createGain();
    input.connect(vol);
    vol.connect(pan);
    pan.connect(masterGain);
    pan.connect(analyser);
    vol.connect(revSend);
    revSend.connect(convolver);
    vol.connect(dlySend);
    dlySend.connect(dlyInput);
    return { input, vol, pan, analyser, revSend, dlySend, buf: new Float32Array(512) };
  }
  function getStrip(track) {
    let st = strips.get(track.id);
    if (!st) {
      st = makeStrip(A.ctx);
      strips.set(track.id, st);
      applyStrip(track, st);
    }
    return st;
  }
  function applyStrip(track, st) {
    const t = A.ctx.currentTime;
    const silent = S.isSilent(track);
    st.vol.gain.setTargetAtTime(silent ? 0 : MC.posToGain(track.vol), t, 0.015);
    if (st.pan.pan) st.pan.pan.setTargetAtTime(track.pan, t, 0.015);
    st.revSend.gain.setTargetAtTime(Math.pow(track.rev, 1.5) * 0.9, t, 0.015);
    st.dlySend.gain.setTargetAtTime(Math.pow(track.dly, 1.5) * 0.85, t, 0.015);
  }
  /** 工程参数变化后同步全部通道条（音量 / 声像 / 发送 / 静音 / 主音量） */
  function syncStrips() {
    if (!A.ctx) return;
    const ids = new Set(S.project.tracks.map((t) => t.id));
    for (const [id, st] of strips) {
      if (!ids.has(id)) {
        try { st.input.disconnect(); st.vol.disconnect(); st.pan.disconnect(); } catch (e) { /* 已断开 */ }
        strips.delete(id);
      }
    }
    for (const track of S.project.tracks) applyStrip(track, getStrip(track));
    syncMaster();
    syncDelayTime();
  }

  /* ---------------------------------------------------------
     发声体管理
     --------------------------------------------------------- */
  const voices = new Set();
  function spawn(track, pitch, vel, t) {
    const st = getStrip(track);
    const voice = MC.createVoice(A.ctx, st.input, track.inst, pitch, vel, t);
    voice.startAt = t;
    voices.add(voice);
    voice.onended(() => voices.delete(voice));
    return voice;
  }
  /** 立即停止所有声音（快速淡出防爆音） */
  function panic() {
    if (!A.ctx) return;
    const t = A.ctx.currentTime;
    for (const v of voices) {
      try { v.kill(t); } catch (e) { /* 忽略 */ }
    }
  }

  /* ---------- 实时演奏（电脑键盘 / 琴键试音 / MIDI 输入） ---------- */
  const live = new Map();   // trackId:pitch → voice
  const liveStrip = new Map();

  function liveKey(trackId, pitch) { return trackId + ':' + pitch; }

  /**
   * 按下琴键。
   * @param trackId 缺省为当前选中轨道
   */
  A.noteOn = function (pitch, vel, trackId) {
    if (!A.ensure()) return;
    const track = S.track(trackId != null ? trackId : S.sel.trackId);
    if (!track) return;
    const key = liveKey(track.id, pitch);
    const old = live.get(key);
    if (old) { try { old.kill(A.ctx.currentTime); } catch (e) { /* 忽略 */ } live.delete(key); }
    const v = spawn(track, pitch, vel == null ? 100 : vel, A.ctx.currentTime);
    live.set(key, v);
    liveStrip.set(key, track.id);
    bus.emit('live', { pitch, on: true, trackId: track.id });
    if (T.recording) recNoteOn(track.id, pitch, vel == null ? 100 : vel);
  };
  A.noteOff = function (pitch, trackId) {
    if (!A.ctx) return;
    const tid = trackId != null ? trackId : S.sel.trackId;
    const key = liveKey(tid, pitch);
    const v = live.get(key);
    if (v) {
      try { v.release(A.ctx.currentTime); } catch (e) { /* 忽略 */ }
      live.delete(key);
    }
    bus.emit('live', { pitch, on: false, trackId: tid });
    if (T.recording) recNoteOff(tid, pitch);
  };
  /** 松开所有按住的琴键（切换八度、窗口失焦时调用） */
  A.allNotesOff = function () {
    if (!A.ctx) return;
    const t = A.ctx.currentTime;
    for (const [key, v] of live) {
      try { v.release(t); } catch (e) { /* 忽略 */ }
      const parts = key.split(':');
      bus.emit('live', { pitch: +parts[1], on: false, trackId: +parts[0] });
      if (T.recording) recNoteOff(+parts[0], +parts[1]);
    }
    live.clear();
  };
  /** 试音：弹一个固定时长的音（点击钢琴卷帘琴键、和弦试听等） */
  A.audition = function (pitch, vel, ms, trackId) {
    if (!A.ensure()) return;
    const track = S.track(trackId != null ? trackId : S.sel.trackId);
    if (!track) return;
    const t = A.ctx.currentTime;
    const v = spawn(track, pitch, vel == null ? 100 : vel, t);
    v.release(t + (ms || 350) / 1000);
    bus.emit('live', { pitch, on: true, trackId: track.id });
    setTimeout(() => bus.emit('live', { pitch, on: false, trackId: track.id }), ms || 350);
  };

  /* ---------------------------------------------------------
     电平表
     --------------------------------------------------------- */
  function peakOf(analyser, buf) {
    analyser.getFloatTimeDomainData(buf);
    let p = 0;
    for (let i = 0; i < buf.length; i += 2) {
      const x = Math.abs(buf[i]);
      if (x > p) p = x;
    }
    return p;
  }
  const meterState = { master: 0, tracks: new Map() };
  /** 供混音台轮询：返回 { master: 0..1, track: (id) => 0..1 }（带缓慢回落） */
  A.levels = function () {
    if (!A.ctx || !masterAnalyser) return meterState;
    const pm = peakOf(masterAnalyser, meterBuf);
    meterState.master = Math.max(pm, meterState.master * 0.86);
    for (const [id, st] of strips) {
      const p = peakOf(st.analyser, st.buf);
      meterState.tracks.set(id, Math.max(p, (meterState.tracks.get(id) || 0) * 0.86));
    }
    return meterState;
  };

  /* ---------------------------------------------------------
     走带（transport）
     --------------------------------------------------------- */
  const T = (MC.transport = {
    playing: false,
    recording: false,
    /** 当前播放头位置（tick） */
    get tick() { return currentTick(); },
  });

  let pausedTick = 0;      // 暂停时的播放头
  let startTick = 0;       // 本次播放的起点（停止时回到这里）
  let anchorTime = 0;      // 锚点：anchorTime 时刻对应 anchorTick
  let anchorTick = 0;
  let tps = (120 / 60) * PPQ;  // 每秒 tick 数
  let schedTick = 0;       // 已调度到的位置
  let pumpTimer = 0;
  let events = [];         // 扁平化、按时间排序的音符事件
  let evTimer = 0;

  function currentTick() {
    if (!T.playing || !A.ctx) return pausedTick;
    return Math.max(0, anchorTick + (A.ctx.currentTime - anchorTime) * tps);
  }
  function timeAtTick(tk) { return anchorTime + (tk - anchorTick) / tps; }

  function buildEvents() {
    const evs = [];
    for (const track of S.project.tracks) {
      for (const clip of track.clips) {
        for (const n of clip.notes) {
          if (n.m) continue;
          const s = clip.start + n.s;
          evs.push({ t: s, e: s + n.l, p: n.p, v: n.v, track, l: n.l });
        }
      }
    }
    evs.sort((a, b) => a.t - b.t);
    events = evs;
  }
  const buildEventsSoon = MC.debounce(buildEvents, 150);
  bus.on('project', () => { if (T.playing) buildEventsSoon(); });

  function binSearch(arr, x) {
    let lo = 0, hi = arr.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (arr[mid].t <= x) lo = mid + 1; else hi = mid;
    }
    return lo;
  }

  function scheduleNote(ev) {
    const t0 = timeAtTick(ev.t);
    const t1 = timeAtTick(ev.e);
    try {
      const voice = spawn(ev.track, ev.p, ev.v, t0);
      voice.release(t1);
    } catch (e) { /* 忽略单个音符的失败 */ }
  }

  function click(at, accent) {
    const ctx = A.ctx;
    const o = ctx.createOscillator();
    o.type = 'square';
    o.frequency.value = accent ? 1900 : 1350;
    const g = ctx.createGain();
    g.gain.setValueAtTime(0.0001, at);
    g.gain.linearRampToValueAtTime(accent ? 0.32 : 0.2, at + 0.002);
    g.gain.exponentialRampToValueAtTime(0.0001, at + 0.045);
    o.connect(g);
    g.connect(masterGain);
    o.start(at);
    o.stop(at + 0.06);
  }

  function metroActive() {
    return S.ui.metronome || (T.recording && countInActive());
  }

  function scheduleWindow(a, b) {
    // 音符
    let i = binSearch(events, a);
    while (i < events.length && events[i].t <= b) {
      if (!S.isSilent(events[i].track)) scheduleNote(events[i]);
      i++;
    }
    // 节拍器
    if (metroActive()) {
      const beat = S.beatTicks();
      const bar = S.barTicks();
      for (let pos = (Math.floor(a / beat) + 1) * beat; pos <= b; pos += beat) {
        click(timeAtTick(pos), pos % bar === 0);
      }
    }
  }

  function pump() {
    if (!T.playing || !A.ctx) return;
    const now = A.ctx.currentTime;

    // BPM 变化：保持位置连续，重新锚定
    const newTps = (S.project.bpm / 60) * PPQ;
    if (Math.abs(newTps - tps) > 1e-9) {
      const pos = anchorTick + (now - anchorTime) * tps;
      anchorTime = now;
      anchorTick = pos;
      tps = newTps;
      syncDelayTime();
    }

    const L = S.project.loop;
    const loopOn = L.on && L.end > L.start + 10;
    let horizon = now + LOOKAHEAD;
    let guard = 0;
    while (guard++ < 200) {
      if (loopOn && timeAtTick(L.end) <= now) {
        // 循环点已经过去（标签页休眠等情况）：直接跳回循环起点
        anchorTime = timeAtTick(L.end);
        anchorTick = L.start;
        schedTick = L.start - 1;
        continue;
      }
      const target0 = tickAtTimeRaw(horizon);
      if (loopOn && target0 > L.end) {
        // 窗口跨过循环终点：先调度到终点，再从循环起点继续
        scheduleWindow(schedTick, L.end);
        anchorTime = timeAtTick(L.end);
        anchorTick = L.start;
        schedTick = L.start - 1;
        continue;
      }
      scheduleWindow(schedTick, target0);
      schedTick = target0;
      break;
    }
  }
  function tickAtTimeRaw(tm) { return anchorTick + (tm - anchorTime) * tps; }

  /** 开始 / 继续播放 */
  T.play = function () {
    if (!A.ensure() || T.playing) return;
    if (pausedTick >= S.songEnd() && !S.project.loop.on) pausedTick = 0;
    startTick = pausedTick;
    buildEvents();
    tps = (S.project.bpm / 60) * PPQ;
    anchorTime = A.ctx.currentTime + 0.06;
    anchorTick = pausedTick;
    schedTick = pausedTick - 1;
    T.playing = true;
    pumpTimer = setInterval(pump, TICK_MS);
    bus.emit('transport');
  };
  /** 暂停：保持播放头位置 */
  T.pause = function () {
    if (!T.playing) return;
    pausedTick = currentTick();
    T.playing = false;
    clearInterval(pumpTimer);
    if (T.recording) finalizeRecording();
    panic();
    bus.emit('transport');
  };
  /** 停止：回到本次播放的起点 */
  T.stop = function () {
    if (T.playing) {
      pausedTick = currentTick();
      T.playing = false;
      clearInterval(pumpTimer);
    }
    if (T.recording) finalizeRecording();
    panic();
    pausedTick = startTick;
    T.recording = false;
    bus.emit('transport');
    bus.emit('seek');
  };
  T.togglePlay = function () { if (T.playing) T.pause(); else T.play(); };

  /** 移动播放头（点击标尺、回到开头等） */
  T.seek = function (tick) {
    tick = Math.max(0, Math.round(tick));
    if (T.playing && A.ctx) {
      anchorTime = A.ctx.currentTime + 0.02;
      anchorTick = tick;
      schedTick = tick - 1;
    }
    pausedTick = tick;
    if (!T.playing) startTick = tick;
    bus.emit('seek');
  };
  T.toStart = function () { T.seek(0); };
  T.toEnd = function () { T.seek(S.songEnd()); };

  /* ---------------------------------------------------------
     录音
     --------------------------------------------------------- */
  let recStart = 0;         // 录音起点（预备拍之前的位置）
  let recBuf = [];          // 已完成的音符
  const recDown = new Map();  // trackId:pitch → {t, v}
  let countInTicks = 0;

  function countInActive() {
    return countInTicks > 0 && currentTick() < recStart;
  }

  function recNoteOn(trackId, pitch, vel) {
    if (trackId !== S.sel.trackId) return;
    const tk = currentTick();
    if (tk < recStart) return;
    const key = liveKey(trackId, pitch);
    recNoteOff(trackId, pitch);
    recDown.set(key, { t: tk, v: vel });
  }
  function recNoteOff(trackId, pitch) {
    const key = liveKey(trackId, pitch);
    const d = recDown.get(key);
    if (!d) return;
    recDown.delete(key);
    const tk = Math.max(currentTick(), d.t + 20);
    recBuf.push({ p: pitch, s: d.t, l: tk - d.t, v: d.v });
  }

  /** 开始 / 结束录音 */
  T.toggleRecord = function () {
    if (T.recording) {
      finalizeRecording();
      T.recording = false;
      bus.emit('transport');
      return;
    }
    if (!A.ensure()) return;
    const track = S.activeTrack();
    if (!track) {
      if (MC.ui && MC.ui.toast) MC.ui.toast('请先添加一条轨道再录音', 'warn');
      return;
    }
    recBuf = [];
    recDown.clear();
    recStart = Math.round(pausedTick);
    countInTicks = S.ui.countIn ? S.barTicks() : 0;
    T.recording = true;
    const from = Math.max(0, recStart - countInTicks);
    if (!T.playing) {
      pausedTick = from;
      T.play();
    } else {
      T.seek(from);
    }
    T.recording = true;
    bus.emit('transport');
  };

  function finalizeRecording() {
    // 收尾：强制关闭所有按住的键
    const tk = currentTick();
    for (const [key, d] of recDown) {
      const pitch = +key.split(':')[1];
      recBuf.push({ p: pitch, s: d.t, l: Math.max(tk - d.t, 30), v: d.v });
    }
    recDown.clear();
    T.recording = false;
    if (!recBuf.length) { bus.emit('transport'); return; }

    // 量化 + 写入工程（一次撤销步骤）
    const notes = recBuf.slice().sort((a, b) => a.s - b.s);
    recBuf = [];
    const g = S.ui.recQuantize ? (S.snapTicks() || 120) : 0;
    const t0 = Math.max(0, Math.round(notes[0].s));
    const rel = notes.map((n) => ({
      p: n.p,
      s: Math.max(0, (g ? Math.round((n.s - t0) / g) * g : Math.round(n.s - t0))),
      l: Math.max(30, Math.round(n.l)),
      v: n.v,
    }));
    const cnt = S.insertNotes(t0, rel, '录音');
    if (MC.ui && MC.ui.toast) MC.ui.toast(cnt ? '已录入 ' + cnt + ' 个音符' : '录音为空', cnt ? 'ok' : 'warn');
    bus.emit('transport');
  }

  /* ---------------------------------------------------------
     WAV 导出（离线渲染）
     --------------------------------------------------------- */
  function encodeWav(buffer) {
    const nCh = buffer.numberOfChannels;
    const sr = buffer.sampleRate;
    const len = buffer.length;
    const bytes = 44 + len * nCh * 2;
    const ab = new ArrayBuffer(bytes);
    const dv = new DataView(ab);
    const wstr = (off, s) => { for (let i = 0; i < s.length; i++) dv.setUint8(off + i, s.charCodeAt(i)); };
    wstr(0, 'RIFF');
    dv.setUint32(4, bytes - 8, true);
    wstr(8, 'WAVE');
    wstr(12, 'fmt ');
    dv.setUint32(16, 16, true);
    dv.setUint16(20, 1, true);
    dv.setUint16(22, nCh, true);
    dv.setUint32(24, sr, true);
    dv.setUint32(28, sr * nCh * 2, true);
    dv.setUint16(32, nCh * 2, true);
    dv.setUint16(34, 16, true);
    wstr(36, 'data');
    dv.setUint32(40, len * nCh * 2, true);
    const chans = [];
    for (let c = 0; c < nCh; c++) chans.push(buffer.getChannelData(c));
    let off = 44;
    for (let i = 0; i < len; i++) {
      for (let c = 0; c < nCh; c++) {
        const x = clamp(chans[c][i], -1, 1);
        dv.setInt16(off, x < 0 ? x * 32768 : x * 32767, true);
        off += 2;
      }
    }
    return new Blob([ab], { type: 'audio/wav' });
  }

  /** 离线渲染整个工程为 AudioBuffer（WAV / MP3 导出共用） */
  A.renderBuffer = function () {
    const end = S.songEnd();
    if (!end) return Promise.reject(new Error('工程里还没有内容'));
    const sr = 44100;
    const secPerTick = 60 / (S.project.bpm * PPQ);
    const dur = end * secPerTick + 2.4;
    const OAC = window.OfflineAudioContext || window.webkitOfflineAudioContext;
    const ctx = new OAC(2, Math.ceil(dur * sr), sr);

    // 重建简化版主链
    const master = ctx.createGain();
    master.gain.value = MC.posToGain(S.project.master);
    const cp = ctx.createDynamicsCompressor();
    cp.threshold.value = -10;
    cp.ratio.value = 4;
    master.connect(cp);
    cp.connect(ctx.destination);
    const conv = ctx.createConvolver();
    conv.buffer = impulseResponse(ctx, 1.9, 2.6);
    const rOut = ctx.createGain();
    rOut.gain.value = 0.85;
    conv.connect(rOut);
    rOut.connect(master);
    const dIn = ctx.createGain();
    const dl = ctx.createDelay(2);
    dl.delayTime.value = Math.min(1.9, (60 / S.project.bpm) * 0.75);
    const fb = ctx.createGain();
    fb.gain.value = 0.36;
    const dOut = ctx.createGain();
    dOut.gain.value = 0.8;
    dIn.connect(dl);
    dl.connect(fb);
    fb.connect(dl);
    dl.connect(dOut);
    dOut.connect(master);

    for (const track of S.project.tracks) {
      if (S.isSilent(track) || !track.clips.length) continue;
      const input = ctx.createGain();
      const vol = ctx.createGain();
      vol.gain.value = MC.posToGain(track.vol);
      const pan = ctx.createStereoPanner ? ctx.createStereoPanner() : ctx.createGain();
      if (pan.pan) pan.pan.value = track.pan;
      const rs = ctx.createGain();
      rs.gain.value = Math.pow(track.rev, 1.5) * 0.9;
      const ds = ctx.createGain();
      ds.gain.value = Math.pow(track.dly, 1.5) * 0.85;
      input.connect(vol);
      vol.connect(pan);
      pan.connect(master);
      vol.connect(rs);
      rs.connect(conv);
      vol.connect(ds);
      ds.connect(dIn);
      for (const clip of track.clips) {
        for (const n of clip.notes) {
          if (n.m) continue;
          const t0 = (clip.start + n.s) * secPerTick;
          const t1 = t0 + n.l * secPerTick;
          try {
            const voice = MC.createVoice(ctx, input, track.inst, n.p, n.v, t0);
            voice.release(t1);
          } catch (e) { /* 忽略单个音符失败 */ }
        }
      }
    }

    return ctx.startRendering();
  };

  /** 渲染成 WAV Blob（写文件用，不触发下载） */
  A.renderWavBlob = function () {
    return A.renderBuffer().then((buf) => encodeWav(buf));
  };

  /** 渲染成 MP3 Blob（lamejs，纯前端编码） */
  A.renderMp3Blob = async function (kbps) {
    if (typeof lamejs === 'undefined') throw new Error('MP3 编码器未加载');
    const buf = await A.renderBuffer();
    const ch = buf.numberOfChannels;
    const channels = ch > 1 ? 2 : 1;
    const enc = new lamejs.Mp3Encoder(channels, buf.sampleRate, kbps || 192);
    const to16 = (f32) => {
      const out = new Int16Array(f32.length);
      for (let i = 0; i < f32.length; i++) {
        const s = Math.max(-1, Math.min(1, f32[i]));
        out[i] = s < 0 ? s * 32768 : s * 32767;
      }
      return out;
    };
    const L = to16(buf.getChannelData(0));
    const R = channels > 1 ? to16(buf.getChannelData(1)) : null;
    const chunks = [];
    const BLOCK = 1152;
    for (let i = 0; i < L.length; i += BLOCK) {
      const l = L.subarray(i, i + BLOCK);
      const out = R ? enc.encodeBuffer(l, R.subarray(i, i + BLOCK)) : enc.encodeBuffer(l);
      if (out.length) chunks.push(new Uint8Array(out));
    }
    const tail = enc.flush();
    if (tail.length) chunks.push(new Uint8Array(tail));
    return new Blob(chunks, { type: 'audio/mpeg' });
  };

  /** 离线渲染整个工程并下载 WAV 文件 */
  A.exportWav = function () {
    const end = S.songEnd();
    if (!end) {
      if (MC.ui && MC.ui.toast) MC.ui.toast('工程里还没有内容，无法导出', 'warn');
      return Promise.resolve(false);
    }
    if (MC.ui && MC.ui.toast) MC.ui.toast('正在渲染音频…');
    return A.renderWavBlob().then(function (blob) {
      MC.download(MC.safeFileName(S.project.name) + '.wav', blob);
      if (MC.ui && MC.ui.toast) MC.ui.toast('已导出 WAV（' + (blob.size / 1048576).toFixed(1) + ' MB）', 'ok');
      return true;
    }).catch(function (err) {
      console.error(err);
      if (MC.ui && MC.ui.toast) MC.ui.toast('导出失败：' + err.message, 'error');
      return false;
    });
  };

  /* ---------------------------------------------------------
     工程变化时同步音频参数
     --------------------------------------------------------- */
  const syncSoon = MC.debounce(syncStrips, 60);
  bus.on('project', () => { if (A.ctx) syncSoon(); });
})();

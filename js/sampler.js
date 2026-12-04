/* ============================================================
   Music Composer III — sampler.js
   采样音色播放：把 /timbres/*.mp3 解码成 AudioBuffer，按音高变速移调。
   与 Rust 侧 mc-render 的采样器语义一致（最近音高、等距取低、鼓按 60 就近、
   sustain 织体在 25%–75% 区间循环）。首次触碰会有一次解码延迟，之后走缓存。
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC;

  const buffers = new Map();   // url → Promise<AudioBuffer>
  const decoding = new Map();  // url → Promise（避免重复解码）

  const S = (MC.sampler = {});

  /** 解码一个采样（带缓存）。同一个 AudioContext 内复用。 */
  S.load = function (url) {
    if (!url) return Promise.reject(new Error('缺少采样地址'));
    const cached = buffers.get(url);
    if (cached) return cached;
    const running = decoding.get(url);
    if (running) return running;
    const ctx = MC.audio && MC.audio.ctx;
    if (!ctx) return Promise.reject(new Error('音频引擎尚未启动'));
    const p = fetch(url)
      .then((r) => {
        if (!r.ok) throw new Error('采样加载失败：' + r.status);
        return r.arrayBuffer();
      })
      .then((buf) => ctx.decodeAudioData(buf))
      .then((audio) => {
        buffers.set(url, Promise.resolve(audio));
        decoding.delete(url);
        return audio;
      })
      .catch((e) => {
        decoding.delete(url);
        throw e;
      });
    decoding.set(url, p);
    return p;
  };

  /** 清空缓存（切换音频引擎时用） */
  S.clear = function () {
    buffers.clear();
    decoding.clear();
  };

  /** 预热一个音色用到的所有采样（换音色时调用，避免第一次播放等解码） */
  S.warm = function (instId) {
    if (!instId) return;
    MC.timbres
      .detail(instId)
      .then((d) => {
        for (const z of (d && d.samples) || []) S.load(z.url).catch(() => {});
      })
      .catch(() => {});
  };

  /**
   * 采样发声器。返回与合成 voice 相同的接口，可被走带调度器直接使用。
   * 缓冲未就绪时先返回静音 voice，解码完成后按原定时刻补播。
   */
  S.voice = function (ctx, dest, inst, pitch, vel, t) {
    const out = ctx.createGain();
    out.gain.value = 0;
    out.connect(dest);

    let stopped = false;
    let started = false;
    let src = null;
    let onend = null;
    let releasedAt = 0;

    const finish = () => {
      try { out.disconnect(); } catch (e) { /* 已断开 */ }
      if (onend) { const f = onend; onend = null; f(); }
    };

    const vel01 = Math.max(0.02, Math.min(1, vel / 127));
    const peak = 0.85 * Math.pow(vel01, 1.35);

    const voice = {
      release(at, immediate) {
        releasedAt = at || (ctx.currentTime + 0.01);
        if (!src || !started) {
          // 采样还在解码：不能在这里取消。走带调度器创建发声体后立刻调用 release(t1)，
          // 原来这里直接 stopped = true，换成采样音色后第一次播放就整段没声。
          // 只有 panic()（immediate）才真的丢弃，其余等解码完成后按 releasedAt 收尾。
          if (immediate) {
            stopped = true;
            finish();
          }
          return;
        }
        const when = Math.max(ctx.currentTime, releasedAt);
        try {
          out.gain.cancelScheduledValues(when);
          out.gain.setTargetAtTime(0, when, immediate ? 0.01 : 0.02);
          src.stop(when + 0.12);
        } catch (e) { /* 已停止 */ }
      },
      kill(at) { voice.release(at || ctx.currentTime, true); },
      onended(fn) { onend = fn; },
    };

    MC.timbres
      .detail(inst.id)
      .then((detail) => {
        if (!detail || stopped) return null;
        const zone = MC.timbres.pickZone(detail.samples, inst.drums, pitch);
        if (!zone) return null;
        return S.load(zone.url).then((buf) => ({ buf, zone }));
      })
      .then((got) => {
        if (!got || stopped) { finish(); return; }
        // 解码期间音符已经放完了：不再补一个迟到的尾音
        if (releasedAt && releasedAt <= ctx.currentTime - 0.02) { finish(); return; }
        const { buf, zone } = got;
        const at = Math.max(ctx.currentTime + 0.005, t || ctx.currentTime);
        out.gain.setValueAtTime(0.0001, at);

        const node = ctx.createBufferSource();
        node.buffer = buf;
        // 鼓不改变音高；有音高音色按与最近采样的音程变速
        node.playbackRate.value = inst.drums ? 1 : Math.pow(2, (pitch - zone.pitch) / 12);
        if (inst.envelope === 'sustain' && buf.duration > 0.5 && !inst.drums) {
          // sustain 织体：在 25%–75% 区间循环，松键时淡出
          node.loop = true;
          node.loopStart = buf.duration * 0.25;
          node.loopEnd = buf.duration * 0.75;
        }
        node.connect(out);
        out.gain.linearRampToValueAtTime(peak, at + 0.004);
        if (inst.drums || inst.envelope === 'one_shot') {
          // 打击乐 / 一次性音：让采样自然结束
          const end = at + buf.duration / node.playbackRate.value;
          out.gain.setValueAtTime(peak, Math.max(at + 0.004, end - 0.02));
          out.gain.linearRampToValueAtTime(0.0001, end);
        }
        node.onended = () => { started = false; finish(); };
        node.start(at);
        src = node;
        started = true;
        if (releasedAt) voice.release(releasedAt, true);
      })
      .catch(() => { finish(); });

    return voice;
  };
})();

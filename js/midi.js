/* ============================================================
   Music Composer III — midi.js
   标准 MIDI 文件（SMF）导入 / 导出
   ============================================================ */
(function () {
  'use strict';
  const MC = window.MC, PPQ = MC.PPQ;
  const S = MC.store, ui = MC.ui;

  const midi = (MC.midi = {});

  /* ---------------------------------------------------------
     导出：格式 1，每条轨道一个 MTrk，PPQ 与内部一致（480）
     --------------------------------------------------------- */
  function vlq(n) {
    const out = [n & 0x7f];
    n >>= 7;
    while (n) { out.unshift((n & 0x7f) | 0x80); n >>= 7; }
    return out;
  }
  function u32(n) { return [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255]; }
  function u16(n) { return [(n >>> 8) & 255, n & 255]; }
  function str(s) {
    const out = [];
    for (let i = 0; i < s.length; i++) out.push(s.charCodeAt(i) & 255);
    return out;
  }

  /** 生成 SMF 字节（导出 MIDI / 写入文件夹共用）；没有内容时返回 null */
  midi.buildBytes = function () {
    const P = S.project;
    if (!S.songEnd()) return null;

    const tracks = [];
    // 全局轨：速度 + 拍号
    const tempo = Math.round(60000000 / P.bpm);
    const meta = []
      .concat([0, 0xff, 0x51, 3, (tempo >> 16) & 255, (tempo >> 8) & 255, tempo & 255])
      .concat([0, 0xff, 0x58, 4, P.timeSig[0], Math.round(Math.log2(P.timeSig[1])), 24, 8])
      .concat([0, 0xff, 0x2f, 0]);
    tracks.push(meta);

    for (const tr of P.tracks) {
      const inst = MC.instInfo(tr.inst);
      const ch = inst.drums ? 9 : Math.min(15, tracks.length) === 9 ? 15 : Math.min(15, tracks.length);
      const evs = [];
      // 轨道名 + 乐器
      const nameBytes = str(tr.name);
      evs.push({ t: 0, b: [0xff, 0x03, nameBytes.length].concat(nameBytes) });
      evs.push({ t: 0, b: [0xc0 | ch, inst.gm & 0x7f] });
      for (const clip of tr.clips) {
        for (const n of clip.notes) {
          if (n.m) continue;
          const s = clip.start + n.s;
          evs.push({ t: s, b: [0x90 | ch, n.p, n.v] });
          evs.push({ t: s + n.l, b: [0x80 | ch, n.p, 64] });
        }
      }
      evs.sort((a, b) => a.t - b.t);
      const bytes = [];
      let last = 0;
      for (const ev of evs) {
        const d = Math.max(0, Math.round(ev.t - last));
        bytes.push.apply(bytes, vlq(d));
        bytes.push.apply(bytes, ev.b);
        last = ev.t;
      }
      bytes.push.apply(bytes, [0, 0xff, 0x2f, 0]);
      tracks.push(bytes);
    }

    const out = []
      .concat(str('MThd'), u32(6), u16(1), u16(tracks.length), u16(PPQ));
    for (const tb of tracks) out.push.apply(out, str('MTrk').concat(u32(tb.length), tb));
    return new Uint8Array(out);
  };

  midi.export = function () {
    const bytes = midi.buildBytes();
    if (!bytes) { ui.toast('工程里还没有内容，无法导出', 'warn'); return; }
    MC.download(MC.safeFileName(S.project.name) + '.mid', new Blob([bytes], { type: 'audio/midi' }));
    ui.toast('已导出 MIDI 文件', 'ok');
  };

  /** 解析 MIDI 字节（打开文件 / 导入共用） */
  midi.parseBytes = function (bytes) {
    return parseMidi(bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes));
  };

  /* ---------------------------------------------------------
     导入：解析 SMF 0 / 1，把音符读进新轨道
     --------------------------------------------------------- */
  midi.import = async function () {
    const f = await MC.pickFile('.mid,.midi,audio/midi');
    if (!f) return;
    try {
      const buf = new Uint8Array(await f.arrayBuffer());
      const proj = parseMidi(buf);
      if (!proj) { ui.toast('无法识别的 MIDI 文件', 'err'); return; }
      S.load(proj);
      ui.toast('已导入：' + f.name, 'ok');
    } catch (err) {
      console.error(err);
      ui.toast('导入失败：' + err.message, 'err');
    }
  };

  function parseMidi(b) {
    const read32 = (o) => (b[o] << 24) | (b[o + 1] << 16) | (b[o + 2] << 8) | b[o + 3];
    const read16 = (o) => (b[o] << 8) | b[o + 1];
    if (read32(0) !== 0x4d546864) return null;   // 'MThd'
    const nTracks = read16(10);
    const division = read16(12);
    if (division & 0x8000) return null;          // 不支持 SMPTE
    const scale = PPQ / division;                //  tick 换算到内部 PPQ

    let bpm = 120;
    const outTracks = [];
    let pos = 8 + read32(4);

    for (let ti = 0; ti < nTracks && pos < b.length; ti++) {
      if (read32(pos) !== 0x4d54726b) break;     // 'MTrk'
      const len = read32(pos + 4);
      let p = pos + 8;
      const end = p + len;
      let tick = 0, running = 0;
      let name = '';
      const active = {};                          // ch:pitch → [{t, v}]
      const notes = [];

      while (p < end) {
        // 变长增量
        let d = 0, c;
        do { c = b[p++]; d = (d << 7) | (c & 0x7f); } while (c & 0x80);
        tick += d;
        let st = b[p];
        if (st === 0xff) {
          p++;
          const type = b[p++];
          let ln = 0;
          do { c = b[p++]; ln = (ln << 7) | (c & 0x7f); } while (c & 0x80);
          if (type === 0x51) bpm = Math.round(60000000 / ((b[p] << 16) | (b[p + 1] << 8) | b[p + 2]) * 100) / 100;
          if (type === 0x03) name = String.fromCharCode.apply(null, Array.from(b.slice(p, p + Math.min(30, ln))));
          if (type === 0x2f) { p = end; break; }
          p += ln;
          running = 0;
        } else if (st === 0xf0 || st === 0xf7) {
          p++;
          let ln = 0;
          do { c = b[p++]; ln = (ln << 7) | (c & 0x7f); } while (c & 0x80);
          p += ln;
          running = 0;
        } else {
          if (st & 0x80) { running = st; p++; }
          st = running;
          const kind = st & 0xf0, ch = st & 0x0f;
          if (kind === 0x90 || kind === 0x80) {
            const pitch = b[p++], vel = b[p++];
            const key = ch + ':' + pitch;
            if (kind === 0x90 && vel > 0) {
              (active[key] = active[key] || []).push({ t: tick, v: vel });
            } else if (active[key] && active[key].length) {
              const on = active[key].shift();
              notes.push({ p: pitch, s: on.t, l: Math.max(1, tick - on.t), v: on.v, ch });
            }
          } else if (kind === 0xc0 || kind === 0xd0) {
            p += 1;
          } else {
            p += 2;
          }
        }
      }
      pos = end;

      if (notes.length) {
        // 按通道拆轨（鼓通道 10 单独一条）
        const byCh = {};
        for (const n of notes) (byCh[n.ch] = byCh[n.ch] || []).push(n);
        for (const ch in byCh) {
          const isDrum = +ch === 9;
          const bar = PPQ * 4;
          const list = byCh[ch];
          let maxEnd = 0;
          for (const n of list) maxEnd = Math.max(maxEnd, n.s + n.l);
          const clip = {
            id: MC.nextId(), name: '', start: 0, len: Math.max(bar, Math.ceil(maxEnd / bar) * bar),
            notes: list.map((n) => ({
              id: MC.nextId(), p: n.p,
              s: Math.round(n.s * scale), l: Math.max(15, Math.round(n.l * scale)), v: n.v,
            })),
          };
          outTracks.push({
            name: name || (isDrum ? '鼓组' : 'MIDI 通道 ' + (+ch + 1)),
            inst: isDrum ? 'drums' : 'piano',
            clips: [clip],
          });
        }
      }
    }

    if (!outTracks.length) return null;
    const proj = S.newProject();
    proj.name = '导入的 MIDI';
    proj.bpm = Math.min(300, Math.max(30, bpm));
    proj.tracks = outTracks;
    return proj;
  }
})();

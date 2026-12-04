// Music Composer III — 音色库新功能端到端验证（Node 18+，无依赖；需要主机已在运行）
// 用法：node scripts/verify-timbres.mjs [baseUrl]      默认 http://127.0.0.1:4317
// 流程：目录带 pitch_map → 详情 → /api/about → music_timbres → 导入单文件 / 文件夹 / 多采样
//       → 热加载与采样静态服务 → 越界路径 → 删除（基础音色不可删）
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';

const base = process.argv[2] || 'http://127.0.0.1:4317';
let failures = 0;
const ok = (cond, msg) => { console.log((cond ? '  ✓ ' : '  ✗ ') + msg); if (!cond) failures++; };
async function api(p, { method = 'GET', body } = {}) {
  const res = await fetch(base + p, { method, headers: body !== undefined ? { 'content-type': 'application/json' } : {}, body: body === undefined ? undefined : JSON.stringify(body) });
  const text = await res.text();
  let json = null; try { json = JSON.parse(text); } catch {}
  return { status: res.status, json, text };
}
function wav(file, seconds, gen) {
  const rate = 32000, n = Math.floor(rate * seconds), data = Buffer.alloc(n * 2);
  for (let i = 0; i < n; i++) data.writeInt16LE(Math.round(gen(i, rate)), i * 2);
  const h = Buffer.alloc(44);
  h.write('RIFF', 0); h.writeUInt32LE(36 + data.length, 4); h.write('WAVEfmt ', 8); h.writeUInt32LE(16, 16);
  h.writeUInt32LE(1, 20); h.writeUInt32LE(1, 22); h.writeUInt32LE(rate, 24); h.writeUInt32LE(rate * 2, 28); h.writeUInt32LE(2, 32); h.writeUInt32LE(16, 34);
  h.write('data', 36); h.writeUInt32LE(data.length, 40);
  fs.writeFileSync(file, Buffer.concat([h, data]));
}
const sine = (hz) => (i, rate) => Math.sin(2 * Math.PI * hz * i / rate) * 8000;
let seed = 99; const noise = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return ((seed / 0x7fffffff) - 0.5) * 12000; };

console.log('新功能验证 → ' + base);
// 1. 目录带 pitch_map
const cat = await api('/api/timbres?full=1');
ok(cat.status === 200 && cat.json.installed && cat.json.total >= 100, `音色目录 ${cat.json.total} 个`);
const byId = Object.fromEntries(cat.json.instruments.map((t) => [t.id, t]));
const kinds = {};
for (const t of cat.json.instruments) kinds[t.pitch_map.kind] = (kinds[t.pitch_map.kind] || 0) + 1;
console.log('    pitch_map 分布:', JSON.stringify(kinds));
ok(byId.phk_bell && byId.phk_bell.pitch_map.kind === 'sparse' && byId.phk_bell.pitch_map.warn, 'phk_bell 标为稀疏采样并提醒');
ok(byId.gm_acoustic_grand_piano && byId.gm_acoustic_grand_piano.pitch_map.kind === 'full', 'gm 钢琴标为全程覆盖');
const kick = cat.json.instruments.find((t) => t.is_drum);
ok(kick && kick.pitch_map.kind === 'one_shot' && kick.pitch_map.keys.every((k) => k === 3), `鼓件 ${kick.id} 标为打击单件（128 键同一声音）`);
const cow = cat.json.instruments.find((t) => /cowbell|牛铃/i.test(t.id + t.name + t.category));
console.log('    牛铃类:', cow ? `${cow.id} kind=${cow.pitch_map.kind} note=${cow.pitch_map.note}` : '（目录里没有）');
// 2. 详情（目录里有单采样音色就验根音标注；没有则挑一个鼓件验打击单件）
const single = cat.json.instruments.find((t) => t.pitch_map.kind === 'single');
if (single) {
  const d = await api('/api/timbres/' + encodeURIComponent(single.id));
  ok(d.status === 200 && d.json.pitch_map.kind === 'single' && d.json.pitch_map.root === single.pitch_map.root && d.json.pitch_map.note.includes('只有'), `${single.id} 单采样根音已标注`);
} else {
  const one = cat.json.instruments.find((t) => t.pitch_map.kind === 'one_shot');
  const d = await api('/api/timbres/' + encodeURIComponent(one.id));
  ok(d.status === 200 && d.json.pitch_map.kind === 'one_shot' && d.json.pitch_map.note.includes('所有琴键'), `${one.id} 打击单件已标注（目录里没有单采样音色）`);
}
// 3. 关于
const about = await api('/api/about');
ok(about.status === 200 && about.json.html.includes('<h2>') && about.json.html.includes('音高覆盖提示') && about.json.version, `关于：版本 ${about.json.version}，Markdown 已渲染`);
ok(!about.json.html.includes('<script'), '关于内容里没有原始 HTML 透传');
// 4. 工具侧 music_timbres 带 pitch_map
const mt = await api('/api/tools/music_timbres', { method: 'POST', body: { query: 'phonk', limit: 5 } });
ok(mt.status === 200 && mt.json.items.length > 0 && mt.json.items[0].pitch_map && mt.json.pitch_map_note, `music_timbres 返回 ${mt.json.items.length} 条并带 pitch_map`);
// 5. 导入
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mc3-imp-'));
wav(path.join(dir, 'A4.wav'), 0.3, sine(440));
wav(path.join(dir, 'kick hit.wav'), 0.15, noise);
const imp = await api('/api/timbres/import', { method: 'POST', body: { path: dir, name: '导入测试' } });
ok(imp.status === 200 && imp.json.count === 2, `导入 2 个文件：${JSON.stringify(imp.json.imported.map((x) => [x.id, x.is_drum, x.root, x.pitch_map.kind]))}`);
const a4 = imp.json.imported.find((x) => x.root === 69), kk = imp.json.imported.find((x) => x.is_drum);
ok(a4 && !a4.is_drum && a4.pitch_map.kind === 'single', 'A4.wav 检测为有音高（根音 A4）');
ok(kk && kk.pitch_map.kind === 'one_shot', '噪声 kick 检测为打击单件');
const cat2 = await api('/api/timbres?full=1');
ok(cat2.json.total === cat.json.total + 2 && cat2.json.banks.some((b) => b.id === 'user'), '导入后目录热加载：数量 +2，出现「我的音色」分组');
const det = await api('/api/timbres/' + a4.id);
const sampleUrl = det.json.samples[0].url;
const sres = await fetch(base + sampleUrl);
ok(sres.status === 200 && (await sres.arrayBuffer()).byteLength > 1000, `用户采样可访问：${sampleUrl}`);
const mt2 = await api('/api/tools/music_timbres', { method: 'POST', body: { query: 'kick hit', limit: 5 } });
ok(mt2.json.items.some((x) => x.user), 'Agent 的 music_timbres 能查到导入的音色');
// 多采样
const nd = fs.mkdtempSync(path.join(os.tmpdir(), 'mc3-imp2-'));
for (const [n, hz] of [['C4', 261.63], ['F4', 349.23], ['A4', 440]]) wav(path.join(nd, n + '.wav'), 0.3, sine(hz));
const imp2 = await api('/api/timbres/import', { method: 'POST', body: { path: nd } });
ok(imp2.status === 200 && imp2.json.count === 1 && imp2.json.imported[0].samples === 3, '带音名的 3 个文件合成 1 个多采样音色');
// 越界路径
const bad = await fetch(base + '/timbres/..%2F..%2FWindows%2Fwin.ini');
ok(bad.status === 400 || bad.status === 404, '越界采样路径被拒绝');
// 6. 删除
const del = await api('/api/timbres/' + a4.id, { method: 'DELETE' });
ok(del.status === 200 && del.json.deleted, '删除导入的音色');
const del2 = await api('/api/timbres/gm_acoustic_grand_piano', { method: 'DELETE' });
ok(del2.status === 404, '基础音色库的音色不能删');
const cat3 = await api('/api/timbres?full=1');
ok(!cat3.json.instruments.some((t) => t.id === a4.id), '删除后目录已更新');
fs.rmSync(dir, { recursive: true, force: true }); fs.rmSync(nd, { recursive: true, force: true });
console.log(failures ? `\n${failures} 项失败` : '\n全部通过');
process.exit(failures ? 1 : 0);

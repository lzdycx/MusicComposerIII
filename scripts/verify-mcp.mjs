// Music Composer III — MCP stdio 行协议验证
// 用法：node scripts/verify-mcp.mjs [exe 路径] [资料库目录]
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const exe = process.argv[2] || 'target/debug/music-composer-iii.exe';
const library = process.argv[3] || mkdtempSync(join(tmpdir(), 'mc3-mcp-'));
let failures = 0;
const ok = (c, m) => { console.log((c ? '  ✓ ' : '  ✗ ') + m); if (!c) failures++; };

const child = spawn(exe, ['mcp', '--library', library], { stdio: ['pipe', 'pipe', 'pipe'] });
let buf = '';
const replies = new Map();
child.stdout.on('data', (d) => {
  buf += d.toString('utf8');
  let i;
  while ((i = buf.indexOf('\n')) >= 0) {
    const line = buf.slice(0, i).trim();
    buf = buf.slice(i + 1);
    if (!line) continue;
    const msg = JSON.parse(line);
    replies.set(msg.id, msg);
  }
});
child.stderr.on('data', (d) => process.stderr.write(d));

const send = (obj) => child.stdin.write(JSON.stringify(obj) + '\n');
const wait = async (id, ms = 15000) => {
  const t0 = Date.now();
  while (!replies.has(id)) {
    if (Date.now() - t0 > ms) throw new Error('timeout waiting for id ' + id);
    await new Promise((r) => setTimeout(r, 50));
  }
  return replies.get(id);
};

console.log(`MCP stdio 验证 → ${exe}`);
send({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2024-11-05', capabilities: {}, clientInfo: { name: 'verify', version: '0' } } });
const init = await wait(1);
ok(init.result?.protocolVersion === '2024-11-05' && init.result.serverInfo.name === 'music-composer-iii', `initialize → ${init.result?.serverInfo?.name} ${init.result?.serverInfo?.version} proto ${init.result?.protocolVersion}`);
send({ jsonrpc: '2.0', method: 'notifications/initialized' });
send({ jsonrpc: '2.0', id: 2, method: 'tools/list' });
const list = await wait(2);
ok(list.result?.tools?.length >= 19 && list.result.tools[0].inputSchema, `tools/list → ${list.result?.tools?.length} 个工具`);
send({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'music_timbres', arguments: { is_drum: true } } });
const call = await wait(3);
const parsed = JSON.parse(call.result.content[0].text);
ok(call.result.isError === false && parsed.total > 100 && parsed.items.length === 20, `tools/call music_timbres（鼓）→ ${parsed.total} 个，本页 ${parsed.items.length} 个：${parsed.items.slice(0, 3).map((i) => i.id).join(', ')}`);
send({ jsonrpc: '2.0', id: 4, method: 'nope/method' });
const err = await wait(4);
ok(err.error?.code === -32601, `未知方法 → ${err.error?.code} ${err.error?.message}`);
child.stdin.write('not json\n');
send({ jsonrpc: '2.0', id: 5, method: 'ping' });
const pong = await wait(5);
ok(pong.result && pong.id === 5, `坏行后仍能响应 ping`);
child.stdin.end();
await new Promise((r) => child.on('close', r));
if (!process.argv[3]) rmSync(library, { recursive: true, force: true });
console.log(failures === 0 ? '\n全部通过 ✓' : `\n${failures} 项失败 ✗`);
process.exit(failures === 0 ? 0 : 1);

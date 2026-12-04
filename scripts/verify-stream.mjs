// Music Composer III — 事件流（SSE）与实时贴谱验证
// 用一个 mock 模型跑「音轨编辑」，确认 /api/agent/jobs/{id}/stream 会推送 assistant / tool_call / edit 事件。
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const exe = process.argv[2] || 'target/debug/music-composer-iii.exe';
let failures = 0;
const ok = (c, m) => { console.log((c ? '  ✓ ' : '  ✗ ') + m); if (!c) failures++; };

let round = 0;
const requests = [];
function sse(res, chunks) {
  res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
  for (const c of chunks) res.write(`data: ${JSON.stringify(c)}\n\n`);
  res.write('data: [DONE]\n\n');
  res.end();
}

const mock = createServer(async (req, res) => {
  let raw = '';
  for await (const c of req) raw += c;
  const body = JSON.parse(raw || '{}');
  requests.push(body);
  const toolCalls = (body.messages || []).filter((m) => m.role === 'assistant' && Array.isArray(m.tool_calls) && m.tool_calls.length).length;
  const streaming = body.stream === true;
  const reasoning = (text) => ({ choices: [{ index: 0, delta: { reasoning_content: text } }] });
  const delta = (d) => ({ choices: [{ index: 0, delta: d }] });
  if (streaming) {
    if (toolCalls === 0) {
      const args = JSON.stringify({ project_id: globalThis.pid, track_id: globalThis.track });
      sse(res, [
        { model: 'mock-stream', ...reasoning('先读一下这条轨…') },
        reasoning('确认音轨 id 后再改写。'),
        delta({ tool_calls: [{ index: 0, id: 'c1', function: { name: 'music_projects', arguments: args.slice(0, 12) } }] }),
        delta({ tool_calls: [{ index: 0, function: { arguments: args.slice(12) } }] }),
      ]);
    } else if (toolCalls === 1) {
      const args = JSON.stringify({ project_id: globalThis.pid, preset: 'warm', save: false });
      sse(res, [
        reasoning('按 warm 预设处理，不需要保存标志——内核会补。'),
        delta({ tool_calls: [{ index: 0, id: 'c2', function: { name: 'music_polish', arguments: args } }] }),
      ]);
    } else {
      sse(res, [reasoning('已经完成，可以收尾了。'), delta({ content: '已经温柔地调过了。' })]);
    }
    return;
  }
  let message;
  if (toolCalls === 0) {
    message = { role: 'assistant', content: null, tool_calls: [{ id: 'c1', type: 'function', function: { name: 'music_projects', arguments: JSON.stringify({ project_id: globalThis.pid, track_id: globalThis.track }) } }] };
  } else if (toolCalls === 1) {
    message = { role: 'assistant', content: null, tool_calls: [{ id: 'c2', type: 'function', function: { name: 'music_polish', arguments: JSON.stringify({ project_id: globalThis.pid, preset: 'warm', save: false }) } }] };
  } else {
    message = { role: 'assistant', content: '已经温柔地调过了。' };
  }
  round++;
  res.writeHead(200, { 'content-type': 'application/json' });
  res.end(JSON.stringify({ model: 'mock-stream', choices: [{ index: 0, message }] }));
});
await new Promise((r) => mock.listen(0, '127.0.0.1', r));
const mockUrl = `http://127.0.0.1:${mock.address().port}`;

const library = mkdtempSync(join(tmpdir(), 'mc3-stream-'));
const child = spawn(exe, ['serve', '--port', '0', '--library', library, '--no-browser', '--llm-endpoint', `${mockUrl}/v1`, '--llm-model', 'mock-stream'], { stdio: ['ignore', 'pipe', 'pipe'] });
let stdout = '';
child.stdout.on('data', (d) => (stdout += d.toString('utf8')));
const base = await new Promise((resolve, reject) => {
  const t0 = Date.now();
  const tick = () => {
    const m = /(http:\/\/127\.0\.0\.1:\d+)\//.exec(stdout);
    if (m) return resolve(m[1]);
    if (Date.now() - t0 > 15000) return reject(new Error('主机启动超时：' + stdout));
    setTimeout(tick, 100);
  };
  tick();
});
console.log('事件流验证 → ' + base);

const api = async (p, opt = {}) => {
  const r = await fetch(base + p, { method: opt.method || 'GET', headers: opt.body ? { 'content-type': 'application/json' } : {}, body: opt.body ? JSON.stringify(opt.body) : undefined });
  const t = await r.text();
  try { return JSON.parse(t); } catch { return t; }
};

try {
  // 建一个 4 小节工程
  const project = { name: '流式测试', bpm: 120, timeSig: [4, 4], key: 0, scale: 'major', master: 0.8, loop: { on: false, start: 0, end: 0 }, tracks: [{ id: 't1', name: '旋律', inst: 'piano', color: '#6e8bff', vol: 0.8, pan: 0, rev: 0.2, dly: 0, mute: false, solo: false, clips: [{ id: 'c1', name: 'A', start: 0, len: 1920, notes: [{ id: 'n1', p: 60, s: 0, l: 480, v: 100 }, { id: 'n2', p: 64, s: 480, l: 480, v: 100 }] }] }] };
  const created = await api('/api/project', { method: 'PUT', body: { project } });
  const pid = created.project_id;
  globalThis.pid = pid;
  const proj = await api('/api/project?project_id=' + encodeURIComponent(pid));
  globalThis.track = proj.project.tracks[0].id;

  const run = await api('/api/agent/run', { method: 'POST', body: { mode: 'polish', project_id: pid, brief: '温柔一点', use_llm: true, permission: 'bypass' } });
  const jobId = run.job_id;
  ok(!!jobId, `任务已提交：${jobId}`);

  // 订阅 SSE
  const events = [];
  const ctrl = new AbortController();
  const resp = await fetch(`${base}/api/agent/jobs/${jobId}/stream`, { signal: ctrl.signal, headers: { accept: 'text/event-stream' } });
  ok(resp.ok, 'SSE 连接建立');
  const reader = resp.body.getReader();
  const decoder = new TextDecoder();
  let buf = '';
  const deadline = Date.now() + 30000;
  while (Date.now() < deadline) {
    const { value, done } = await reader.read();
    if (done) break;
    buf += decoder.decode(value, { stream: true });
    let idx;
    while ((idx = buf.indexOf('\n\n')) >= 0) {
      const chunk = buf.slice(0, idx);
      buf = buf.slice(idx + 2);
      const evLine = chunk.split('\n').find((l) => l.startsWith('event:'));
      const dataLine = chunk.split('\n').find((l) => l.startsWith('data:'));
      if (!dataLine) continue;
      const type = evLine ? evLine.slice(6).trim() : 'message';
      let data = null;
      try { data = JSON.parse(dataLine.slice(5).trim()); } catch { data = null; }
      events.push({ type, data });
      if (type === 'done') { ctrl.abort(); break; }
    }
    if (events.some((e) => e.type === 'done')) break;
  }
  ctrl.abort();

  const steps = events.filter((e) => e.type === 'progress').map((e) => e.data && e.data.step).filter(Boolean);
  ok(events.length >= 3, `收到 ${events.length} 条 SSE 事件`);
  ok(steps.some((s) => s.type === 'assistant'), '有模型文本事件');
  ok(steps.some((s) => s.type === 'tool_call'), '有工具调用事件：' + [...new Set(steps.filter((s) => s.type === 'tool_call').map((s) => s.tool))].join(', '));
  const edits = steps.filter((s) => s.type === 'edit');
  ok(edits.length >= 1, `有乐谱编辑事件（${edits.length} 次，版本 ${edits[0] && edits[0].version_id}）`);
  ok(!!(edits[0] && edits[0].tracks && edits[0].tracks.length), '编辑事件带音轨快照：' + (edits[0] && edits[0].tracks ? edits[0].tracks.map((t) => t.name).join('/') : ''));
  ok(events.some((e) => e.type === 'done'), '收到 done 事件');
  ok(steps.some((s) => s.type === 'thinking_delta'), '有流式思考增量事件');
  ok(steps.some((s) => s.type === 'text_delta'), '有流式正文增量事件');
  ok(requests.some((b) => b.stream === true), '请求使用了 stream: true');
  const job = await api('/api/agent/jobs/' + jobId);
  ok(job.status === 'succeeded', `任务终态 ${job.status}`);
} finally {
  child.kill();
  mock.close();
  await new Promise((r) => setTimeout(r, 300));
  rmSync(library, { recursive: true, force: true });
}

console.log(failures === 0 ? '\n全部通过 ✓' : `\n${failures} 项失败 ✗`);
process.exit(failures === 0 ? 0 : 1);

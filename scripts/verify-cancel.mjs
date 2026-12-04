// Music Composer III — 停止 / 无响应判定 / 思考强度 验证（Node 18+，无依赖）
// 复现并验证修复：music_edit_track(use_llm=true) 在工具里同步跑嵌套模型循环时，模型网关「收下请求但永远不回」，
// 旧版本会把内核线程卡死在工具里、点「停止」无效；现在取消会传播到嵌套任务，连续 N 秒没有输出也会判定卡住。
// 用法：node scripts/verify-cancel.mjs [exe]
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const exe = process.argv[2] || 'target/debug/music-composer-iii.exe';
let failures = 0;
const ok = (c, m) => { console.log((c ? '  ✓ ' : '  ✗ ') + m); if (!c) failures++; };

const state = { pid: '', track: '', requests: [], nestedHits: 0, hangNested: true, rejectEffort: false };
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
  state.requests.push(body);
  if (state.rejectEffort && body.reasoning_effort) {
    res.writeHead(400, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ error: { message: 'Unrecognized request argument supplied: reasoning_effort' } }));
    return;
  }
  const toolCalls = (body.messages || []).filter((m) => m.role === 'assistant' && Array.isArray(m.tool_calls) && m.tool_calls.length).length;
  const hasToolResult = (body.messages || []).some((m) => m.role === 'tool');
  const streaming = body.stream === true;
  // 嵌套循环（Router）的请求：没有工具结果、也不是本轮第一条（第一条是外层内核的首次请求）→ 模拟网关收下后永远不回
  if (!hasToolResult && toolCalls === 0) {
    state.plain = (state.plain || 0) + 1;
    if (state.plain >= 2 && state.hangNested) {
      state.nestedHits++;
      state.requests.push({ stream: streaming, nested: true, hung: true });
      return; // 保持连接，什么都不发
    }
  }
  if (toolCalls === 0) {
    const args = JSON.stringify({ project_id: state.pid, track_id: state.track, instruction: '请重写这段并加一些经过音', use_llm: true });
    if (streaming) {
      sse(res, [
        { model: 'mock-cancel', choices: [{ index: 0, delta: { reasoning_content: '这条编辑交给大模型来做…' } }] },
        { choices: [{ index: 0, delta: { tool_calls: [{ index: 0, id: 'c1', function: { name: 'music_edit_track', arguments: args } }] } }] },
      ]);
    } else {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ model: 'mock-cancel', choices: [{ index: 0, message: { role: 'assistant', content: null, tool_calls: [{ id: 'c1', type: 'function', function: { name: 'music_edit_track', arguments: args } }] } }] }));
    }
  } else {
    const text = '已经处理好了。';
    if (streaming) sse(res, [{ model: 'mock-cancel', choices: [{ index: 0, delta: { content: text } }] }]);
    else {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ model: 'mock-cancel', choices: [{ index: 0, message: { role: 'assistant', content: text } }] }));
    }
  }
});
await new Promise((r) => mock.listen(0, '127.0.0.1', r));
const mockUrl = `http://127.0.0.1:${mock.address().port}`;

const library = mkdtempSync(join(tmpdir(), 'mc3-cancel-'));
const child = spawn(exe, ['serve', '--port', '0', '--library', library, '--no-browser', '--llm-endpoint', `${mockUrl}/v1`, '--llm-model', 'mock-cancel'], { stdio: ['ignore', 'pipe', 'pipe'] });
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
console.log('停止 / 无响应 / 思考强度验证 → ' + base);
const api = async (p, opt = {}) => {
  const r = await fetch(base + p, { method: opt.method || 'GET', headers: opt.body ? { 'content-type': 'application/json' } : {}, body: opt.body ? JSON.stringify(opt.body) : undefined });
  const t = await r.text();
  try { return JSON.parse(t); } catch { return t; }
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function waitJob(id, pred, timeoutMs) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    const j = await api('/api/agent/jobs/' + id);
    if (pred(j)) return j;
    await sleep(100);
  }
  return null;
}
async function nestedJob(notId) {
  const list = await api('/api/agent/jobs');
  const jobs = Array.isArray(list) ? list : list.jobs || [];
  return jobs.find((j) => j.meta && j.meta.nested && j.job_id !== notId) || null;
}

try {
  const project = { name: '取消测试', bpm: 120, timeSig: [4, 4], key: 0, scale: 'major', master: 0.8, loop: { on: false, start: 0, end: 0 }, tracks: [{ id: 't1', name: '旋律', inst: 'piano', color: '#6e8bff', vol: 0.8, pan: 0, rev: 0.2, dly: 0, mute: false, solo: false, clips: [{ id: 'c1', name: 'A', start: 0, len: 1920, notes: [{ id: 'n1', p: 60, s: 0, l: 480, v: 100 }, { id: 'n2', p: 64, s: 480, l: 480, v: 100 }] }] }] };
  const created = await api('/api/project', { method: 'PUT', body: { project } });
  state.pid = created.project_id;
  const proj = await api('/api/project?project_id=' + encodeURIComponent(state.pid));
  state.track = proj.project.tracks[0].id;

  // ---- 1) 嵌套模型编辑卡住时点「停止」：父子任务都要在 1 秒内变成 cancelled ----
  const run1 = await api('/api/agent/run', { method: 'POST', body: { mode: 'edit_track', project_id: state.pid, track_ids: [state.track], brief: '请调整乐句的呼吸感，让它更有张力', use_llm: true, permission: 'bypass' } });
  ok(!!run1.job_id, `任务已提交：${run1.job_id}`);
  const t0 = Date.now();
  let nested = null;
  while (Date.now() - t0 < 15000 && !nested) { nested = await nestedJob(run1.job_id); if (!nested) await sleep(150); }
  ok(!!nested, `内核调用了 music_edit_track(use_llm=true)，嵌套任务已出现：${nested && nested.job_id}（网关收下请求后不回）`);
  await sleep(1500);
  const stillRunning = (await api('/api/agent/jobs/' + run1.job_id)).status === 'running';
  ok(stillRunning, '取消前任务仍在运行（正在等嵌套模型循环）');
  const tc = Date.now();
  await api('/api/agent/jobs/' + run1.job_id + '/cancel', { method: 'POST' });
  const outer = await waitJob(run1.job_id, (j) => j.status !== 'running', 3000);
  const inner = nested ? await waitJob(nested.job_id, (j) => j.status !== 'running', 3000) : null;
  const cancelMs = Date.now() - tc;
  ok(outer && outer.status === 'cancelled', `点「停止」后外层任务 ${outer ? outer.status : '仍在运行'}（${cancelMs} ms）`);
  ok(inner && inner.status === 'cancelled', `嵌套任务随父任务一起取消：${inner ? inner.status : '仍在运行'}`);
  ok(cancelMs < 1500, `取消在 1.5 秒内生效（${cancelMs} ms）`);

  // ---- 2) 不点停止：连续 N 秒没有任何输出 → 判定无响应，任务失败并说明原因 ----
  const set = await api('/api/settings', { method: 'PUT', body: { llm: { stall_secs: 30 } } });
  ok(set && set.llm && set.llm.stall_secs === 30, '无响应判定设为 30 秒（设置里的最小值）');
  state.requests.length = 0;
  const run2 = await api('/api/agent/run', { method: 'POST', body: { mode: 'edit_track', project_id: state.pid, track_ids: [state.track], brief: '请调整乐句的呼吸感，让它更有张力', use_llm: true, permission: 'bypass' } });
  const t2 = Date.now();
  // 网关一个字节都不回 → 还没等到第一个输出，判定放宽到 2 倍（60 秒）
  const j2 = await waitJob(run2.job_id, (j) => j.status !== 'running', 90000);
  const stallMs = Date.now() - t2;
  ok(j2 && j2.status === 'failed' && /无响应/.test(j2.error || ''), `网关收下请求后不回：没有任何输出 → 判定无响应并结束（${j2 ? j2.status : '仍在运行'}，${stallMs} ms：${(j2 && j2.error || '').slice(0, 70)}）`);
  ok(j2 && stallMs < 80000, '无响应判定在 2 倍阈值内触发');
  const nested2 = await nestedJob(run2.job_id);
  const nestedFull = nested2 ? await api('/api/agent/jobs/' + nested2.job_id) : null;
  const heartbeat = ((nestedFull && nestedFull.progress) || []).concat((j2 && j2.progress) || []).some((p) => /等待模型响应中/.test(p.message || ''));
  ok(heartbeat, '等待期间面板能看到「等待模型响应中…」心跳');
  const nestedReqs = state.requests.filter((r) => r && r.nested && r.hung);
  ok(nestedReqs.length >= 1 && nestedReqs[0].stream === true, `嵌套模型编辑走的是流式请求（有增量可观察，${nestedReqs.length} 次）`);
  state.hangNested = false;

  // ---- 3) 思考强度：按协议写进请求；网关 400 时自动去掉重试 ----
  state.rejectEffort = false;
  await api('/api/settings', { method: 'PUT', body: { llm: { stall_secs: 300, reasoning_effort: 'high' } } });
  const llm = await api('/api/llm');
  ok(llm.reasoning_effort === 'high', '设置里思考强度 = high');
  state.hangNested = false;
  state.requests.length = 0;
  const run4 = await api('/api/agent/run', { method: 'POST', body: { mode: 'polish', project_id: state.pid, brief: '温柔一点', use_llm: true, permission: 'read-only' } });
  const j4 = await waitJob(run4.job_id, (j) => j.status !== 'running', 15000);
  const reqsWithEffort = state.requests.filter((r) => r && r.reasoning_effort === 'high');
  ok(reqsWithEffort.length >= 1, `openai-completions 请求带 reasoning_effort=high（${reqsWithEffort.length} 次）`);
  ok(j4 && j4.status === 'failed', `read-only 下写操作仍被拒：${j4 && j4.status}`);
  // 网关 400：去掉字段重试
  state.requests.length = 0;
  state.rejectEffort = true;
  mock.removeAllListeners('request');
  let rejectedOnce = 0;
  mock.on('request', (req, res) => {
    req.resume();
    if (rejectedOnce === 0) { rejectedOnce++; state.requests.push({ rejected: true }); res.writeHead(400, { 'content-type': 'application/json' }); res.end(JSON.stringify({ error: { message: 'Unrecognized request argument supplied: reasoning_effort' } })); return; }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ model: 'mock-cancel', choices: [{ index: 0, message: { role: 'assistant', content: '好了。' } }] }));
  });
  const run5 = await api('/api/agent/run', { method: 'POST', body: { mode: 'polish', project_id: state.pid, brief: '随便改改', use_llm: true, permission: 'read-only' } });
  const j5 = await waitJob(run5.job_id, (j) => j.status !== 'running', 15000);
  ok(j5 && j5.status === 'failed' && !/HTTP 400/.test(j5.error || ''), `网关不认 reasoning_effort（400）时自动去掉重试：${(j5 && j5.error || '').slice(0, 60)}`);
  ok(rejectedOnce === 1, '只被拒绝一次就重试成功');
} catch (e) {
  ok(false, '异常：' + (e && e.stack || e));
} finally {
  child.kill();
  mock.close();
  rmSync(library, { recursive: true, force: true });
}
console.log(failures ? `\n${failures} 项失败 ✗` : '\n全部通过 ✓');
process.exit(failures ? 1 : 0);

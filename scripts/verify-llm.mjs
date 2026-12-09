// Music Composer III — 大模型路由端到端验证（不需要真实 API Key）
//
// 做法：脚本内起一个 OpenAI 兼容 mock（/v1/chat/completions），再用 --llm-endpoint 指向它启动主机，
//       用「脚本化的工具调用」验证三种模式的模型路由、工具循环、模式约束守卫与回滚。
//
// 用法：node scripts/verify-llm.mjs [exePath]      默认 target/debug/music-composer-iii.exe
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const exe = process.argv[2] || 'target/debug/music-composer-iii.exe';
let failures = 0;
const ok = (c, m) => { console.log((c ? '  ✓ ' : '  ✗ ') + m); if (!c) failures++; };

/* ---------------- mock LLM ---------------- */
let responder = () => finalText('完成。');
const requests = [];
const mock = createServer(async (req, res) => {
  if (!req.url.startsWith('/v1/chat/completions')) {
    res.writeHead(404).end('{}');
    return;
  }
  let raw = '';
  for await (const chunk of req) raw += chunk;
  let body = {};
  try { body = JSON.parse(raw); } catch {}
  requests.push({ url: req.url, auth: req.headers.authorization, body });
  let out;
  try { out = await responder(body); } catch (e) { out = { error: { message: String(e) } }; }
  // 流式请求（内核默认 stream: true）：把同一条 message 拆成 SSE 增量
  if (body.stream === true) {
    res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
    const send = (delta) => res.write(`data: ${JSON.stringify({ model: 'mock-model', choices: [{ index: 0, delta }] })}\n\n`);
    if (out.reasoning_content) send({ reasoning_content: out.reasoning_content });
    if (out.content) {
      for (const piece of String(out.content).match(/[\s\S]{1,6}/g) || []) send({ content: piece });
    }
    (out.tool_calls || []).forEach((call, i) => {
      const args = call.function.arguments || '{}';
      send({ tool_calls: [{ index: i, id: call.id, function: { name: call.function.name, arguments: args.slice(0, 16) } }] });
      for (const piece of args.slice(16).match(/[\s\S]{1,40}/g) || []) send({ tool_calls: [{ index: i, function: { arguments: piece } }] });
    });
    res.write('data: [DONE]\n\n');
    res.end();
    return;
  }
  res.writeHead(200, { 'content-type': 'application/json' });
  res.end(JSON.stringify({ id: 'chatcmpl-mock', object: 'chat.completion', model: 'mock-model', choices: [{ index: 0, message: out, finish_reason: out.tool_calls ? 'tool_calls' : 'stop' }], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } }));
});
await new Promise((r) => mock.listen(0, '127.0.0.1', r));
const mockPort = mock.address().port;
const mockUrl = `http://127.0.0.1:${mockPort}`;

function finalText(text) { return { role: 'assistant', content: text }; }
function toolCall(name, args) {
  return { role: 'assistant', content: null, tool_calls: [{ id: 'call_' + name + '_' + Math.random().toString(36).slice(2, 7), type: 'function', function: { name, arguments: JSON.stringify(args) } }] };
}
/** 请求里已经有几轮 assistant tool_calls */
const rounds = (body) => (body.messages || []).filter((m) => m.role === 'assistant' && Array.isArray(m.tool_calls) && m.tool_calls.length).length;
const toolResults = (body) => (body.messages || []).filter((m) => m.role === 'tool').map((m) => { try { return JSON.parse(m.content); } catch { return { raw: m.content }; } });

/* ---------------- 启动主机 ---------------- */
const library = mkdtempSync(join(tmpdir(), 'mc3-llm-'));
const child = spawn(exe, ['serve', '--port', '0', '--library', library, '--no-browser', '--llm-endpoint', `${mockUrl}/v1`, '--llm-model', 'mock-model'], { stdio: ['ignore', 'pipe', 'pipe'] });
let stdout = '';
child.stdout.on('data', (d) => (stdout += d.toString('utf8')));
child.stderr.on('data', (d) => process.stderr.write(d));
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
console.log('大模型路由验证 → ' + base + '（mock ' + mockUrl + '）');

async function api(path, { method = 'GET', body, raw } = {}) {
  const res = await fetch(base + path, { method, headers: body || raw ? { 'content-type': 'application/json' } : {}, body: raw || (body === undefined ? undefined : JSON.stringify(body)) });
  const text = await res.text();
  let json = null;
  try { json = JSON.parse(text); } catch {}
  return { status: res.status, json, text };
}
async function waitJob(id, timeoutMs = 60000) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    const r = await api('/api/agent/jobs/' + id);
    if (['succeeded', 'failed', 'cancelled'].includes(r.json.status)) return r.json;
    await new Promise((r2) => setTimeout(r2, 200));
  }
  throw new Error('任务超时 ' + id);
}

try {
  const st = await api('/api/status');
  ok(st.json.llm.configured === true && st.json.llm.model === 'mock-model', `命令行覆盖大模型配置：${st.json.llm.model} @ ${st.json.llm.endpoint}`);

  // 1) 独立作曲（模型调用 music_compose，再收尾）
  responder = (body) => {
    if (rounds(body) === 0) return toolCall('music_compose', { spec: { style: 'jazz', bars: 8, title: 'Mock 爵士' }, save: true });
    return finalText('八小节爵士小品已完成：钢琴三重奏编制，含鼓与低音。');
  };
  const r1 = await api('/api/agent/run', { method: 'POST', body: { mode: 'compose', brief: '写一首八小节的爵士小品', use_llm: true } });
  const j1 = await waitJob(r1.json.job_id);
  ok(j1.status === 'succeeded', `作曲（模型）任务 ${j1.status}${j1.error ? '：' + String(j1.error).slice(0, 200) : ''}`);
  ok(j1.result?.llm_used === true && j1.result.llm_steps?.length >= 1, `模型调用工具 ${j1.result?.llm_steps?.length} 步：${(j1.result?.llm_steps || []).map((s) => s.tool).join(' → ')}`);
  ok(j1.result?.project?.tracks?.length >= 3, `生成 ${j1.result?.project?.tracks?.length} 轨、${j1.result?.note_count} 音`);
  ok(requests.at(0)?.body?.tools?.length >= 10 && requests[0].body.model === 'mock-model', `请求带 ${requests.at(0)?.body?.tools?.length} 个工具定义`);
  const sys = requests[0].body.messages[0];
  ok(sys.role === 'system' && /Music Composer/.test(sys.content), '系统提示词来自 prompts/core.md');
  const pid = j1.result.project_id;

  // 2) 辅助润色（模型先读工程，再润色）
  responder = (body) => {
    const rs = rounds(body);
    if (rs === 0) return toolCall('music_projects', { project_id: pid });
    if (rs === 1) return toolCall('music_polish', { project_id: pid, preset: 'warm', save: true });
    return finalText('已加入温和润色：人性化起音、整体加一点混响。');
  };
  const r2 = await api('/api/agent/run', { method: 'POST', body: { mode: 'polish', project_id: pid, brief: '温柔一点', use_llm: true } });
  const j2 = await waitJob(r2.json.job_id);
  ok(j2.status === 'succeeded' && j2.result.llm_steps.length >= 2, `润色（模型）${j2.status}，${j2.result?.llm_steps?.length} 步：${(j2.result?.llm_steps || []).map((s) => s.tool).join(' → ')}`);
  ok((j2.result?.changes?.replace_tracks?.length || 0) + (j2.result?.changes?.add_tracks?.length || 0) >= 1, '润色产生变更集');

  // 3) 指定音轨编辑：先合法改写，再试越界（保全守卫）
  // 3) 指定音轨编辑：模型先读谱（music_projects → score），改写目标轨后再提交
  const projInfo = await api('/api/project?project_id=' + pid);
  const target = projInfo.json.project.tracks[0].id;
  const foreign = projInfo.json.project.tracks[1].id;
  /** 从上一个 tool 结果里取 score 中某轨的完整对象（模拟模型读谱后的改写） */
  const scoreTrackOf = (body, trackId, patch) => {
    const results = toolResults(body);
    for (const r of results) {
      const score = r.score || r.result?.score;
      const t = (score?.tracks || []).find((x) => String(x.id) === String(trackId));
      if (t) return { ...t, ...patch };
    }
    return null;
  };
  responder = (body) => {
    const rs = rounds(body);
    if (rs === 0) return toolCall('music_projects', { project_id: pid, track_id: target });
    if (rs === 1) {
      const t = scoreTrackOf(body, target, { name: '旋律（长笛）', instrument_id: 'flute' });
      if (!t) console.error('MC3_DEBUG tool results:', JSON.stringify(toolResults(body)).slice(0, 900));
      if (t) return toolCall('music_put_track', { project_id: pid, track: t });
      return finalText('没读到谱。');
    }
    return finalText('目标音轨已换成长笛。');
  };
  const r3 = await api('/api/agent/run', { method: 'POST', body: { mode: 'edit_track', project_id: pid, track_ids: [target], brief: '换成长笛', use_llm: true } });
  const j3 = await waitJob(r3.json.job_id);
  if (j3.status !== 'succeeded') console.error('J3 PROGRESS:\n' + (j3.progress || []).map((p) => '  ' + p.level + ' ' + p.message).join('\n'));
  ok(j3.status === 'succeeded' && j3.result.changes.replace_tracks.length === 1 && j3.result.changes.replace_tracks[0].id === target, `音轨编辑（模型）：${j3.result?.summary || j3.error}`);
  ok(j3.result.project.tracks.find((t) => t.id === target).inst === 'flute', '目标轨换成长笛，其他轨未动');

  // 越界：模型改另一条轨 → 守卫拦截、工程不变
  // （指令必须是本地解析器执行不了的：简单编辑（换音色 / 移调 / 重写…）模式下内核按设计不提供 music_put_track）
  const beforeVersion = j3.result.version_id;
  responder = (body) => {
    const rs = rounds(body);
    // 读一条非目标轨（读是允许的），再试图写它
    if (rs === 0) return toolCall('music_projects', { project_id: pid, track_id: foreign });
    if (rs === 1) {
      const t = scoreTrackOf(body, foreign, { instrument_id: 'strings' });
      if (!t) console.error('MC3_DEBUG rogue:', JSON.stringify(toolResults(body)).slice(0, 600));
      if (t) return toolCall('music_put_track', { project_id: pid, track: t });
      return finalText('没读到谱。');
    }
    return finalText('改的是另一条轨。');
  };
  const r4 = await api('/api/agent/run', { method: 'POST', body: { mode: 'edit_track', project_id: pid, track_ids: [target], brief: '请调整乐句的呼吸感，让它更有张力', use_llm: true } });
  const j4 = await waitJob(r4.json.job_id);
  ok(j4.status === 'failed' && /非目标音轨|已拦截|回滚/.test(j4.error || ''), `越界修改被拒：${(j4.error || '').slice(0, 70)}`);
  const cur = (await api('/api/project?project_id=' + pid)).json;
  ok(cur.version_id === beforeVersion, `版本未变动（${cur.version_id}）`);

  // 4) 守卫拦截会写进任务日志，且错误回填给模型
  const guardSteps = (await api('/api/agent/jobs/' + r4.json.job_id)).json.progress || [];
  ok(guardSteps.some((p) => /拦截越界调用/.test(p.message || '')), '守卫拦截记录：' + (guardSteps.find((p) => /拦截越界调用/.test(p.message || ''))?.message || '无'));

  // 5) 长轨分段改写（曾经的失败：134 小节的和弦轨被整个省略，模型「请用户提供 JSON」后放弃）
  //    现在单轨读取自动开窗（bars_returned / next_bars），模型按 bars 分段 music_put_track，其余小节原样保留
  {
    const notes = [];
    for (let b = 0; b < 40; b++) for (let k = 0; k < 6; k++) notes.push({ id: `n${b}_${k}`, p: 60 + k, s: (b * 4 * 2 + k) * 240, l: 240, v: 100 });
    const longProj = { name: '长轨测试', bpm: 120, timeSig: [4, 4], key: 0, scale: 'major', master: 0.8, loop: { on: false, start: 0, end: 0 }, tracks: [{ id: 'chords', name: '和弦', inst: 'piano', color: '#6e8bff', vol: 0.8, pan: 0, rev: 0.2, dly: 0, mute: false, solo: false, clips: [{ id: 'c1', name: 'A', start: 0, len: 40 * 1920, notes }] }] };
    const made = await api('/api/project', { method: 'PUT', body: { project: longProj } });
    const lpid = made.json.project_id;
    const newEvents = Array.from({ length: 8 }, (_, i) => ({ id: `x${i}`, start: i, duration: 1, pitch: 72, velocity: 0.8 }));
    let sawWindow = null;
    responder = (body) => {
      const rs = rounds(body);
      if (rs === 0) return toolCall('music_projects', { project_id: lpid, track_id: 'chords' });
      if (rs === 1) {
        const r = toolResults(body)[0] || {};
        sawWindow = r;
        return toolCall('music_put_track', { project_id: lpid, track: { id: 'chords', events: newEvents }, bars: [1, 8] });
      }
      return finalText('已分段改写第 1–8 小节。');
    };
    const rl = await api('/api/agent/run', { method: 'POST', body: { mode: 'edit_track', project_id: lpid, track_ids: ['chords'], brief: '把第 1–8 小节的和弦改写一下', use_llm: true, permission: 'bypass' } });
    const jl = await waitJob(rl.json.job_id);
    ok(jl.status === 'succeeded', `长轨编辑任务 ${jl.status}：${(jl.error || '').slice(0, 80)}`);
    ok(sawWindow && Array.isArray(sawWindow.bars_returned) && sawWindow.bars_returned[0] === 1 && sawWindow.events_returned < sawWindow.total_events, `单轨读取自动开窗：第 ${sawWindow?.bars_returned?.join('–')} 小节 ${sawWindow?.events_returned}/${sawWindow?.total_events} 个音符，next_bars=${JSON.stringify(sawWindow?.next_bars)}`);
    ok(sawWindow && sawWindow.score && Array.isArray(sawWindow.score.tracks) && sawWindow.score.tracks[0].events.length === sawWindow.events_returned, '工具结果里的乐谱明细完整到达模型（没有被省略）');
    const after = (await api('/api/project?project_id=' + lpid)).json.project;
    const tr = after.tracks.find((t) => String(t.id) === 'chords');
    const allNotes = tr.clips.flatMap((c) => c.notes);
    const inRange = tr.clips.flatMap((c) => c.notes).filter((n) => n.s < 8 * 1920);
    const outside = tr.clips.flatMap((c) => c.notes).filter((n) => n.s >= 8 * 1920);
    ok(inRange.length === 8 && inRange.every((n) => n.p === 72), `第 1–8 小节换成 ${inRange.length} 个新音符`);
    ok(outside.length === 40 * 6 - 8 * 6 && outside.every((n) => n.p < 72), `其余小节 ${outside.length} 个音符原样保留`);
  }

  /* ---- 6) 与 DSH 同款的模型目录 ---- */
  const models = (await api('/api/models')).json;
  ok(models.providers.length >= 30, `模型目录：${models.providers.length} 个 provider / ${models.providers.reduce((n, p) => n + p.models.length, 0)} 个模型`);
  ok(Array.isArray(models.dsh.providers) && models.dsh.providers.length >= 1, `已叠加本机 DSH 配置：${models.dsh.providers.join(', ')}`);
  const ustc = models.providers.find((p) => p.id === 'ustc');
  ok(!!ustc && ustc.source === 'dsh' && ustc.models.length >= 5, `ustc（来自 DSH）：${ustc?.models.length} 个模型 @ ${ustc?.baseUrl}`);
  const deepseek = models.providers.find((p) => p.id === 'deepseek');
  ok(!!deepseek && deepseek.env.includes('DEEPSEEK_API_KEY') && deepseek.models.length >= 1, `内置 deepseek：${deepseek?.models.length} 个模型，读 ${deepseek?.env.join('/')}`);
  const keyed = models.providers.filter((p) => p.keyed).length;
  ok(keyed >= 1, `${keyed} 个 provider 已具备 Key（环境变量或 DSH 凭据）`);
  const apis = new Set(models.providers.flatMap((p) => p.models.map((m) => m.api)));
  ok(['openai-completions', 'anthropic-messages', 'google-generative-ai', 'openai-responses'].every((a) => apis.has(a)), '四种接口都有可用模型');
  // 只写 provider / model，就应从目录解析出 baseUrl 与接口
  await api('/api/settings', { method: 'PUT', body: { llm: { provider: 'deepseek', api: '', endpoint: '', model: 'deepseek-flash' } } });
  const resolved = (await api('/api/settings')).json.llm;
  ok(resolved.resolved.base.includes('deepseek.com') && resolved.resolved.api === 'openai-completions', `按 provider 解析：${resolved.resolved.api} → ${resolved.resolved.base}`);

  /* ---- 7) 另外三种线上协议（Anthropic / Google / Responses）---- */
  // 四种协议现在都走流式：mock 对 stream 请求回各自协议的 SSE，非流式回整段 JSON
  const startMock = async (handler, sse) => {
    const seen = [];
    const srv = createServer(async (req, res) => {
      let raw = '';
      for await (const chunk of req) raw += chunk;
      let body = {};
      try { body = JSON.parse(raw); } catch {}
      seen.push({ url: req.url, headers: req.headers, body });
      let out;
      try { out = await handler(body); } catch (e) { out = { error: { message: String(e) } }; }
      if (body.stream === true || req.url.includes('streamGenerateContent')) {
        res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
        res.end(sse(out));
        return;
      }
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(out));
    });
    await new Promise((r) => srv.listen(0, '127.0.0.1', r));
    return { url: `http://127.0.0.1:${srv.address().port}`, seen, close: () => srv.close() };
  };
  const composeThenFinish = (roundsOf) => (body) => (roundsOf(body) === 0 ? { tool: 'music_compose', args: { spec: { style: 'pop', bars: 4, title: '协议测试' }, save: true } } : { text: '四小节流行小品已完成。' });
  const ev = (type, data) => `event: ${type}\ndata: ${JSON.stringify(data)}\n\n`;

  const protocols = [
    {
      api: 'anthropic-messages',
      rounds: (b) => (b.messages || []).filter((m) => m.role === 'assistant' && (m.content || []).some((c) => c.type === 'tool_use')).length,
      wrap: (r) => (r.tool ? { model: 'mock', content: [{ type: 'tool_use', id: 'tu_1', name: r.tool, input: r.args }], usage: { input_tokens: 9 } } : { model: 'mock', content: [{ type: 'text', text: r.text }] }),
      sse: (w) => {
        let out = ev('message_start', { type: 'message_start', message: { model: w.model, usage: { input_tokens: 9, output_tokens: 1 } } });
        let index = 0;
        for (const block of w.content) {
          if (block.type === 'text') out += ev('content_block_delta', { type: 'content_block_delta', index, delta: { type: 'text_delta', text: block.text } });
          if (block.type === 'tool_use') {
            out += ev('content_block_start', { type: 'content_block_start', index, content_block: { type: 'tool_use', id: block.id, name: block.name, input: {} } });
            out += ev('content_block_delta', { type: 'content_block_delta', index, delta: { type: 'input_json_delta', partial_json: JSON.stringify(block.input) } });
          }
          index++;
        }
        out += ev('message_delta', { type: 'message_delta', delta: { stop_reason: 'end_turn' }, usage: { output_tokens: 5 } });
        out += ev('message_stop', { type: 'message_stop' });
        return out;
      },
      shape: (b) => typeof b.system === 'string' && Array.isArray(b.tools) && b.tools[0]?.input_schema && (b.messages || []).every((m) => m.role !== 'system'),
    },
    {
      api: 'google-generative-ai',
      rounds: (b) => (b.contents || []).filter((c) => c.role === 'model' && (c.parts || []).some((p) => p.functionCall)).length,
      wrap: (r) => (r.tool ? { candidates: [{ content: { parts: [{ functionCall: { name: r.tool, args: r.args } }] } }] } : { candidates: [{ content: { parts: [{ text: r.text }] } }] }),
      sse: (w) => `data: ${JSON.stringify({ ...w, modelVersion: 'mock', usageMetadata: { totalTokenCount: 7 } })}\n\n`,
      shape: (b) => !!b.system_instruction && Array.isArray(b.contents) && b.tools?.[0]?.functionDeclarations?.length > 0,
    },
    {
      api: 'openai-responses',
      rounds: (b) => (b.input || []).filter((i) => i.type === 'function_call').length,
      wrap: (r) => (r.tool
        ? { model: 'mock', output: [{ type: 'function_call', call_id: 'call_r1', name: r.tool, arguments: JSON.stringify(r.args) }] }
        : { model: 'mock', output: [{ type: 'message', content: [{ type: 'output_text', text: r.text }] }] }),
      sse: (w) => {
        let out = '';
        let index = 0;
        for (const item of w.output) {
          if (item.type === 'message') for (const part of item.content) out += ev('response.output_text.delta', { type: 'response.output_text.delta', output_index: index, delta: part.text });
          if (item.type === 'function_call') {
            out += ev('response.output_item.added', { type: 'response.output_item.added', output_index: index, item: { type: 'function_call', call_id: item.call_id, name: item.name, arguments: '' } });
            out += ev('response.function_call_arguments.delta', { type: 'response.function_call_arguments.delta', output_index: index, delta: item.arguments });
          }
          index++;
        }
        out += ev('response.completed', { type: 'response.completed', response: { model: w.model, usage: { input_tokens: 3, output_tokens: 4 } } });
        return out;
      },
      shape: (b) => Array.isArray(b.input) && b.input[0]?.type === 'function_call' || b.input.some?.((i) => i.role === 'system') && b.tools?.[0]?.type === 'function',
    },
  ];
  for (const p of protocols) {
    const mock2 = await startMock((body) => p.wrap(composeThenFinish(p.rounds)(body)), p.sse);
    try {
      await api('/api/settings', { method: 'PUT', body: { llm: { provider: '', api: p.api, endpoint: mock2.url, model: 'mock-model' } } });
      const r = await api('/api/agent/run', { method: 'POST', body: { mode: 'compose', brief: '四小节流行小品', use_llm: true } });
      const j = await waitJob(r.json.job_id);
      const first = mock2.seen[0] || {};
      ok(j.status === 'succeeded' && j.result?.llm_used === true, `${p.api}：任务 ${j.status}，${j.result?.llm_steps?.length} 步`);
      ok(!!first.body && p.shape(first.body), `${p.api}：请求形状正确（${first.url}）`);
      ok(mock2.seen.length >= 2, `${p.api}：工具循环 ${mock2.seen.length} 轮`);
      ok(first.body?.stream === true || String(first.url).includes('streamGenerateContent'), `${p.api}：走流式请求（思考增量可见、无响应判定 5 分钟）`);
    } finally {
      mock2.close();
    }
  }

  /* ---- 7.5) DSH 风格内核：模型忘记 save=true 也能落盘（旧实现会报「没有保存任何修改」） ---- */
  {
    // 指向本地 mock：模型第 1 步读谱、第 2 步润色但不写 save、第 3 步只回文字
    await api('/api/settings', { method: 'PUT', body: { llm: { provider: '', api: 'openai-completions', endpoint: mockUrl + '/v1', model: 'mock-model' } } });
    const proj = (await api('/api/project?project_id=' + pid)).json;
    const targetTrack = proj.project.tracks[0].id;
    responder = (body) => {
      const rs = rounds(body);
      if (rs === 0) return toolCall('music_projects', { project_id: pid, track_id: targetTrack });
      if (rs === 1) return toolCall('music_polish', { project_id: pid, preset: 'warm', track_ids: [targetTrack], save: false });
      return finalText('已经温柔地处理好了。');
    };
    const r = await api('/api/agent/run', { method: 'POST', body: { mode: 'edit_track', project_id: pid, track_ids: [targetTrack], brief: '温柔一点', use_llm: true, permission: 'bypass' } });
    const j = await waitJob(r.json.job_id);
    ok(j.status === 'succeeded', `内核自动补 save：任务 ${j.status}${j.error ? '（' + j.error.slice(0, 60) + '）' : ''}`);
    ok((j.result?.changes?.replace_tracks?.length || 0) >= 1, `模型没写 save 也落盘：改动 ${(j.result?.changes?.replace_tracks?.length || 0)} 轨`);
    const steps = (j.progress || []).filter((p) => p.step && (p.step.type === 'tool_call' || p.step.type === 'edit'));
    ok(steps.some((p) => p.step.type === 'edit'), `事件流里有乐谱编辑事件（${steps.filter((p) => p.step.type === 'edit').length} 次）`);
    ok((j.progress || []).some((p) => /内核/.test(p.message || '')), '任务日志显示 Agent 内核与权限模式');
  }

  /* ---- 7.6) 只读模式：拒绝一切写操作 ---- */
  {
    const before = (await api('/api/project?project_id=' + pid)).json.version_id;
    const r = await api('/api/agent/run', { method: 'POST', body: { mode: 'polish', project_id: pid, brief: '随便改改', use_llm: true, permission: 'read-only' } });
    const j = await waitJob(r.json.job_id);
    const after = (await api('/api/project?project_id=' + pid)).json.version_id;
    ok(j.status === 'failed' && after === before, `read-only 模式下写操作被拒：${(j.error || '').slice(0, 60)}`);
  }
  /* ---- 8) 模型档案：新增 / 切换 / 删除 / 导入（独立于 DSH 的配置） ---- */
  const profs = (await api('/api/llm')).json;
  ok(profs.profiles.length >= 1 && !!profs.active, `模型档案：${profs.profiles.length} 条，当前 ${profs.active}`);
  const added = (await api('/api/llm/profiles', { method: 'POST', body: { provider: 'deepseek', model: 'deepseek-flash', name: '验证档案' } })).json;
  ok(added.active === 'deepseek--deepseek-flash' && added.current.provider === 'deepseek', `新增档案并切换：${added.active}`);
  ok(added.current.api === 'openai-completions' && added.current.base.includes('deepseek.com'), `档案解析出接口与地址：${added.current.api} → ${added.current.base}`);
  const switched = (await api('/api/llm/active', { method: 'POST', body: { profile_id: profs.active } })).json;
  ok(switched.active === profs.active && switched.current.provider === profs.profiles.find((p) => p.id === profs.active).provider, `切回原档案：${switched.active}`);
  const imported = (await api('/api/llm/import-dsh', { method: 'POST' })).json;
  ok(imported.profiles.length >= profs.profiles.length, `从 DSH 导入后 ${imported.profiles.length} 条档案`);
  const removed = (await api('/api/llm/profiles/' + encodeURIComponent('deepseek--deepseek-flash'), { method: 'DELETE' })).json;
  ok(!removed.profiles.some((p) => p.id === 'deepseek--deepseek-flash'), '删除档案生效');
  // 命令行也能切换（脚本化配置已安装的程序）
  await api('/api/llm/active', { method: 'POST', body: { profile_id: imported.active || imported.profiles[0].id } });
  // 5) 未配置大模型：明确告警并回退本地引擎（离线可用）
  await api('/api/settings', { method: 'PUT', body: { llm: { provider: '', api: '', endpoint: '', model: '' } } });
  const r5 = await api('/api/agent/run', { method: 'POST', body: { mode: 'compose', brief: '一首八小节流行小品', use_llm: true } });
  const j5 = await waitJob(r5.json.job_id);
  ok(j5.status === 'succeeded' && j5.result?.llm_used === false, `未配置大模型时回退本地引擎：${j5.result?.summary?.slice(0, 40)}`);
  ok((j5.progress || []).some((p) => /尚未配置大模型/.test(p.message || '')), '任务日志提示已回退：' + ((j5.progress || []).find((p) => /尚未配置大模型/.test(p.message || ''))?.message || '无'));
} finally {
  child.kill();
  mock.close();
  await new Promise((r) => setTimeout(r, 300));
  rmSync(library, { recursive: true, force: true });
}

console.log(failures === 0 ? '\n全部通过 ✓' : `\n${failures} 项失败 ✗`);
process.exit(failures === 0 ? 0 : 1);

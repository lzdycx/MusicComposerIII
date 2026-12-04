// Music Composer III — 主机 API 端到端验证（Node 18+，无依赖）
// 用法：node scripts/verify-api.mjs [baseUrl]      默认 http://127.0.0.1:4317
// 流程：健康检查 → 独立作曲（本地引擎）→ 接受 → 渲染 WAV → 导出 ZIP → MIDI 导出/导入
//       → 辅助润色任务 → 拒绝 → 指定音轨编辑任务 → /v1 网关令牌校验 → MCP 行协议样例

import http from 'node:http';
const base = process.argv[2] || 'http://127.0.0.1:4317';
let failures = 0;
const ok = (cond, msg) => { console.log((cond ? '  ✓ ' : '  ✗ ') + msg); if (!cond) failures++; };

async function api(path, { method = 'GET', body, token, headers = {} } = {}) {
  const res = await fetch(base + path, {
    method,
    headers: { ...(body !== undefined ? { 'content-type': 'application/json' } : {}), ...(token ? { authorization: 'Bearer ' + token } : {}), ...headers },
    body: body === undefined ? undefined : typeof body === 'string' || Buffer.isBuffer(body) || body instanceof Uint8Array ? body : JSON.stringify(body),
  });
  const text = await res.text();
  let json = null;
  try { json = JSON.parse(text); } catch {}
  return { status: res.status, json, text, headers: res.headers };
}

async function waitJob(id, kind = 'agent', timeoutMs = 30000) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    const r = await api(`/api/${kind === 'render' ? 'render' : 'agent/jobs'}/${id}`);
    const st = r.json.status || r.json.kind;
    if (['succeeded', 'failed', 'cancelled'].includes(st)) return r.json;
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error('job timeout ' + id);
}

console.log('Music Composer III API 验证 → ' + base);
const health = await api('/health');
ok(health.status === 200 && health.json.ok === true && health.json.engine === 'mc3-rust', `health: ${health.json.name} ${health.json.version} engine=${health.json.engine}`);
const status = await api('/api/status');
ok(status.status === 200 && status.json.tools.length >= 19, `status: ${status.json.tools.length} 个工具，${status.json.compose_styles.length} 种风格，${status.json.polish_presets.length} 个预设`);
const idx = await fetch(base + '/').then((r) => r.text());
ok(idx.includes('Music Composer') && idx.includes('js/app.js'), '静态界面 index.html 可访问');
const storeJs = await fetch(base + '/js/store.js').then((r) => r.text());
ok(storeJs.includes('MC.store'), 'js/store.js 可访问');

// 1. 独立作曲（本地引擎）
const run = await api('/api/agent/run', { method: 'POST', body: { mode: 'compose', brief: '一首欢快的流行电子舞曲，128bpm，16小节，带琶音', use_llm: false } });
ok(run.status === 200 && run.json.job_id, `启动作曲任务 ${run.json.job_id}`);
const job = await waitJob(run.json.job_id);
ok(job.status === 'succeeded', `作曲任务 ${job.status}：${(job.result.summary || '').slice(0, 80)}`);
ok(job.result.project.tracks.length >= 5, `生成 ${job.result.project.tracks.length} 轨（含琶音）、${job.result.note_count} 音`);
ok(job.result.project.tracks.some((t) => t.name === '琶音'), '“带琶音”被追加为琶音层');
ok(job.result.llm_used === false, '使用本地引擎');
const pid = job.result.project_id;
const acc = await api(`/api/agent/jobs/${run.json.job_id}/accept`, { method: 'POST' });
ok(acc.status === 200 && acc.json.accepted, `接受提案 → 当前版本 ${acc.json.version_id}`);
const proj = await api(`/api/project?project_id=${pid}`);
ok(proj.status === 200 && proj.json.project.tracks.length === job.result.project.tracks.length, `工程同步：${proj.json.project.tracks.length} 轨，BPM ${proj.json.project.bpm}`);

// 2. 渲染 + 导出
const rr = await api('/api/render', { method: 'POST', body: { project_id: pid } });
ok(rr.status === 200 && rr.json.job_id, `启动渲染 ${rr.json.job_id}`);
const rj = await waitJob(rr.json.job_id, 'render', 60000);
ok(rj.status === 'succeeded' && rj.result.wav_path.endsWith('.wav'), `渲染完成：${rj.result.seconds?.toFixed(1)} 秒，峰值 ${rj.result.peak?.toFixed(2)}`);
const wav = await fetch(base + `/api/render/${rr.json.job_id}/wav`).then((r) => r.arrayBuffer());
ok(wav.byteLength > 44 && Buffer.from(wav).toString('ascii', 0, 4) === 'RIFF', `下载 WAV ${wav.byteLength} 字节`);
const exp = await api('/api/tools/music_export', { method: 'POST', body: { project_id: pid, job_id: rr.json.job_id } });
ok(exp.status === 200 && exp.json.zip_path.endsWith('.zip'), `导出 ZIP：${exp.json.members?.map((m) => m.name).join(', ')}`);
const zip = await fetch(base + `/api/export/${pid}/current`).then((r) => r.arrayBuffer());
ok(zip.byteLength > 100 && Buffer.from(zip).toString('ascii', 0, 2) === 'PK', `下载 ZIP ${zip.byteLength} 字节`);

// 3. MIDI 导出 / 导入
const mid = await fetch(base + `/api/midi/export?project_id=${pid}`).then((r) => r.arrayBuffer());
ok(mid.byteLength > 100 && Buffer.from(mid).toString('ascii', 0, 4) === 'MThd', `MIDI 导出 ${mid.byteLength} 字节`);
const imp = await api('/api/midi/import', { method: 'POST', body: Buffer.from(mid), headers: { 'content-type': 'application/octet-stream' } });
ok(imp.status === 200 && imp.json.report.notes === job.result.note_count, `MIDI 导入：${imp.json.report.notes} 音，${imp.json.project.tracks.length} 轨`);

// 4. 辅助润色（预设）→ 拒绝
const pr = await api('/api/agent/run', { method: 'POST', body: { mode: 'polish', project_id: pid, brief: '温暖一点，人性化', use_llm: false } });
const pj = await waitJob(pr.json.job_id);
ok(pj.status === 'succeeded' && pj.result.changes.replace_tracks.length >= 1, `润色任务：${pj.result.summary}`);
const rej = await api(`/api/agent/jobs/${pr.json.job_id}/reject`, { method: 'POST' });
ok(rej.status === 200 && rej.json.rejected && rej.json.current_version_id === pj.result.base_version_id, `拒绝提案 → 回到基线 ${rej.json.current_version_id}`);

// 5. 指定音轨编辑（本地解析）→ 接受
const melody = job.result.project.tracks.find((t) => t.name === '旋律');
const er = await api('/api/agent/run', { method: 'POST', body: { mode: 'edit_track', project_id: pid, track_ids: [melody.id], brief: '换成长笛，升八度，更轻一点', use_llm: false } });
const ej = await waitJob(er.json.job_id);
ok(ej.status === 'succeeded' && ej.result.changes.replace_tracks.length === 1 && ej.result.changes.replace_tracks[0].id === melody.id, `音轨编辑：${ej.result.summary}`);
ok(ej.result.project.tracks.find((t) => t.id === melody.id).inst === 'flute', '目标轨已换成长笛，其它轨道未动');

// 6. /v1 网关
const noTok = await api('/v1/tools');
ok(noTok.status === 401, `/v1/tools 无令牌 → ${noTok.status}`);
const v1 = await api('/v1/tools', { token: status.json.gateway_token });
ok(v1.status === 200 && v1.json.tools.length >= 19, `/v1/tools 带令牌 → ${v1.json.tools.length} 个工具`);
// 音色库：全量目录 / 单音色采样 / 采样文件可播放
// 音色库：全量目录 / 单音色采样 / 采样文件可播放
const tls = await api('/api/timbres?full=1');
ok(tls.status === 200 && tls.json.installed === true && tls.json.total >= 100, `音色库：${tls.json.total} 个音色 / ${tls.json.banks?.length} 个库（${tls.json.version}）`);
const one = tls.json.instruments.find((i) => !i.is_drum);
const tdet = await api('/api/timbres/' + encodeURIComponent(one.id));
ok(tdet.status === 200 && tdet.json.samples?.length >= 1 && tdet.json.samples[0].url.startsWith('/timbres/'), `音色明细：${one.id} → ${tdet.json.samples?.length} 个采样区`);
const sampleRes = await fetch(base + tdet.json.samples[0].url);
ok(sampleRes.status === 200 && (sampleRes.headers.get('content-type') || '').includes('audio'), `采样可下载：${tdet.json.samples[0].url}（${(sampleRes.headers.get('content-type') || '')}）`);
const tt = await api('/v1/tools/music_timbres', { method: 'POST', body: { query: 'piano', limit: 5 }, token: status.json.gateway_token });
ok(tt.status === 200 && tt.json.result.installed === true && tt.json.result.items.length === 5, `/v1 music_timbres 搜索 piano → ${tt.json.result.total} 个结果`);

const tg = await api('/v1/tools/music_guide', { method: 'POST', body: { brief: '爵士' }, token: status.json.gateway_token });
ok(tg.status === 200 && tg.json.result.genre === 'jazz', `/v1 music_guide genre=${tg.json.result.genre}`);

// 7. 外部 Agent 用工具路径跑内置 Agent：music_agent_run → music_agent_jobs → action=accept
const tok = status.json.gateway_token;
const ar = await api('/v1/tools/music_agent_run', { method: 'POST', body: { mode: 'compose', brief: '一首八小节氛围小品', use_llm: false }, token: tok });
ok(ar.status === 200 && ar.json.result.job_id, `网关启动内置 Agent：${ar.json.result?.job_id}`);
const ajId = ar.json.result.job_id;
let aj = null;
for (let i = 0; i < 200; i++) {
  const r = await api('/v1/tools/music_agent_jobs', { method: 'POST', body: { job_id: ajId }, token: tok });
  if (['succeeded', 'failed', 'cancelled'].includes(r.json.result?.status)) { aj = r.json.result; break; }
  await new Promise((r2) => setTimeout(r2, 150));
}
ok(aj?.status === 'succeeded' && aj.result.changes.add_tracks.length >= 3, `内置 Agent 工具结果：${aj?.result?.summary?.slice(0, 40)}`);
const ajPid = aj.result.project_id;
const afterRun = (await api(`/api/project?project_id=${ajPid}`)).json;
ok(afterRun.version_id === aj.result.version_id, `提案已落到主机当前版本（${afterRun.version_id}）`);
const rej2 = await api('/v1/tools/music_agent_jobs', { method: 'POST', body: { job_id: ajId, action: 'reject' }, token: tok });
ok(rej2.status === 200 && rej2.json.result.current_version_id === aj.result.base_version_id, `工具路径拒绝 → 回到基线（${rej2.json.result?.current_version_id}）`);
const acc2 = await api('/v1/tools/music_agent_jobs', { method: 'POST', body: { job_id: ajId, action: 'accept' }, token: tok });
ok(acc2.status === 200 && acc2.json.result.current_version_id === aj.result.version_id, `工具路径接受 → ${acc2.json.result?.current_version_id}`);
const afterAccept = (await api(`/api/project?project_id=${ajPid}`)).json;
ok(afterAccept.version_id === aj.result.version_id && afterAccept.project.tracks.length >= 3, `当前版本重新指向提案（${afterAccept.project.tracks.length} 轨）`);
const badAction = await api('/v1/tools/music_agent_jobs', { method: 'POST', body: { job_id: ajId, action: 'maybe' }, token: tok });
ok(badAction.status >= 400 && /accept|reject/.test(JSON.stringify(badAction.json)), `非法 action 被拒：${JSON.stringify(badAction.json).slice(0, 80)}`);

// 8. 渲染任务可取消（取消是请求，终态可能已完成）
const cr = await api('/api/render', { method: 'POST', body: { project_id: ajPid, request_id: 'cancel-me' } });
const cj = await api('/v1/tools/music_cancel_job', { method: 'POST', body: { job_id: cr.json.job_id }, token: tok });
ok(cj.status === 200 && (cj.json.result.cancel_requested === true || ['cancelled', 'succeeded'].includes(cj.json.result.status)), `取消渲染任务 → ${cj.json.result?.status}（cancel_requested=${cj.json.result?.cancel_requested}）`);
let cjob = null;
for (let i = 0; i < 400; i++) {
  const r = await api(`/api/render/${cr.json.job_id}`);
  if (['succeeded', 'failed', 'cancelled'].includes(r.json.status)) { cjob = r.json; break; }
  await new Promise((r2) => setTimeout(r2, 200));
}
ok(cjob && ['cancelled', 'succeeded'].includes(cjob.status), `渲染任务终态：${cjob?.status}`);

// fetch 不允许覆盖 Host 头，用 node:http 原样发送伪造 Host
const badHostStatus = await new Promise((resolve, reject) => {
  const req = http.request(base, { path: '/api/status', method: 'GET', headers: { host: 'evil.example.com' } }, (res) => { res.resume(); resolve(res.statusCode); });
  req.on('error', reject);
  req.end();
});
ok(badHostStatus === 403, `伪造 Host → ${badHostStatus}`);

console.log(failures === 0 ? '\n全部通过 ✓' : `\n${failures} 项失败 ✗`);
process.exit(failures === 0 ? 0 : 1);

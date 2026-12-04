// Music Composer III — 浏览器界面端到端验证（Playwright）
// 前置：music-composer-iii.exe serve --port 4317 已运行；Playwright 来自 Music Composer Ⅱ 的 node_modules
// 用法（PowerShell）：$env:MC3_PLAYWRIGHT="<playwright 的 node_modules 路径>"; node scripts/verify-ui.mjs [baseUrl]
// Playwright 可来自任意已安装的 node_modules（默认在本仓库 node_modules 里找）
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const pwRoot = process.env.MC3_PLAYWRIGHT || new URL('../node_modules/', import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1');
const { chromium } = createRequire(join(pwRoot, 'x.js'))('playwright');
import { mkdirSync } from 'node:fs';

const base = process.argv[2] || 'http://127.0.0.1:4317';
const shotDir = fileURLToPath(new URL('../docs/screenshots/', import.meta.url));
mkdirSync(shotDir, { recursive: true });
let failures = 0;
const ok = (c, m) => { console.log((c ? '  ✓ ' : '  ✗ ') + m); if (!c) failures++; };

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1600, height: 900 } });
const errors = [];
page.on('pageerror', (e) => errors.push(e.message));
page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });

console.log('UI 验证 → ' + base);
await page.goto(base + '/#notour', { waitUntil: 'load' });
await page.waitForFunction(() => window.MC && MC.store && MC.store.project, null, { timeout: 10000 });
ok(await page.isVisible('#agent'), '编曲 Agent 面板已显示');
await page.waitForFunction(() => document.querySelector('#agentDot').classList.contains('on'), null, { timeout: 10000 }).then(() => ok(true, '主机已连接（状态点变绿）')).catch(() => ok(false, '主机连接超时'));
const foot = await page.textContent('#agentFoot');
const hostPort = new URL(base).host;
ok(foot.includes(hostPort), '面板底部显示主机地址：' + foot.trim());
ok(await page.locator('#agentStyle option').count() >= 27, '风格下拉来自主机：' + (await page.locator('#agentStyle option').count()) + ' 项');
// 全量音色库：目录加载 + 搜索 + 试听（采样解码）
await page.waitForFunction(() => MC.timbres && MC.timbres.installed === true, null, { timeout: 20000 }).catch(() => {});
const timbreInfo = await page.evaluate(() => ({ installed: MC.timbres.installed, total: MC.timbres.list.length, banks: MC.timbres.banks.length, rows: document.querySelectorAll('#browserBody .inst-item').length }));
ok(timbreInfo.installed && timbreInfo.total >= 100 && timbreInfo.banks >= 5, `音色库：${timbreInfo.total} 个采样音色 / ${timbreInfo.banks} 个库`);
ok(timbreInfo.rows > 10, `素材库列出 ${timbreInfo.rows} 个音色条目`);
await page.fill('#browserBody input[type=search]', 'acoustic_grand');
await page.waitForTimeout(400);
const hits = await page.locator('#browserBody .inst-item').count();
ok(hits >= 1, `搜索 acoustic_grand → ${hits} 条`);
await page.fill('#browserBody input[type=search]', '');
await page.waitForTimeout(300);
const decoded = await page.evaluate(async () => {
  MC.audio.ensure();
  await MC.audio.ctx.resume();
  const id = (MC.timbres.list.find((i) => !i.drums && i.bank === 'gm') || MC.timbres.list[0]).id;
  const buf = await MC.timbres.warm(id, 60);
  return { id, seconds: buf ? +buf.duration.toFixed(2) : 0 };
});
ok(decoded.seconds > 0.05, `采样解码：${decoded.id} → ${decoded.seconds} 秒`);
// 新手教程不再出现
ok(!(await page.evaluate(() => !!document.querySelector('.tour-block, .tour-card'))), '没有新手引导遮罩');
await page.screenshot({ path: shotDir + '01-agent-panel.png' });

// 1. 独立作曲（本地引擎）
const before = await page.evaluate(() => MC.store.project.tracks.length);
await page.selectOption('#agentStyle', 'jazz');
await page.fill('#agentBrief', '一首温暖的爵士钢琴曲，16小节');
await page.uncheck('#agentUseLlm').catch(() => {});
await page.click('#agentRun');
await page.waitForFunction(() => !document.getElementById('agentPreview').hidden, null, { timeout: 30000 });
const summary = await page.textContent('#agentSummary');
ok(/爵士/.test(summary), '作曲结果摘要：' + summary.split('\n')[0].slice(0, 70));
const diffRows = await page.locator('#agentDiff .row-d').count();
ok(diffRows >= 3, '预览列出 ' + diffRows + ' 条变更');
ok(await page.evaluate(() => MC.store.project.tracks.length) === before, '预览阶段工程未改动');
await page.screenshot({ path: shotDir + '02-compose-preview.png' });
await page.click('#agentAccept');
await page.waitForFunction((n) => MC.store.project.tracks.length > n || MC.store.undoStack.length > 0, before, { timeout: 5000 });
const after = await page.evaluate(() => ({ tracks: MC.store.project.tracks.length, undo: MC.store.undoStack.length, label: MC.store.undoStack.at(-1)?.label }));
ok(after.tracks >= 4 && after.undo >= 1 && after.label === 'Agent 作曲', `接受后：${after.tracks} 轨，撤销步「${after.label}」`);
await page.waitForTimeout(2500);
const hostProj = await page.evaluate(async () => (await (await fetch('/api/project')).json()).project.tracks.length);
ok(hostProj === after.tracks, '工程已同步到主机（' + hostProj + ' 轨）');
await page.screenshot({ path: shotDir + '03-compose-applied.png' });

// 2. 辅助润色
await page.click('#agentMode [data-mode="polish"]');
await page.click('#agentPresets .agent-chip:has-text("丰满")');
await page.click('#agentRun');
await page.waitForFunction(() => !document.getElementById('agentPreview').hidden, null, { timeout: 30000 });
const polSummary = await page.textContent('#agentSummary');
ok(/润色/.test(polSummary), '润色摘要：' + polSummary.split('\n')[0].slice(0, 70));
await page.click('#agentAccept');
await page.waitForTimeout(800);
ok((await page.evaluate(() => MC.store.undoStack.at(-1)?.label)) === 'Agent 润色', '润色已接受为一步撤销');

// 3. 指定音轨编辑
await page.click('#agentMode [data-mode="edit_track"]');
await page.waitForFunction(() => document.querySelectorAll('#agentTrack option').length > 0);
const targetName = await page.evaluate(() => { const s = document.getElementById('agentTrack'); s.selectedIndex = 0; return s.options[0].text; });
await page.fill('#agentInstr', '换成长笛，升八度，人性化');
await page.click('#agentRun');
await page.waitForFunction(() => !document.getElementById('agentPreview').hidden, null, { timeout: 30000 });
const edSummary = await page.textContent('#agentSummary');
ok(/编辑音轨/.test(edSummary), '音轨编辑摘要：' + edSummary.split('\n')[0].slice(0, 70) + '（目标：' + targetName.split('（')[0] + '）');
await page.screenshot({ path: shotDir + '04-track-edit-preview.png' });
await page.click('#agentAccept');
await page.waitForTimeout(800);
const flute = await page.evaluate(() => MC.store.project.tracks.some((t) => t.inst === 'flute'));
ok(flute && (await page.evaluate(() => MC.store.undoStack.at(-1)?.label)) === 'Agent 编辑音轨', '目标轨已换成长笛');

// 4. 撤销 / 拒绝 / 菜单
await page.keyboard.press('Control+z');
await page.waitForTimeout(300);
ok(!(await page.evaluate(() => MC.store.project.tracks.some((t) => t.inst === 'flute'))), 'Ctrl+Z 撤销了音轨编辑');
await page.click('#agentRun');
await page.waitForFunction(() => !document.getElementById('agentPreview').hidden, null, { timeout: 30000 });
await page.click('#agentReject');
ok(await page.evaluate(() => document.getElementById('agentPreview').hidden), '拒绝后预览关闭、工程不变');
await page.click('.menu-btn[data-menu="agent"]');
ok(await page.isVisible('.menu'), '「智能体」菜单可打开');
await page.keyboard.press('Escape');
await page.keyboard.press('F8');
ok(!(await page.isVisible('#agent')), 'F8 收起面板');
await page.keyboard.press('F8');
// 大模型目录：与 DSH 同一份清单，provider / 模型可在设置里直接选
const cat = await page.evaluate(async () => (await fetch('/api/models')).json());
ok(cat.providers.length >= 30, `模型目录：${cat.providers.length} 个 provider / ${cat.providers.reduce((n, p) => n + p.models.length, 0)} 个模型`);
ok(Array.isArray(cat.dsh.providers) && cat.dsh.providers.length >= 1, `已读取本机 DSH 配置：${cat.dsh.providers.join(', ')}`);
ok(cat.providers.filter((p) => p.keyed).length >= 1, `${cat.providers.filter((p) => p.keyed).length} 个 provider 已有 Key（复用 DSH 凭据 / 环境变量）`);
await page.click('#agentSettings');
await page.waitForFunction(() => document.querySelector('.modal'));
const opts = await page.evaluate(() => {
  const sels = document.querySelectorAll('.modal select');
  const prof = document.querySelector('.modal select');
  return { providers: sels[1] ? sels[1].options.length : 0, models: sels[2] ? sels[2].options.length : 0, profiles: prof ? prof.options.length : 0, hints: [...document.querySelectorAll('.modal .hint')].map((x) => x.textContent) };
});
ok(opts.providers >= 30 && opts.models >= 1, `设置对话框：${opts.providers} 个 provider / 当前 provider ${opts.models} 个模型`);
ok(opts.profiles >= 1, `模型档案：${opts.profiles} 条可选`);
const routeHint = (opts.hints || []).find((t) => /实际请求：/.test(t)) || '';
ok(!!routeHint, `路由提示：${routeHint.slice(0, 80)}`);
await page.screenshot({ path: shotDir + '05-settings-dialog.png' });
await page.click('.modal .modal-foot .btn:first-child');
ok(!(await page.isVisible('.modal')), '设置对话框可关闭');

// 模型档案：面板顶部的切换按钮 + 菜单
const chip = await page.evaluate(() => {
  const c = document.getElementById('agentModelChip');
  return c ? { text: (document.getElementById('agentModelName') || {}).textContent || '', on: c.classList.contains('on') } : null;
});
ok(!!chip && chip.text.length > 0, `面板模型按钮：${chip?.text}`);
await page.click('#agentModelChip');
await page.waitForFunction(() => document.querySelector('.menu'), null, { timeout: 5000 });
const menuItems = await page.evaluate(() => [...document.querySelectorAll('.menu .menu-item .mi-label')].map((x) => x.textContent.trim()).filter(Boolean));
ok(menuItems.filter((t) => !/导入|设置|模型档案/.test(t)).length >= 1, `切换菜单列出 ${menuItems.length} 项：${menuItems.slice(0, 3).join(' / ')}`);
await page.keyboard.press('Escape');
const llmBefore = await page.evaluate(async () => (await fetch('/api/llm')).json());
const other = llmBefore.profiles.find((p) => p.id !== llmBefore.active);
if (other) {
  const after = await page.evaluate(async (id) => {
    const r = await fetch('/api/llm/active', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ profile_id: id }) });
    return r.json();
  }, other.id);
  ok(after.active === other.id && after.current.provider === other.provider, `切换档案：${llmBefore.active} → ${after.active}（${after.current.api}）`);
  // 切回原档案，避免影响后续用例
  await page.evaluate(async (id) => {
    await fetch('/api/llm/active', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ profile_id: id }) });
  }, llmBefore.active);
}

// 5. 离线模式：换一个没有主机的端口
// 5. 离线模式：拦截所有主机 API（页面本身仍从主机加载，模拟主机之后关掉的情况）
const page2 = await browser.newPage({ viewport: { width: 1400, height: 800 } });
await page2.route(/\/(health|api|v1)\//, (route) => route.abort());
await page2.goto(base + '/#notour', { waitUntil: 'load' });
await page2.waitForFunction(() => window.MC && MC.agent, null, { timeout: 10000 });
await page2.waitForTimeout(3000);
ok(await page2.evaluate(() => document.getElementById('agentRun').disabled), '离线时运行按钮禁用');
ok(/未连接|主机响应异常/.test(await page2.textContent('#agentFoot')), '离线提示：' + (await page2.textContent('#agentFoot')).trim().slice(0, 50));
ok(await page2.evaluate(() => MC.store.project !== null), '离线时人工编曲照常可用');

ok(errors.length === 0, '页面无脚本错误' + (errors.length ? '：' + errors[0] : ''));
await browser.close();
console.log(failures === 0 ? '\n全部通过 ✓  截图见 docs/screenshots/' : `\n${failures} 项失败 ✗`);
process.exit(failures === 0 ? 0 : 1);

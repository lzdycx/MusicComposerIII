// 从 pi-ai 的 provider 目录生成 Music Composer III 的模型目录（resources/models/catalog.json）。
//
// 用法：node scripts/build-models.mjs [pi-ai/dist 路径] [输出路径]
// 默认读取 DSH 安装里的 @earendil-works/pi-ai，与 DSH 使用同一份模型清单：
//   %USERPROFILE%\.dsh\profiles\node_modules\@earendil-works\pi-ai\dist
//
// 只保留可对话（type=chat）的模型，并把 provider 的 baseUrl / 鉴权环境变量一并带上。

import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..');
const dist = process.argv[2] || path.join(os.homedir(), '.dsh', 'profiles', 'node_modules', '@earendil-works', 'pi-ai', 'dist');
const out = process.argv[3] || path.join(root, 'resources', 'models', 'catalog.json');

if (!fs.existsSync(path.join(dist, 'providers'))) {
  console.error(`找不到 pi-ai 数据目录：${dist}`);
  process.exit(1);
}

const providersDir = path.join(dist, 'providers');
const dataDir = path.join(providersDir, 'data');

/** 从 provider 模块里取 id / name / baseUrl / api / 环境变量 */
function readProviderModule(file) {
  const src = fs.readFileSync(file, 'utf8');
  const pick = (re) => {
    const m = src.match(re);
    return m ? m[1] : '';
  };
  const id = pick(/id:\s*["']([^"']+)["']/);
  const name = pick(/name:\s*["']([^"']+)["']/);
  const baseUrl = pick(/baseUrl:\s*["']([^"']+)["']/);
  const env = [...src.matchAll(/["']([A-Z0-9_]+_API_KEY|GEMINI_API_KEY|ANTHROPIC_API_KEY|OPENROUTER_API_KEY)["']/g)].map((m) => m[1]);
  let api = '';
  if (/openAICompletionsApi\(\)/.test(src)) api = 'openai-completions';
  else if (/openAIResponsesApi\(\)/.test(src)) api = 'openai-responses';
  else if (/anthropicMessagesApi\(\)/.test(src)) api = 'anthropic-messages';
  else if (/googleGenerativeAiApi\(\)/.test(src)) api = 'google-generative-ai';
  else if (/mistralConversationsApi\(\)/.test(src)) api = 'mistral-conversations';
  else if (/bedrockConverseStreamApi\(\)/.test(src)) api = 'bedrock-converse-stream';
  else if (/googleVertexApi\(\)/.test(src)) api = 'google-vertex';
  else if (/azureOpenAiResponsesApi\(\)/.test(src)) api = 'azure-openai-responses';
  return { id, name, baseUrl, env: [...new Set(env)], api };
}

function compactModel(raw, defaultApi) {
  const m = {
    id: raw.id,
    name: raw.name || raw.id,
    context: raw.contextWindow || 0,
    maxTokens: raw.maxTokens || 0,
    reasoning: !!raw.reasoning,
  };
  if (Array.isArray(raw.input) && raw.input.length) m.input = raw.input;
  if (raw.api && raw.api !== defaultApi) m.api = raw.api;
  if (raw.baseUrl) m.baseUrl = raw.baseUrl;
  return m;
}

const providers = [];
const files = fs.readdirSync(providersDir).filter((f) => f.endsWith('.js') && !/\.(models|auth|lazy|all)\.js$/.test(f) && !f.startsWith('cloudflare-auth'));
for (const file of files) {
  const base = file.replace(/\.js$/, '');
  const dataFile = path.join(dataDir, `${base}.json`);
  if (!fs.existsSync(dataFile)) continue;
  const meta = readProviderModule(path.join(providersDir, file));
  if (!meta.id) continue;
  let data;
  try {
    data = JSON.parse(fs.readFileSync(dataFile, 'utf8'));
  } catch {
    continue;
  }
  const models = [];
  const apis = new Set();
  for (const [apiKind, group] of Object.entries(data)) {
    if (!group || typeof group !== 'object') continue;
    for (const entry of Object.values(group)) {
      if (!entry || entry.type !== 'chat' || !entry.id) continue;
      models.push(compactModel(entry, meta.api || apiKind));
      apis.add(apiKind);
    }
  }
  if (!models.length) continue;
  const api = meta.api || [...apis][0];
  const baseCount = {};
  for (const m of models) if (m.baseUrl) baseCount[m.baseUrl] = (baseCount[m.baseUrl] || 0) + 1;
  const fallbackBase = Object.entries(baseCount).sort((a, b) => b[1] - a[1])[0]?.[0] || '';
  for (const m of models) if (m.baseUrl === fallbackBase) delete m.baseUrl;
  providers.push({
    id: meta.id,
    name: meta.name || meta.id,
    baseUrl: meta.baseUrl || fallbackBase,
    api,
    env: meta.env,
    apis: [...apis],
    models,
  });
}

providers.sort((a, b) => a.id.localeCompare(b.id));
const catalog = {
  version: 1,
  source: 'pi-ai provider catalog (same list DSH uses)',
  generated: new Date().toISOString().slice(0, 10),
  providers,
};
fs.mkdirSync(path.dirname(out), { recursive: true });
fs.writeFileSync(out, JSON.stringify(catalog));
const modelCount = providers.reduce((n, p) => n + p.models.length, 0);
const size = (fs.statSync(out).size / 1024).toFixed(0);
console.log(`已生成 ${out}：${providers.length} 个 provider / ${modelCount} 个对话模型 / ${size} KB`);
const byApi = {};
for (const p of providers) byApi[p.api] = (byApi[p.api] || 0) + p.models.length;
console.log('按接口：', Object.entries(byApi).map(([k, v]) => `${k} ${v}`).join('，'));

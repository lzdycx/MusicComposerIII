// 插件桥接客户端测试：用 node:test 起一个 mock 主机验证令牌、路径、超时与错误映射；
// 若环境变量 MC3_TEST_HOST 指向真实运行的主机，再对真实 /v1/tools 做一次冒烟。
import { test } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { HostClient, readTokenFromLibrary, resolveToken } from "../bridge-client.mjs";

function mockHost() {
  const seen = [];
  const server = createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      seen.push({ url: req.url, method: req.method, auth: req.headers.authorization, body });
      const ok = req.headers.authorization === "Bearer tok-secret";
      if (!ok) {
        res.writeHead(401, { "content-type": "application/json" });
        return res.end(JSON.stringify({ error: { code: "UNAUTHORIZED", message: "需要令牌" } }));
      }
      if (req.url === "/v1/tools") {
        res.writeHead(200, { "content-type": "application/json" });
        return res.end(JSON.stringify({ tools: [{ name: "music_status" }, { name: "music_compose" }] }));
      }
      if (req.url === "/v1/tools/music_status") {
        res.writeHead(200, { "content-type": "application/json" });
        return res.end(JSON.stringify({ ok: true, result: { engine: "mock", echo: JSON.parse(body || "{}") } }));
      }
      if (req.url === "/v1/tools/music_polish") {
        res.writeHead(422, { "content-type": "application/json" });
        return res.end(JSON.stringify({ error: { code: "POLISH_NOOP", message: "操作均未生效 tok-secret" } }));
      }
      res.writeHead(500);
      res.end("boom");
    });
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve({ server, url: `http://127.0.0.1:${server.address().port}`, seen })));
}

test("带令牌调用工具网关并解析结果", async () => {
  const { server, url, seen } = await mockHost();
  try {
    const client = new HostClient({ hostUrl: url + "/", token: "tok-secret", timeout: 5000 });
    assert.equal(client.host, url);
    const tools = await client.tools();
    assert.equal(tools.length, 2);
    assert.equal(seen[0].auth, "Bearer tok-secret");
    const r = await client.call("music_status", { a: 1 });
    assert.equal(r.engine, "mock");
    assert.deepEqual(r.echo, { a: 1 });
    assert.equal(seen[1].method, "POST");
    assert.equal(JSON.parse(seen[1].body).a, 1);
    // 工具错误：code + 脱敏
    await assert.rejects(() => client.call("music_polish", {}), (e) => e.code === "POLISH_NOOP" && !e.message.includes("tok-secret"));
    // 非 JSON 500
    await assert.rejects(() => client.call("music_guide", {}), /HTTP 500/);
    // 未知工具名在本地就被拒绝
    await assert.rejects(() => client.call("shell_exec", {}), /未知工具/);
    await assert.rejects(() => client.call("music_status", []), /JSON 对象/);
  } finally {
    server.close();
  }
});

test("错误令牌 → 401 映射为 UNAUTHORIZED", async () => {
  const { server, url } = await mockHost();
  try {
    const client = new HostClient({ hostUrl: url, token: "wrong" });
    await assert.rejects(() => client.tools(), (e) => e.code === "UNAUTHORIZED");
  } finally {
    server.close();
  }
});

test("令牌解析：显式 > 环境变量 > 资料库文件", async () => {
  const { mkdtempSync, writeFileSync } = await import("node:fs");
  const { join } = await import("node:path");
  const { tmpdir } = await import("node:os");
  const dir = mkdtempSync(join(tmpdir(), "mc3-token-"));
  writeFileSync(join(dir, "settings.json"), JSON.stringify({ gateway_token: "from-file" }));
  assert.equal(readTokenFromLibrary(dir, {}), "from-file");
  assert.equal(readTokenFromLibrary(join(dir, "missing"), {}), "");
  assert.equal(resolveToken(" explicit ", { MC3_GATEWAY_TOKEN: "env" }), "explicit");
  assert.equal(resolveToken("", { MC3_GATEWAY_TOKEN: "env" }), "env");
  assert.equal(resolveToken("", { MC3_LIBRARY: dir }), "from-file");
});

test("真实主机冒烟（可选）", { skip: !process.env.MC3_TEST_HOST }, async () => {
  const client = new HostClient({ hostUrl: process.env.MC3_TEST_HOST, token: process.env.MC3_TEST_TOKEN });
  const st = await client.call("music_status", {});
  assert.equal(st.engine, "mc3-rust");
  const tools = await client.tools();
  assert.ok(tools.length >= 19);
});

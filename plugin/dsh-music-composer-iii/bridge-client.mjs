// Music Composer III 插件 ↔ 本机 Rust 主机的 HTTP 网关客户端。
// 与 Ⅱ 的 stdio 桥不同：Ⅲ 的主机自带带令牌的回环 HTTP 网关（/v1/tools、/v1/tools/{name}），
// 插件只需 Bearer 令牌。令牌来源：配置 token > 环境变量 MC3_GATEWAY_TOKEN > 资料库 settings.json 的 gateway_token。

import { readFileSync } from "node:fs";
import { join } from "node:path";

const DEFAULT_TIMEOUT = 120_000;

export class HostClient {
  #host;
  #token;
  #timeout;
  #cachedTools;

  constructor({ hostUrl, token, timeout } = {}) {
    this.#host = String(hostUrl || "http://127.0.0.1:4317").replace(/\/+$/, "");
    this.#token = token ? String(token) : "";
    this.#timeout = Number(timeout) > 0 ? Number(timeout) : DEFAULT_TIMEOUT;
  }

  get host() {
    return this.#host;
  }

  setToken(token) {
    this.#token = token ? String(token) : "";
    this.#cachedTools = undefined;
  }

  get token() {
    return this.#token;
  }

  redact(text) {
    const t = String(text);
    return this.#token ? t.split(this.#token).join("[已隐藏]") : t;
  }

  async #request(path, { method = "GET", body, signal } = {}) {
    const url = `${this.#host}${path}`;
    if (!/^https?:\/\//.test(url)) throw new Error("主机地址只支持 http 或 https");
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), this.#timeout);
    const onAbort = () => controller.abort();
    signal?.addEventListener("abort", onAbort, { once: true });
    try {
      const response = await fetch(url, {
        method,
        headers: {
          "content-type": "application/json",
          ...(this.#token ? { authorization: `Bearer ${this.#token}` } : {}),
        },
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: controller.signal,
      });
      const text = await response.text();
      let data = null;
      try {
        data = text ? JSON.parse(text) : null;
      } catch {
        if (!response.ok) throw new Error(`主机返回 HTTP ${response.status}`);
        throw new Error("主机返回的不是 JSON");
      }
      if (!response.ok) {
        const error = data && data.error ? data.error : { code: `HTTP_${response.status}`, message: text.slice(0, 400) };
        const wrapped = new Error(this.redact(error.message || "请求失败"));
        wrapped.code = error.code || "HOST_ERROR";
        throw wrapped;
      }
      return data;
    } catch (error) {
      if (error?.name === "AbortError") {
        const e = new Error(signal?.aborted ? "调用已取消" : `主机响应超时（${Math.round(this.#timeout / 1000)} 秒）`);
        e.code = signal?.aborted ? "CANCELLED" : "TIMEOUT";
        throw e;
      }
      throw error;
    } finally {
      clearTimeout(timer);
      signal?.removeEventListener("abort", onAbort);
    }
  }

  async health() {
    return this.#request("/health");
  }

  async status() {
    return this.#request("/api/status");
  }

  /** 工具目录（主机 /v1/tools，带缓存） */
  async tools() {
    if (!this.#cachedTools) {
      const data = await this.#request("/v1/tools");
      this.#cachedTools = Array.isArray(data?.tools) ? data.tools : [];
    }
    return this.#cachedTools;
  }

  /** 调用一个工具；返回主机的 result（出错抛带 code 的 Error） */
  async call(name, args = {}, signal) {
    if (typeof name !== "string" || !/^music_[a-z_]+$/.test(name)) throw new Error(`未知工具: ${String(name)}`);
    if (!args || typeof args !== "object" || Array.isArray(args)) throw new Error("参数必须是 JSON 对象");
    const data = await this.#request(`/v1/tools/${encodeURIComponent(name)}`, { method: "POST", body: args, signal });
    if (data && typeof data === "object" && "ok" in data) {
      if (data.ok === false) {
        const e = new Error(this.redact(data?.error?.message || "工具执行失败"));
        e.code = data?.error?.code || "TOOL_ERROR";
        throw e;
      }
      return data.result;
    }
    return data;
  }

  /** 轮询任务直到终态 */
  async waitJob(jobId, { signal, interval = 500, timeout = 600_000 } = {}) {
    const started = Date.now();
    for (;;) {
      const job = await this.call("music_job", { job_id: jobId }, signal);
      if (["succeeded", "failed", "cancelled"].includes(job?.status)) return job;
      if (Date.now() - started > timeout) {
        const e = new Error(`任务 ${jobId} 超过 ${Math.round(timeout / 1000)} 秒仍未结束`);
        e.code = "JOB_TIMEOUT";
        throw e;
      }
      await new Promise((resolve) => setTimeout(resolve, interval));
    }
  }
}

/**
 * 从资料库 settings.json 读取网关令牌。
 * 资料库位置：显式 library > 环境变量 MC3_LIBRARY > %APPDATA%\music-composer-iii\library
 */
export function readTokenFromLibrary(library, env = process.env) {
  const base = library || env.MC3_LIBRARY;
  const dir = base || (env.APPDATA ? `${env.APPDATA}\\music-composer-iii\\library` : "");
  if (!dir) return "";
  try {
    const text = readFileSync(join(dir, "settings.json"), "utf8");
    const settings = JSON.parse(text);
    return typeof settings.gateway_token === "string" ? settings.gateway_token : "";
  } catch {
    return "";
  }
}

/** 解析令牌：显式 > 环境变量 > 资料库文件 */
export function resolveToken(explicit, env = process.env) {
  const token = String(explicit || env.MC3_GATEWAY_TOKEN || "").trim();
  return token || readTokenFromLibrary("", env);
}
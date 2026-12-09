import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile, stat } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join, normalize, resolve } from "node:path";
import { deflateRawSync } from "node:zlib";
import { REPO_ROOT } from "./assetStore.mjs";

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".wasm": "application/wasm",
  ".wav": "audio/wav",
  ".bin": "application/octet-stream",
  ".gz": "application/gzip",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".txt": "text/plain; charset=utf-8",
};

function toBase64Url(buf) {
  return buf.toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function encodeReplUrl(code, baseUrl = "http://127.0.0.1:5175") {
  const cleanBase = String(baseUrl || "http://127.0.0.1:5175").replace(/#.*$/, "");
  if (!code) {
    return { url: cleanBase, codeEncoding: "none", codeBytes: 0 };
  }
  const utf8 = Buffer.from(String(code), "utf8");
  const compressed = deflateRawSync(utf8, { level: 9 });
  const zStr = toBase64Url(compressed);
  const uStr = toBase64Url(utf8);
  const useCompressed = zStr.length < uStr.length;
  const fragment = useCompressed ? `#code=z:${zStr}` : `#code=u:${uStr}`;
  return {
    url: `${cleanBase}${fragment}`,
    codeEncoding: useCompressed ? "z" : "u",
    codeBytes: utf8.length,
  };
}

export function openBrowserUrl(url) {
  let cmd;
  let args;
  if (process.platform === "darwin") {
    cmd = "open";
    args = [url];
  } else if (process.platform === "win32") {
    cmd = "cmd";
    args = ["/c", "start", "", url];
  } else {
    cmd = "xdg-open";
    args = [url];
  }
  const child = spawn(cmd, args, { detached: true, stdio: "ignore" });
  child.unref();
}

export async function startReplServer({ assetStore, host = "127.0.0.1", port = 5175, code = null, ui = "phosphor" } = {}) {
  const phosphorDist = resolve(REPO_ROOT, "apps/phosphor/dist");
  const replDist = resolve(REPO_ROOT, "apps/repl/dist");
  const publicDir = resolve(REPO_ROOT, "apps/repl/public");
  const staticRoot =
    ui !== "repl" && existsSync(join(phosphorDist, "index.html"))
      ? phosphorDist
      : existsSync(join(replDist, "index.html"))
        ? replDist
        : publicDir;

  const server = createServer(async (req, res) => {
    try {
      const urlObj = new URL(req.url || "/", `http://${host}`);
      let pathname = decodeURIComponent(urlObj.pathname);
      if (pathname === "/") pathname = "/index.html";

      // Serve /bundle/* from bundleDir with cache fallback for /bundle/samples/*
      if (pathname.startsWith("/bundle/")) {
        const rel = normalize(pathname.slice("/bundle/".length)).replace(/^(\.\.(\/|\\|$))+/, "");
        let target = join(assetStore.bundleDir, rel);
        if (!existsSync(target) && rel.startsWith("samples/")) {
          const cached = join(assetStore.cacheDir, rel);
          if (existsSync(cached)) target = cached;
        }
        if (existsSync(target) && (await stat(target)).isFile()) {
          const buf = await readFile(target);
          res.writeHead(200, {
            "content-type": MIME[extname(target).toLowerCase()] || "application/octet-stream",
            "cross-origin-opener-policy": "same-origin",
            "cross-origin-embedder-policy": "require-corp",
          });
          res.end(buf);
          return;
        }
        res.writeHead(404);
        res.end("Not found");
        return;
      }

      if (pathname === "/vast_wasm.wasm" && existsSync(assetStore.wasmPath)) {
        const buf = await readFile(assetStore.wasmPath);
        res.writeHead(200, { "content-type": "application/wasm" });
        res.end(buf);
        return;
      }

      const rel = normalize(pathname.replace(/^\/+/, "")).replace(/^(\.\.(\/|\\|$))+/, "");
      const candidate = join(staticRoot, rel);
      if (existsSync(candidate) && (await stat(candidate)).isFile()) {
        const buf = await readFile(candidate);
        res.writeHead(200, {
          "content-type": MIME[extname(candidate).toLowerCase()] || "application/octet-stream",
          "cross-origin-opener-policy": "same-origin",
          "cross-origin-embedder-policy": "require-corp",
        });
        res.end(buf);
        return;
      }

      res.writeHead(404);
      res.end("Not found");
    } catch (err) {
      res.writeHead(500);
      res.end(String(err?.message || err));
    }
  });

  await new Promise((resolvePromise, rejectPromise) => {
    server.once("error", rejectPromise);
    server.listen(port, host, () => resolvePromise());
  });

  const addr = server.address();
  const actualPort = typeof addr === "object" && addr ? addr.port : port;
  const baseUrl = `http://${host}:${actualPort}/`;
  const encoded = encodeReplUrl(code, baseUrl);

  return {
    server,
    host,
    port: actualPort,
    ...encoded,
    close: () => new Promise((r) => server.close(() => r())),
  };
}

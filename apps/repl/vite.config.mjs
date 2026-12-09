import { defineConfig } from "vite";
import { createReadStream, existsSync, statSync } from "node:fs";
import { extname, join, resolve } from "node:path";

const BUNDLE_ROOT = resolve(import.meta.dirname, "../../assets/bundle");

const MIME = {
  ".json": "application/json; charset=utf-8",
  ".gz": "application/octet-stream",
  ".bin": "application/octet-stream",
  ".wav": "audio/wav",
};

function bundleAssetMiddleware() {
  const handler = (req, res, next) => {
    if (!req.url || !req.url.startsWith("/bundle/")) return next();
    const rel = decodeURIComponent(req.url.slice("/bundle/".length).split("?")[0]);
    const full = resolve(BUNDLE_ROOT, rel);
    if (!full.startsWith(BUNDLE_ROOT) || !existsSync(full) || !statSync(full).isFile()) {
      res.statusCode = 404;
      res.end("Not found");
      return;
    }
    res.setHeader("Content-Type", MIME[extname(full).toLowerCase()] || "application/octet-stream");
    res.setHeader("Cache-Control", "public, max-age=3600");
    createReadStream(full).pipe(res);
  };
  return {
    name: "krz-bundle-assets",
    configureServer(server) {
      server.middlewares.use(handler);
    },
    configurePreviewServer(server) {
      server.middlewares.use(handler);
    },
  };
}

export default defineConfig({
  plugins: [bundleAssetMiddleware()],
  server: {
    host: "0.0.0.0",
    port: 5175,
    proxy: {
      "/api": "http://127.0.0.1:4175",
      "/events": {
        target: "ws://127.0.0.1:4175",
        ws: true,
      },
    },
  },
  optimizeDeps: {
    exclude: ["@krz/hobbes"],
  },
  build: {
    target: "es2022",
    sourcemap: true,
  },
});

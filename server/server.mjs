import http from "node:http";
import { Worker } from "node:worker_threads";
import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { promisify } from "node:util";
import { WebSocketServer } from "ws";
import { compileToSongTracks, fxvEffects } from "@krz/hobbes";
import { computeHealth } from "../packages/hobbes/src/runtime/wasmEngine.mjs";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
import {
  RustVastInstrument as NativeInstrument,
  loadEffectSchema,
  loadVastSchema,
} from "./rustNative.mjs";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const runExec = promisify(execFile);
const STREAM_ID = 0x4b320002;

function createWorkerSession() {
  const worker = new Worker(new URL("./hobbesWorker.mjs", import.meta.url), {
    execArgv: [],
    resourceLimits: { maxOldGenerationSizeMb: 256 },
  });
  let serial = 0;
  const pending = new Map();
  const fail = (error) => {
    for (const task of pending.values()) task.reject(error);
    pending.clear();
  };
  worker.on("error", fail);
  worker.on("exit", () => fail(new Error("Hobbes score worker stopped")));
  worker.on("message", ({ id, result, error }) => {
    const task = pending.get(id);
    if (!task) return;
    pending.delete(id);
    if (error) task.reject(new Error(error));
    else task.resolve(result);
  });
  return {
    close: () => worker.terminate(),
    request(body) {
      const id = ++serial;
      const timer = setTimeout(() => {
        fail(new Error("Score evaluation exceeded time budget"));
        worker.terminate();
      }, 6000);
      return new Promise((resolvePromise, rejectPromise) => {
        pending.set(id, { resolve: resolvePromise, reject: rejectPromise });
        worker.postMessage({ id, ...body });
      }).finally(() => clearTimeout(timer));
    },
  };
}

function httpError(status, code, message, details) {
  const err = new Error(message);
  err.httpStatus = status;
  err.code = code;
  if (details) err.details = details;
  return err;
}

function readJsonBody(req) {
  return new Promise((resolvePromise, rejectPromise) => {
    let data = "";
    req.on("data", (chunk) => {
      data += chunk;
      if (data.length > 512 * 1024) {
        rejectPromise(httpError(413, "E_BODY_TOO_LARGE", "Request body exceeds 512 KiB limit"));
        req.destroy();
      }
    });
    req.on("end", () => {
      if (!data.trim()) return resolvePromise({});
      try {
        resolvePromise(JSON.parse(data));
      } catch (err) {
        rejectPromise(httpError(400, "E_INVALID_JSON", "Invalid JSON body: " + err.message));
      }
    });
    req.on("error", rejectPromise);
  });
}

function sendJson(res, status, payload) {
  const body = JSON.stringify(payload);
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Access-Control-Allow-Origin": "*",
    "Access-Control-Allow-Methods": "GET,POST,OPTIONS",
    "Access-Control-Allow-Headers": "Content-Type",
  });
  res.end(body);
}

export async function createHobbesServer({
  engineRoot = process.env.KRZ_ENGINE_ROOT || REPO_ROOT,
  rendersDir = resolve(process.cwd(), "renders"),
  port = Number(process.env.PORT || 4175),
  enableAudioPower = true,
} = {}) {
  const native = new NativeInstrument(engineRoot);
  await native.ready;
  const [vastSchema, effectSchema] = await Promise.all([
    loadVastSchema(native),
    loadEffectSchema(native),
  ]);

  let epoch = 0;
  let active = null;
  let closed = false;
  let audioPowered = false;

  const clients = new Set();
  const broadcast = (msg) => {
    const raw = JSON.stringify(msg);
    for (const ws of clients) {
      if (ws.readyState === 1) ws.send(raw);
    }
  };

  async function ensureAudioPower() {
    if (!enableAudioPower || audioPowered) return;
    await native.send("configureAudio", { start: true }).catch(() => {});
    audioPowered = true;
  }

  async function compileScore(code, opts = {}, keepWorker = false) {
    const worker = createWorkerSession();
    let retained = false;
    try {
      const compiled = await worker.request({
        code,
        opts: {
          catalog: native.catalog,
          vastSchema,
          effectSchema,
          mode: opts.mode ?? "strict",
          allowHydraNoop: opts.allowHydraNoop,
          cycles: opts.cycles,
          startCycle: opts.startCycle,
          endCycle: opts.endCycle,
          solo: opts.solo,
          mute: opts.mute,
          tailSeconds: opts.tailSeconds,
          beatsPerCycle: opts.beatsPerCycle,
          defaultPatch: opts.defaultPatch,
          bpm: opts.bpm,
        },
      });
      if (keepWorker && compiled.ok) {
        retained = true;
        return { compiled, worker };
      }
      return { compiled };
    } finally {
      if (!retained) worker.close();
    }
  }

  async function stopLive(releaseActive = true) {
    const old = active;
    active = null;
    if (old) clearInterval(old.timer);
    try {
      const fromFrame = !releaseActive && old?.anchor !== undefined
        ? (await native.sendFast("clockPing")).renderedFrames + 1024
        : 0;
      await native.sendFast("scheduleCancel", { streamId: STREAM_ID, fromFrame, releaseActive }).catch(() => {});
      if (!releaseActive && old?.anchor !== undefined) {
        const scheduledEvents = await old.worker.request({ releases: [fromFrame, old.anchor] });
        if (scheduledEvents.length) {
          await native.sendFast("scheduleBatch", { streamId: STREAM_ID, epoch, scheduledEvents });
        }
      }
    } finally {
      if (old) old.worker.close();
      broadcast({ type: "hobbesState", playing: false, epoch });
    }
  }

  async function feedLive(live) {
    if (active !== live || live.busy) return;
    live.busy = true;
    try {
      const { renderedFrames } = await native.sendFast("clockPing");
      if (active !== live) return;
      live.anchor ??= renderedFrames + Math.round(0.05 * 44100);
      const cycleAt = (frame) => ((frame - live.anchor) * live.cps) / 44100;
      const begin = Math.max(0, live.cursor);
      const end = cycleAt(renderedFrames + Math.round(0.16 * 44100));
      if (end <= begin) return;
      const batch = await live.worker.request({
        window: [begin, end, { anchorFrame: live.anchor, cps: live.cps, streamId: STREAM_ID, epoch: live.epoch }],
      });
      for (let i = 0; i < batch.scheduledEvents.length; i += 1024) {
        if (active !== live) return;
        const scheduledEvents = batch.scheduledEvents.slice(i, i + 1024);
        await native.sendFast("scheduleBatch", { streamId: STREAM_ID, epoch: live.epoch, scheduledEvents });
      }
      live.cursor = end;
    } finally {
      live.busy = false;
    }
  }

  async function renderOffline(code, opts = {}) {
    const { compiled } = await compileScore(code, opts);
    if (!compiled.ok) return compiled;
    const { vastPlan, bpm, cycles, channelMap, ccBindings, warnings, mode, strudelLanes } = compiled;
    if (vastPlan.lengthSeconds > 120) {
      throw httpError(422, "E_RENDER_TOO_LONG", "Offline renders support up to 120 seconds plus tail");
    }
    const dir = await mkdtemp(join(tmpdir(), "hobbes-render-"));
    const keep = opts.saveWav !== false;
    const filename = randomUUID() + ".wav";
    const outPath = join(keep ? rendersDir : dir, filename);
    try {
      if (keep) await mkdir(rendersDir, { recursive: true });
      await writeFile(join(dir, "plan.json"), JSON.stringify(vastPlan));
      const { stdout } = await runExec(
        native.binaryPath,
        ["--render-vast-plan", join(dir, "plan.json"), "--out", outPath, "--bundle-dir", native.bundleDir],
        { cwd: engineRoot, timeout: 60000, killSignal: "SIGKILL" },
      );
      const telemetry = JSON.parse(stdout);
      return {
        ok: true,
        mode,
        wavFilename: keep ? filename : null,
        wavUrl: keep ? "/api/hobbes/renders/" + filename : null,
        durationSec: telemetry.durationSec,
        bpm,
        cycles,
        channelMap,
        strudelLanes,
        ccBindings,
        warnings,
        telemetry,
        health: computeHealth(telemetry),
      };
    } catch (error) {
      await rm(outPath, { force: true });
      throw new Error(error.stderr?.trim() || error.message);
    } finally {
      await rm(dir, { force: true, recursive: true });
    }
  }

  const httpServer = http.createServer(async (req, res) => {
    try {
      if (req.method === "OPTIONS") {
        res.writeHead(204, {
          "Access-Control-Allow-Origin": "*",
          "Access-Control-Allow-Methods": "GET,POST,OPTIONS",
          "Access-Control-Allow-Headers": "Content-Type",
        });
        res.end();
        return;
      }
      const url = new URL(req.url, "http://127.0.0.1");
      const path = url.pathname;

      if (req.method === "GET" && path === "/api") {
        return sendJson(res, 200, {
          ok: true,
          name: "k2000-hobbes-bridge",
          engine: "vast-host (Rust native)",
          endpoints: [
            "GET /api",
            "GET /api/health",
            "GET /api/catalog",
            "GET /api/hobbes/reference",
            "GET /api/hobbes/renders/<filename.wav>",
            "POST /api/hobbes/validate",
            "POST /api/hobbes/render",
            "POST /api/hobbes/eval",
            "POST /api/hobbes/hush",
            "POST /api/hobbes/bake-song",
            "WS /events",
          ],
        });
      }

      if (req.method === "GET" && path === "/api/health") {
        return sendJson(res, 200, {
          ok: true,
          engine: "vast-host (Rust native)",
          patches: native.catalog.patches.length,
          algorithms: vastSchema.algorithms.length,
          fxConfigs: effectSchema.configurations.length,
        });
      }

      if (req.method === "GET" && path === "/api/catalog") {
        return sendJson(res, 200, { ok: true, patches: native.catalog.patches });
      }

      if (req.method === "GET" && path === "/api/hobbes/reference") {
        return sendJson(res, 200, {
          catalog: native.catalog,
          vastSchema,
          effectSchema,
          schema: {
            fxvEffects,
            algorithms: vastSchema.algorithms,
            dspFunctions: vastSchema.dspFunctions,
            controlSources: vastSchema.controlSources,
            effects: effectSchema,
          },
        });
      }

      if (req.method === "GET" && path.startsWith("/api/hobbes/renders/")) {
        const name = basename(path);
        if (!/^[a-z0-9._-]+\.wav$/i.test(name)) {
          return sendJson(res, 400, { ok: false, error: { code: "E_INVALID_FILENAME", message: "Invalid filename" } });
        }
        try {
          const wav = await readFile(join(rendersDir, name));
          res.writeHead(200, { "Content-Type": "audio/wav", "Access-Control-Allow-Origin": "*" });
          res.end(wav);
        } catch (err) {
          if (err?.code === "ENOENT") {
            return sendJson(res, 404, { ok: false, error: { code: "E_NOT_FOUND", message: `Render not found: ${name}` } });
          }
          throw err;
        }
        return;
      }

      if (req.method === "POST" && path === "/api/hobbes/validate") {
        const body = await readJsonBody(req);
        const { compiled } = await compileScore(body.code, body);
        return sendJson(res, compiled.ok ? 200 : 422, {
          ...compiled,
          ...(!compiled.ok && compiled.errors?.[0] ? { error: compiled.errors[0] } : {}),
          visualEventCount: compiled.visualEvents?.length ?? 0,
          visualEventsPreview: compiled.visualEvents?.slice(0, 32) ?? [],
          sampleEventsPreview: compiled.vastPlan?.events?.slice(0, 32) ?? [],
        });
      }

      if (req.method === "POST" && path === "/api/hobbes/render") {
        const body = await readJsonBody(req);
        const rendered = await renderOffline(body.code, body);
        return sendJson(res, rendered.ok ? 200 : 422, {
          ...rendered,
          ...(!rendered.ok && rendered.errors?.[0] ? { error: rendered.errors[0] } : {}),
        });
      }

      if (req.method === "POST" && path === "/api/hobbes/eval") {
        const body = await readJsonBody(req);
        const { compiled, worker } = await compileScore(body.code, body, true);
        if (!compiled.ok) return sendJson(res, 422, compiled);
        if (compiled.vastPlan.channels.length === 0) {
          worker.close();
          await stopLive(true);
          return sendJson(res, 200, { ok: true, mode: compiled.mode, channelMap: [], strudelLanes: compiled.strudelLanes });
        }
        try {
          await stopLive(true);
          await ensureAudioPower();
          for (const { op, ...payload } of compiled.tier2Ops) await native.send(op, payload);
          epoch++;
          const live = (active = { worker, epoch, cps: compiled.cps, cursor: 0 });
          await feedLive(live);
          live.timer = setInterval(() => feedLive(live).catch(() => stopLive(true)), 50);
          live.timer.unref();
          const state = {
            ok: true,
            playing: true,
            epoch,
            mode: compiled.mode,
            bpm: compiled.bpm,
            cps: compiled.cps,
            channelMap: compiled.channelMap,
            strudelLanes: compiled.strudelLanes,
            ccBindings: compiled.ccBindings,
            warnings: compiled.warnings,
          };
          broadcast({ type: "hobbesState", ...state });
          return sendJson(res, 200, state);
        } catch (err) {
          worker.close();
          throw err;
        }
      }

      if (req.method === "POST" && path === "/api/hobbes/hush") {
        const body = await readJsonBody(req);
        await stopLive(body.releaseActive !== false);
        return sendJson(res, 200, { ok: true, epoch });
      }

      if (req.method === "POST" && path === "/api/hobbes/bake-song") {
        const body = await readJsonBody(req);
        const { compiled } = await compileScore(body.code, body);
        if (!compiled.ok) return sendJson(res, 422, { ...compiled, ...(compiled.errors?.[0] ? { error: compiled.errors[0] } : {}) });
        const song = compileToSongTracks(compiled, { title: body.title });
        return sendJson(res, 200, { ok: true, song });
      }

      sendJson(res, 404, { ok: false, error: { code: "E_NOT_FOUND", message: `Route not found: ${req.method} ${path}` } });
    } catch (error) {
      const status = error?.httpStatus || 500;
      sendJson(res, status, {
        ok: false,
        error: {
          code: error?.code || (status === 500 ? "E_INTERNAL" : "E_BAD_REQUEST"),
          message: error?.message ?? String(error),
          ...(error?.details ? { details: error.details } : {}),
        },
      });
    }
  });

  const wss = new WebSocketServer({ server: httpServer, path: "/events" });
  wss.on("connection", (ws) => {
    clients.add(ws);
    ws.on("close", () => clients.delete(ws));
  });

  await new Promise((resolvePromise) => httpServer.listen(port, "127.0.0.1", resolvePromise));
  const address = httpServer.address();

  return {
    port: address.port,
    url: `http://127.0.0.1:${address.port}`,
    native,
    vastSchema,
    effectSchema,
    async close() {
      closed = true;
      await stopLive(true).catch(() => {});
      for (const ws of clients) ws.terminate();
      await new Promise((r) => wss.close(r));
      await new Promise((r) => httpServer.close(r));
      native.close();
    },
  };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  createHobbesServer().then((srv) => {
    console.log(`Hobbes K2000 bridge listening at ${srv.url} (${srv.native.catalog.patches.length} patches)`);
  });
}

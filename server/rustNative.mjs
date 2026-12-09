import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(HERE, "..");

const schedulerOps = new Set(["scheduleBatch", "scheduleCancel", "clockPing"]);

export function loadVastSchema(native) {
  if (native.vastSchema) return Promise.resolve(native.vastSchema);
  native.schemaRequest ??= native
    .send("getVastSchema")
    .then(({ schema }) => {
      if (!schema) throw new Error("Missing VAST schema");
      native.vastSchema = schema;
      return schema;
    })
    .finally(() => {
      native.schemaRequest = null;
    });
  return native.schemaRequest;
}

export function loadEffectSchema(native) {
  if (native.effectSchema) return Promise.resolve(native.effectSchema);
  native.effectSchemaRequest ??= native
    .send("getEffectSchema")
    .then(({ schema }) => {
      if (!schema) throw new Error("Missing effect schema");
      native.effectSchema = schema;
      return schema;
    })
    .finally(() => {
      native.effectSchemaRequest = null;
    });
  return native.effectSchemaRequest;
}

export class RustVastInstrument {
  constructor(repoRoot = REPO_ROOT, bundleDir = null) {
    this.repoRoot = resolve(repoRoot);
    this.bundleDir = bundleDir ? resolve(bundleDir) : join(this.repoRoot, "assets/bundle");
    this.serial = 0;
    this.pending = new Map();
    this.onMeter = () => {};
    this.onExit = () => {};
    this.alive = false;
    this.catalog = null;
    this.engineState = null;

    const releaseBin = join(this.repoRoot, "engine-rs/target/release/vast-host");
    const debugBin = join(this.repoRoot, "engine-rs/target/debug/vast-host");
    const binary = existsSync(releaseBin) ? releaseBin : debugBin;
    if (!existsSync(binary)) {
      throw new Error(`vast-host binary not found at ${releaseBin} or ${debugBin}`);
    }
    this.binaryPath = binary;

    this.proc = spawn(binary, ["--instrument-bridge", "--bundle-dir", this.bundleDir], {
      cwd: this.repoRoot,
      stdio: ["pipe", "pipe", "pipe"],
    });
    this.alive = true;

    let readySettled = false;
    let resolveReady;
    let rejectReady;
    this.ready = new Promise((resolvePromise, rejectPromise) => {
      resolveReady = (v) => {
        if (readySettled) return;
        readySettled = true;
        resolvePromise(v);
      };
      rejectReady = (err) => {
        if (readySettled) return;
        readySettled = true;
        rejectPromise(err);
      };
    });

    const readyTimer = setTimeout(() => {
      rejectReady(new Error("vast-host --instrument-bridge startup timed out (30s)"));
      this.close();
    }, 30_000);

    this.proc.stdin.on("error", (err) => {
      console.error("[vast-host stdin error]", err.message);
    });

    this.proc.on("error", (err) => {
      this.alive = false;
      clearTimeout(readyTimer);
      rejectReady(err);
    });

    let stdoutBuffer = "";
    this.proc.stdout.setEncoding("utf8");
    this.proc.stdout.on("data", (chunk) => {
      stdoutBuffer += chunk;
      let idx;
      while ((idx = stdoutBuffer.indexOf("\n")) >= 0) {
        const line = stdoutBuffer.slice(0, idx).trim();
        stdoutBuffer = stdoutBuffer.slice(idx + 1);
        if (!line) continue;
        let msg;
        try {
          msg = JSON.parse(line);
        } catch {
          continue;
        }
        if (msg.type === "ready") {
          clearTimeout(readyTimer);
          this.catalog = {
            protocol: msg.protocol || "seance-instrument-v1",
            engine: msg.engine || "vast-host-rs",
            patches: msg.patches || [],
            factoryEffects: msg.factoryEffects || [],
            userEffects: msg.userEffects || [],
            userSetups: msg.userSetups || [],
            userSongs: msg.userSongs || [],
            userSamples: msg.userSamples || [],
            userKeymaps: msg.userKeymaps || [],
            intonations: msg.intonations || [],
            velocityMaps: msg.velocityMaps || [],
            pressureMaps: msg.pressureMaps || [],
          };
          this.engineState = msg.state || null;
          Promise.all([loadVastSchema(this), loadEffectSchema(this)]).then(
            () => resolveReady(this.catalog),
            rejectReady,
          );
        } else if (msg.type === "fatal") {
          clearTimeout(readyTimer);
          rejectReady(new Error(msg.error || "vast-host fatal error"));
        } else if (msg.type === "error") {
          console.error("[vast-host protocol error]", msg.error || "Unknown error");
        } else if (msg.type === "ack") {
          const task = this.pending.get(msg.id);
          if (!task) continue;
          clearTimeout(task.timer);
          this.pending.delete(msg.id);
          if (msg.ok) task.resolve(msg);
          else task.reject(new Error(msg.error || `vast-host rejected ${task.op}`));
        }
      }
    });

    this.proc.stderr.setEncoding("utf8");
    this.proc.stderr.on("data", (chunk) => {
      const text = chunk.trim();
      if (text) console.error("[vast-host stderr]", text.slice(0, 500));
    });

    this.proc.on("exit", (code, signal) => {
      this.alive = false;
      clearTimeout(readyTimer);
      const exitErr = new Error(`vast-host exited (code=${code}, signal=${signal})`);
      rejectReady(exitErr);
      for (const [, task] of this.pending) {
        clearTimeout(task.timer);
        task.reject(exitErr);
      }
      this.pending.clear();
      this.onExit(code, signal);
    });
  }

  send(op, payload = {}, timeoutMs = 15_000) {
    if (!this.alive) {
      return Promise.reject(new Error("vast-host process is not running"));
    }
    const id = ++this.serial;
    const msg = { ...payload, id, op };
    return new Promise((resolvePromise, rejectPromise) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        rejectPromise(new Error(`vast-host timeout for op=${op} id=${id}`));
      }, timeoutMs);
      this.pending.set(id, { resolve: resolvePromise, reject: rejectPromise, timer, op });
      try {
        this.proc.stdin.write(`${JSON.stringify(msg)}\n`);
      } catch (err) {
        clearTimeout(timer);
        this.pending.delete(id);
        rejectPromise(err);
      }
    });
  }

  sendFast(op, payload = {}) {
    if (!schedulerOps.has(op)) throw new Error("Unknown scheduler operation");
    return this.send(op, payload);
  }

  close() {
    if (!this.alive) return;
    this.alive = false;
    try {
      this.proc.stdin.write(`${JSON.stringify({ id: ++this.serial, op: "quit" })}\n`);
      this.proc.stdin.end();
    } catch {}
    setTimeout(() => {
      try {
        this.proc.kill("SIGTERM");
      } catch {}
    }, 250).unref();
  }
}

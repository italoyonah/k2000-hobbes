import { execFile } from "node:child_process";
import { mkdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { promisify } from "node:util";
import { runtimeError, scoreError } from "./errors.mjs";
import { computeHealth } from "./wasmEngine.mjs";

const execFileAsync = promisify(execFile);

export class NativeEngineAdapter {
  constructor(assetStore) {
    this.assetStore = assetStore;
  }

  async renderPlan(plan, { outPath = null, voiceCapacity = 24 } = {}) {
    const bin = this.assetStore.nativeHostPath;
    if (!bin) {
      throw runtimeError(
        "E_NATIVE_ENGINE_MISSING",
        "Native vast-host binary not found. Use the default WASM engine (--engine wasm) or build engine-rs.",
        { hint: "Run `cd engine-rs && cargo build --release -p vast-host` or omit --native." },
      );
    }

    const t0 = performance.now();
    const id = `${process.pid}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const planPath = join(tmpdir(), `hobbes-plan-${id}.json`);
    const metricsPath = join(tmpdir(), `hobbes-metrics-${id}.json`);
    const wavPath = outPath ? resolve(outPath) : join(tmpdir(), `hobbes-out-${id}.wav`);

    const effectivePlan = { ...plan, voiceCapacity };
    await mkdir(dirname(wavPath), { recursive: true });
    await writeFile(planPath, JSON.stringify(effectivePlan));

    try {
      await execFileAsync(
        bin,
        [
          "--bundle-dir",
          this.assetStore.bundleDir,
          "--render-vast-plan",
          planPath,
          "--out",
          wavPath,
          "--metrics-out",
          metricsPath,
        ],
        { maxBuffer: 16 * 1024 * 1024 },
      );
    } catch (err) {
      throw scoreError("E_INVALID_PLAN", `vast-host render failed: ${err.stderr || err.message}`);
    } finally {
      await rm(planPath, { force: true });
    }

    const metrics = JSON.parse(await readFile(metricsPath, "utf8"));
    await rm(metricsPath, { force: true });

    let outBytes = 0;
    if (outPath) {
      outBytes = (await stat(wavPath)).size;
    } else {
      await rm(wavPath, { force: true });
    }

    const renderTimeMs = Math.max(1, Math.round(performance.now() - t0));
    const realtimeFactor = Number(
      ((metrics.durationSec || 0) / (renderTimeMs / 1000)).toFixed(2),
    );

    return {
      engine: "native",
      outPath: outPath ? wavPath : null,
      outBytes,
      renderTimeMs,
      realtimeFactor,
      downloadedSamples: [],
      stems: [],
      metrics,
      health: computeHealth(metrics),
    };
  }
}

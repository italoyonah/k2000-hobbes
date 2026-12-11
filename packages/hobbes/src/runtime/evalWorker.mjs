import { parentPort, workerData } from "node:worker_threads";
const _origLog = console.log;
const _origInfo = console.info;
const _origWarn = console.warn;
console.log = () => {};
console.info = () => {};
console.warn = () => {};
const { compileHobbes } = await import("../compiler.mjs");
const { compileToSongTracks } = await import("../songBridge.mjs");
console.log = _origLog;
console.info = _origInfo;
console.warn = _origWarn;
import { AssetStore } from "./assetStore.mjs";

const store = new AssetStore(workerData || {});
const schema = await store.getSchema();

parentPort.on("message", async (msg) => {
  const { id, op, code, opts } = msg;
  try {
    if (op === "compile") {
      const res = await compileHobbes(code, {
        catalog: schema.catalog,
        vastSchema: schema.vastSchema,
        effectSchema: schema.effectSchema,
        ...opts,
      });
      // Strip non-cloneable Pattern functions before postMessage
      const safe = {
        ok: res.ok,
        mode: res.mode,
        bpm: res.bpm,
        cps: res.cps,
        cycles: res.cycles,
        startCycle: res.startCycle,
        beatsPerCycle: res.beatsPerCycle,
        durationSec: res.summary?.durationSec ?? res.durationSec ?? 0,
        channelMap: res.channelMap,
        ccBindings: res.ccBindings,
        compatMappings: res.compatMappings,
        strudelLaneCount: Array.isArray(res.strudelLanes) ? res.strudelLanes.length : 0,
        summary: res.summary,
        warnings: res.warnings,
        errors: res.errors,
        vastPlan: res.vastPlan,
      };
      parentPort.postMessage({ id, ok: true, result: safe });
    } else if (op === "bakeSong") {
      const compiled = await compileHobbes(code, {
        catalog: schema.catalog,
        vastSchema: schema.vastSchema,
        effectSchema: schema.effectSchema,
        ...opts,
      });
      const res = compileToSongTracks(compiled, { title: opts?.title });
      parentPort.postMessage({ id, ok: true, result: res });
    } else {
      parentPort.postMessage({ id, ok: false, error: `Unknown worker op: ${op}` });
    }
  } catch (err) {
    parentPort.postMessage({
      id,
      ok: false,
      error: String(err?.message || err),
      stack: err?.stack,
    });
  }
});

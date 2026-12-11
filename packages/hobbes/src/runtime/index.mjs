import { mkdir, writeFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Worker } from "node:worker_threads";
let _hobbesMods = null;
async function loadHobbesCompilerMods() {
  if (_hobbesMods) return _hobbesMods;
  const origLog = console.log;
  const origInfo = console.info;
  const origWarn = console.warn;
  console.log = () => {};
  console.info = () => {};
  console.warn = () => {};
  try {
    const [comp, song, auto] = await Promise.all([
      import("../compiler.mjs"),
      import("../songBridge.mjs"),
      import("../autocomplete.mjs"),
    ]);
    _hobbesMods = {
      compileHobbes: comp.compileHobbes,
      compileToSongTracks: song.compileToSongTracks,
      HOBBES_METHOD_DOCS: auto.HOBBES_METHOD_DOCS,
    };
  } finally {
    console.log = origLog;
    console.info = origInfo;
    console.warn = origWarn;
  }
  return _hobbesMods;
}
import { AssetStore } from "./assetStore.mjs";
import { HobbesError, runtimeError, scoreError, usageError } from "./errors.mjs";
import { NativeEngineAdapter } from "./nativeEngine.mjs";
import { detectAudioPlayer, spawnWavPlayback } from "./player.mjs";
import { encodeReplUrl, openBrowserUrl, startReplServer } from "./replLauncher.mjs";
import { WasmEngineHost } from "./wasmEngine.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const WORKER_PATH = resolve(__dirname, "evalWorker.mjs");

class EvalWorkerPool {
  constructor(workerData, timeoutMs = 6000) {
    this.workerData = workerData;
    this.timeoutMs = timeoutMs;
    this.worker = null;
    this.seq = 0;
    this.pending = new Map();
  }

  _ensureWorker() {
    if (this.worker) return this.worker;
    const w = new Worker(WORKER_PATH, { workerData: this.workerData });
    w.on("message", (msg) => {
      const entry = this.pending.get(msg.id);
      if (!entry) return;
      clearTimeout(entry.timer);
      this.pending.delete(msg.id);
      if (msg.ok) entry.resolve(msg.result);
      else entry.reject(scoreError("E_EVAL_RUNTIME", msg.error || "Score evaluation failed"));
    });
    w.on("error", (err) => {
      for (const [, p] of this.pending) {
        clearTimeout(p.timer);
        p.reject(runtimeError("E_EVAL_RUNTIME", err.message));
      }
      this.pending.clear();
      this.worker = null;
    });
    w.on("exit", () => {
      this.worker = null;
    });
    this.worker = w;
    return w;
  }

  call(op, code, opts) {
    const w = this._ensureWorker();
    const id = ++this.seq;
    return new Promise((resolvePromise, rejectPromise) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        this.dispose();
        rejectPromise(
          runtimeError(
            "E_EVAL_TIMEOUT",
            `Score evaluation timed out after ${this.timeoutMs} ms.`,
            { hint: "Check for infinite loops or very high cycle/event counts." },
          ),
        );
      }, this.timeoutMs);
      this.pending.set(id, { resolve: resolvePromise, reject: rejectPromise, timer });
      w.postMessage({ id, op, code, opts });
    });
  }

  async dispose() {
    if (!this.worker) return;
    const w = this.worker;
    this.worker = null;
    for (const [, p] of this.pending) clearTimeout(p.timer);
    this.pending.clear();
    await w.terminate();
  }
}

export async function createHobbesRuntime(opts = {}) {
  const assetStore = new AssetStore(opts);
  const wasmEngine = new WasmEngineHost(assetStore);
  const nativeEngine = new NativeEngineAdapter(assetStore);
  const defaultEngine = opts.engine || "wasm";
  const evalTimeoutMs = Number(opts.evalTimeoutMs ?? 6000);
  const isolateEval = Boolean(opts.isolateEval);
  const workerPool = isolateEval
    ? new EvalWorkerPool(
        {
          bundleDir: assetStore.bundleDir,
          cacheDir: assetStore.cacheDir,
          wasmPath: assetStore.wasmPath,
          offline: assetStore.offline,
        },
        evalTimeoutMs,
      )
    : null;

  async function _compile(code, compileOpts = {}) {
    const mode = compileOpts.mode ?? "strict";
    const normalizedOpts = {
      mode,
      cycles: compileOpts.cycles ?? 2,
      startCycle: compileOpts.startCycle ?? 0,
      endCycle: compileOpts.endCycle,
      solo: compileOpts.solo,
      mute: compileOpts.mute,
      tailSeconds: compileOpts.tailSeconds ?? 0.75,
      beatsPerCycle: compileOpts.beatsPerCycle ?? 4,
      bpm: compileOpts.bpm,
      defaultPatch: compileOpts.defaultPatch,
      allowHydraNoop: compileOpts.allowHydraNoop ?? mode !== "strict",
    };

    let res;
    if (workerPool) {
      res = await workerPool.call("compile", code, normalizedOpts);
    } else {
      const [{ compileHobbes }, schema] = await Promise.all([loadHobbesCompilerMods(), assetStore.getSchema()]);
      res = await compileHobbes(code, {
        catalog: schema.catalog,
        vastSchema: schema.vastSchema,
        effectSchema: schema.effectSchema,
        ...normalizedOpts,
      });
    }

    const strudelLaneCount =
      typeof res.strudelLaneCount === "number"
        ? res.strudelLaneCount
        : Array.isArray(res.strudelLanes)
          ? res.strudelLanes.length
          : 0;
    const warnings = Array.isArray(res.warnings) ? [...res.warnings] : [];
    if (res.mode === "hybrid" && strudelLaneCount > 0) {
      warnings.push({
        code: "W_HYBRID_STRUDEL_LANES_SKIPPED",
        message: `${strudelLaneCount} Strudel/Superdough lane(s) are browser-only and will not render in offline K2000 WASM audio.`,
        hint: "Add .prog(...) to route a lane to K2000 VAST or use --mode strict / --mode compat.",
      });
    }

    const patchIdx = await assetStore.getPatchIndex();
    const byId = new Map(patchIdx.patches.map((p) => [p.id.toLowerCase(), p]));
    const channelDetails = [];
    const missingRamSamples = [];

    for (const ch of res.channelMap || []) {
      const pEntry = ch.patch ? byId.get(String(ch.patch).toLowerCase()) : null;
      const missing = pEntry ? assetStore.getMissingSamplesForPatch(pEntry) : [];
      for (const m of missing) {
        missingRamSamples.push({ patch: ch.patch, bank: pEntry.bank, ...m });
      }
      channelDetails.push({
        name: ch.name || `$ch${(ch.channel ?? 0) + 1}`,
        channel: ch.channel,
        patch: ch.patch,
        patchName: pEntry?.name || ch.patchName || null,
        bus: ch.bus || "program",
        pan: ch.pan ?? 0,
        gainDB: ch.gainDB ?? 0,
        sampleKind: pEntry?.sampleKind || "rom",
        samplesReady: missing.length === 0,
      });
    }

    return {
      ok: Boolean(res.ok),
      mode: res.mode,
      bpm: res.bpm,
      cps: res.cps,
      cycles: res.cycles,
      startCycle: res.startCycle,
      beatsPerCycle: res.beatsPerCycle,
      durationSec: res.summary?.durationSec ?? res.durationSec ?? 0,
      channels: channelDetails,
      ccBindings: res.ccBindings || [],
      compatMappings: res.compatMappings || [],
      summary: {
        channelCount: channelDetails.length,
        eventCount: res.summary?.eventCount ?? res.vastPlan?.events?.length ?? 0,
        visualEventCount: res.summary?.visualEventCount ?? 0,
        strudelLaneCount,
        missingRamSamples: missingRamSamples.length,
      },
      missingRamSamples,
      warnings,
      errors: (res.errors || []).map((err) => {
        if (!Array.isArray(err?.details?.candidates)) return err;
        const enriched = err.details.candidates
          .map((c) => {
            const p = c?.id ? byId.get(String(c.id).toLowerCase()) : null;
            if (!p) return c;
            return {
              ...c,
              bank: p.bank,
              algorithm: p.algorithm,
              sampleKind: p.sampleKind,
              samplesReady: assetStore.isPatchSamplesReady(p),
            };
          })
          .sort((a, b) =>
            a.sampleKind === b.sampleKind
              ? String(a.id).localeCompare(String(b.id))
              : a.sampleKind === "rom"
                ? -1
                : 1,
          );
        return { ...err, details: { ...err.details, candidates: enriched } };
      }),
      vastPlan: res.vastPlan || null,
    };
  }

  const runtime = {
    assetStore,

    async listPatches(query = {}) {
      const idx = await assetStore.getPatchIndex();
      let rows = idx.patches;

      if (query.search) {
        const terms = String(query.search)
          .toLowerCase()
          .trim()
          .split(/\s+/)
          .filter(Boolean);
        rows = rows.filter((p) => {
          const hay = `${p.id} ${p.name} ${p.bank} ${p.fxPresetName || ""} ${(p.keymaps || []).join(" ")}`.toLowerCase();
          return terms.every((t) => hay.includes(t));
        });
      }
      if (query.bank) {
        const b = String(query.bank).toLowerCase().replace(/\.krz$/i, "");
        rows = rows.filter((p) => p.bank.toLowerCase().replace(/\.krz$/i, "") === b);
      }
      if (query.alg !== undefined && query.alg !== null) {
        const algNum = Number(query.alg);
        if (!Number.isInteger(algNum) || algNum < 1 || algNum > 31) {
          throw usageError("E_INVALID_FLAG", `--alg must be an integer 1..31 (got ${query.alg})`);
        }
        rows = rows.filter((p) => p.algorithm === algNum || (p.algorithms || []).includes(algNum));
      }
      if (query.sampleKind === "rom") {
        rows = rows.filter((p) => p.sampleKind === "rom");
      } else if (query.sampleKind === "ram") {
        rows = rows.filter((p) => p.sampleKind === "ram");
      }
      if (query.minLayers !== undefined && query.minLayers !== null) {
        const ml = Number(query.minLayers);
        rows = rows.filter((p) => p.layers >= ml);
      }
      if (query.cachedOnly) {
        rows = rows.filter((p) => assetStore.isPatchSamplesReady(p));
      }

      const total = rows.length;
      const offset = Math.max(0, Number(query.offset ?? 0) | 0);
      const limit = Math.max(1, Math.min(500, Number(query.limit ?? 25) | 0));
      const slice = rows.slice(offset, offset + limit).map((p) => ({
        id: p.id,
        name: p.name,
        bank: p.bank,
        algorithm: p.algorithm,
        layers: p.layers,
        sampleKind: p.sampleKind,
        samplesReady: assetStore.isPatchSamplesReady(p),
        fxPresetId: p.fxPresetId,
        fxPresetName: p.fxPresetName,
        fxWetPercent: p.fxWetPercent,
        mono: p.mono,
        portamento: p.portamento,
      }));

      return {
        ok: true,
        total,
        limit,
        offset,
        hasMore: offset + slice.length < total,
        patches: slice,
      };
    },

    async listBanks({ search = null, limit = 50, offset = 0 } = {}) {
      const manifest = await assetStore.getManifest();
      let banks = manifest.banks || [];
      if (search) {
        const q = String(search).toLowerCase();
        banks = banks.filter((b) => b.bankFile.toLowerCase().includes(q));
      }
      const total = banks.length;
      const off = Math.max(0, Number(offset ?? 0) | 0);
      const lim = Math.max(1, Math.min(500, Number(limit ?? 50) | 0));
      const slice = banks.slice(off, off + lim).map((b) => {
        const uniqueRels = [...new Set(Object.values(b.sampleMap || {}))];
        const cached = uniqueRels.filter((r) => assetStore.isSampleAvailable(r)).length;
        return {
          bankFile: b.bankFile,
          patchCount: b.patchCount,
          ramSampleCount: uniqueRels.length,
          cachedRamSamples: cached,
          ready: cached === uniqueRels.length,
        };
      });
      return {
        ok: true,
        total,
        limit: lim,
        offset: off,
        hasMore: off + slice.length < total,
        banks: slice,
      };
    },

    async inspectPatch(selector) {
      const entry = await assetStore.resolvePatchSelector(selector);
      const schema = await assetStore.getSchema();
      const catPatch = (schema?.catalog?.patches || []).find(
        (p) => p.id?.toLowerCase() === entry.id.toLowerCase(),
      );
      const { patch: rawPatch } = await assetStore.loadPatchObject(entry.id);
      const ramSamples = (entry.ramSamples || []).map((s) => {
        const local = assetStore.resolveLocalSamplePath(s.relPath);
        return {
          key: s.key,
          file: s.file,
          relPath: s.relPath || null,
          cached: Boolean(local),
        };
      });
      return {
        ok: true,
        patch: {
          id: entry.id,
          name: entry.name,
          bank: entry.bank,
          recordId: entry.recordId,
          algorithm: entry.algorithm,
          algorithms: entry.algorithms,
          layers: entry.layers,
          sampleKind: entry.sampleKind,
          samplesReady: assetStore.isPatchSamplesReady(entry),
          fxPresetId: entry.fxPresetId,
          fxPresetName: entry.fxPresetName,
          fxWetPercent: entry.fxWetPercent,
          mono: entry.mono,
          portamento: entry.portamento,
          keymaps: entry.keymaps || [],
          layerMeta: (() => {
            const fnById = new Map((schema?.vastSchema?.dspFunctions || []).map((f) => [f.id, f.name]));
            const srcById = new Map((schema?.vastSchema?.controlSources || []).map((s) => [s.index, s.name]));
            const resolveCtrl = (v) => (typeof v === "number" ? (srcById.get(v) ?? v) : v);
            return (catPatch?.layerMeta || []).map((layer) => {
              const slots = {};
              for (const [slotKey, fnId] of Object.entries(layer.slots || {})) {
                slots[slotKey] =
                  typeof fnId === "number" ? { id: fnId, name: fnById.get(fnId) || String(fnId) } : fnId;
              }
              const blocks = {};
              for (const [bKey, bVal] of Object.entries(layer.blocks || {})) {
                if (!bVal || typeof bVal !== "object") {
                  blocks[bKey] = bVal;
                  continue;
                }
                const resolved = { ...bVal };
                if ("control" in resolved) resolved.control = resolveCtrl(resolved.control);
                if ("depth_ctrl" in resolved) resolved.depth_ctrl = resolveCtrl(resolved.depth_ctrl);
                if ("source2" in resolved) resolved.source2 = resolveCtrl(resolved.source2);
                blocks[bKey] = resolved;
              }
              return { ...layer, slots, blocks };
            });
          })(),
          ramSamples,
          effect: rawPatch.effect || null,
          example: `note("c3 e3 g3").prog("${entry.id}")`,
        },
      };
    },

    async listFx({ kind = "presets", search = null } = {}) {
      const schema = await assetStore.getSchema();
      const configs = schema?.effectSchema?.configurations || [];
      const cfgById = new Map(configs.map((c) => [c.id, c]));

      if (kind === "configs") {
        let rows = configs.map((c) => ({
          id: c.id,
          name: c.name,
          kind: c.kind,
          parameterCount: (c.parameters || []).length,
          realtimeControllers: c.realtimeControllers || [],
        }));
        if (search) {
          const q = String(search).toLowerCase();
          rows = rows.filter(
            (r) =>
              r.name.toLowerCase().includes(q) ||
              String(r.kind || "").toLowerCase().includes(q) ||
              String(r.id) === q,
          );
        }
        return { ok: true, kind: "configs", total: rows.length, configs: rows };
      }

      const rawPresets = await assetStore.getFactoryEffects();
      let rows = rawPresets.map((p) => {
        const cfg = cfgById.get(p.configuration_id);
        return {
          id: p.id,
          name: p.name,
          configurationId: p.configuration_id,
          configurationName: cfg?.name || null,
          configurationKind: cfg?.kind || null,
          realtimeControllers: cfg?.realtimeControllers || [],
        };
      });
      if (search) {
        const q = String(search).toLowerCase();
        rows = rows.filter(
          (r) =>
            r.name.toLowerCase().includes(q) ||
            String(r.configurationName || "").toLowerCase().includes(q) ||
            String(r.configurationKind || "").toLowerCase().includes(q) ||
            String(r.id) === q,
        );
      }
      return { ok: true, kind: "presets", total: rows.length, presets: rows };
    },

    async inspectFx(idOrName, { kind = null } = {}) {
      const schema = await assetStore.getSchema();
      const configs = schema?.effectSchema?.configurations || [];
      const cfgById = new Map(configs.map((c) => [c.id, c]));
      const rawPresets = await assetStore.getFactoryEffects();
      const raw = String(idOrName ?? "").trim();
      const num = /^\d+$/.test(raw) ? Number(raw) : null;
      const lower = raw.toLowerCase();

      if (kind !== "config") {
        const preset =
          (num !== null && rawPresets.find((p) => p.id === num)) ||
          rawPresets.find((p) => p.name.toLowerCase() === lower) ||
          rawPresets.find((p) => p.name.toLowerCase().includes(lower));
        if (preset) {
          const cfg = cfgById.get(preset.configuration_id);
          const words = preset.parameter_words || [];
          const parameters = (cfg?.parameters || []).map((param) => ({
            index: param.index,
            label: param.label,
            min: param.min,
            max: param.max,
            unit: param.unit || "",
            choices: param.choices || null,
            wordIndex: param.wordIndex,
            defaultValue: param.wordIndex !== undefined ? (words[param.wordIndex] ?? null) : null,
          }));
          return {
            ok: true,
            kind: "preset",
            preset: {
              id: preset.id,
              name: preset.name,
              configurationId: preset.configuration_id,
              configurationName: cfg?.name || null,
              configurationKind: cfg?.kind || null,
              parameterWords: words,
              realtimeControllers: cfg?.realtimeControllers || [],
              parameters,
              example: `k2fx({ mode: "master", preset: "${preset.name}", wet: 45 })`,
            },
          };
        }
      }

      const cfg =
        (num !== null && configs.find((c) => c.id === num)) ||
        configs.find((c) => c.name.toLowerCase() === lower) ||
        configs.find((c) => c.name.toLowerCase().includes(lower));
      if (cfg) {
        return {
          ok: true,
          kind: "config",
          config: {
            id: cfg.id,
            name: cfg.name,
            kind: cfg.kind,
            realtimeControllers: cfg.realtimeControllers || [],
            parameters: cfg.parameters || [],
            example: `k2fx({ mode: "master", config: "${cfg.name}", wet: 40 })`,
          },
        };
      }

      throw scoreError(
        kind === "config" ? "E_INVALID_FX_CONFIG" : "E_INVALID_FX_PRESET",
        `Unknown DigiTech FX ${kind || "preset/config"} "${raw}".`,
        { hint: "Run hobbes fx presets --json or hobbes fx configs --json." },
      );
    },

    async getSchema({ section = "summary", alg = null, fn = null, search = null, writableOnly = false } = {}) {
      const schema = await assetStore.getSchema();
      const vast = schema.vastSchema || {};
      const fx = schema.effectSchema || {};
      const cat = schema.catalog || {};
      const fnById = new Map((vast.dspFunctions || []).map((f) => [f.id, f]));

      if (alg !== null && alg !== undefined) {
        const algNum = Number(alg);
        const row = (vast.algorithms || []).find((a) => a.number === algNum);
        if (!row) {
          throw usageError("E_INVALID_FLAG", `Invalid VAST algorithm ${alg} (expected 1..31)`);
        }
        return {
          ok: true,
          section: "algorithm",
          algorithm: {
            ...row,
            slots: (row.slots || []).map((s) => ({
              ...s,
              defaultFunctionName: fnById.get(s.defaultFunction)?.name || null,
              allowedFunctionNames: (s.allowedFunctions || []).map((id) => ({
                id,
                name: fnById.get(id)?.name || String(id),
              })),
            })),
          },
        };
      }

      if (fn !== null && fn !== undefined) {
        const raw = String(fn).trim();
        const num = /^\d+$/.test(raw) ? Number(raw) : null;
        const norm = (t) =>
          String(t)
            .toUpperCase()
            .replaceAll("LOWPASS", "LOPASS")
            .replaceAll("HIGHPASS", "HIPASS")
            .replace(/[^A-Z0-9+!]/g, "");
        const match =
          (num !== null && (vast.dspFunctions || []).find((f) => f.id === num)) ||
          (vast.dspFunctions || []).find((f) => norm(f.name) === norm(raw)) ||
          (vast.dspFunctions || []).find((f) => norm(f.name).includes(norm(raw)));
        if (!match) {
          throw scoreError("E_INVALID_DSP_FN", `Unknown DSP function "${raw}".`, {
            hint: "Run hobbes schema get --section functions --json to list all 66 DSP functions.",
          });
        }
        const compatibleSlots = [];
        for (const a of vast.algorithms || []) {
          for (const s of a.slots || []) {
            if ((s.allowedFunctions || []).includes(match.id)) {
              compatibleSlots.push({ alg: a.number, slot: s.slot, span: s.span });
            }
          }
        }
        return {
          ok: true,
          section: "function",
          function: { ...match, compatibleSlots },
        };
      }

      const q = search ? String(search).toLowerCase() : null;
      const filterBy = (arr, fnText) => (!q ? arr : arr.filter((x) => fnText(x).toLowerCase().includes(q)));

      switch (section) {
        case "summary":
          return {
            ok: true,
            section: "summary",
            counts: {
              patches: (cat.patches || []).length,
              keymaps: (vast.keymaps || []).length,
              algorithms: (vast.algorithms || []).length,
              dspFunctions: (vast.dspFunctions || []).length,
              controlSources: (vast.controlSources || []).length,
              lfoShapes: (vast.lfoShapes || []).length,
              funOperations: (vast.funOperations || []).length,
              fxPresets: (cat.factoryEffects || []).length,
              fxConfigs: (fx.configurations || []).length,
              intonations: (cat.intonations || []).length,
              velocityMaps: (cat.velocityMaps || []).length,
              pressureMaps: (cat.pressureMaps || []).length,
            },
            limits: {
              channels: 16,
              layers: 32,
              buses: ["A", "B", "C", "D"],
              bpm: [20, 300],
              tailSeconds: [0, 30],
              lengthSecondsMax: 120,
              voiceCapacity: [1, 64],
            },
            shorthands: {
              cutoff: "Frequency on compatible filter block (e.g. ALG 2 F1 2POLE LOWPASS)",
              res: "Resonance on compatible filter block",
              sep: "Separation on 4POLE LOPASS W/SEP (ALG 1 F1)",
              shape: "Shaper amount on SHAPER (ALG 8 F1)",
              wrap: "Wrap amount on WRAP (ALG 8 F1)",
              pwm: "Pulse width on PWM (ALG 8 F1)",
            },
            sections: ["algorithms", "functions", "sources", "fx", "intonations", "maps", "controls", "all"],
          };
        case "algorithms":
          return {
            ok: true,
            section,
            algorithms: filterBy(vast.algorithms || [], (a) => `${a.number} ${a.routing}`),
          };
        case "functions":
          return {
            ok: true,
            section,
            functions: filterBy(vast.dspFunctions || [], (f) => `${f.id} ${f.name} ${(f.blockNames || []).join(" ")}`),
          };
        case "sources": {
          let srcs = vast.controlSources || [];
          if (writableOnly) srcs = srcs.filter((s) => s.writable);
          return {
            ok: true,
            section,
            controlSources: filterBy(srcs, (s) => `${s.index} ${s.name}`),
            lfoShapes: vast.lfoShapes || [],
            funOperations: vast.funOperations || [],
            envLoopTypes: vast.envLoopTypes || [],
            playbackModes: vast.playbackModes || [],
          };
        }
        case "fx":
          return {
            ok: true,
            section,
            configurations: filterBy(fx.configurations || [], (c) => `${c.id} ${c.name} ${c.kind}`),
            factoryPresets: filterBy(cat.factoryEffects || [], (p) => `${p.id} ${p.name}`),
          };
        case "intonations":
          return {
            ok: true,
            section,
            intonations: filterBy(cat.intonations || [], (i) => `${i.id} ${i.name}`),
          };
        case "maps":
          return {
            ok: true,
            section,
            velocityMaps: cat.velocityMaps || [],
            pressureMaps: cat.pressureMaps || [],
          };
        case "controls": {
          const { HOBBES_METHOD_DOCS } = await loadHobbesCompilerMods();
          return {
            ok: true,
            section,
            controls: filterBy(HOBBES_METHOD_DOCS || [], (d) => `${d.label} ${d.detail || ""} ${d.info || ""}`),
          };
        }
        case "all": {
          const { HOBBES_METHOD_DOCS } = await loadHobbesCompilerMods();
          return {
            ok: true,
            section: "all",
            vastSchema: vast,
            effectSchema: fx,
            intonations: cat.intonations || [],
            velocityMaps: cat.velocityMaps || [],
            pressureMaps: cat.pressureMaps || [],
            controls: HOBBES_METHOD_DOCS || [],
          };
        }
        default:
          throw usageError(
            "E_INVALID_FLAG",
            `Unknown schema section "${section}". Valid: summary, algorithms, functions, sources, fx, intonations, maps, controls, all.`,
          );
      }
    },

    async validate(code, compileOpts = {}) {
      const compiled = await _compile(code, compileOpts);
      if (compileOpts.planOut && compiled.ok && compiled.vastPlan) {
        const p = resolve(compileOpts.planOut);
        await mkdir(dirname(p), { recursive: true });
        await writeFile(p, JSON.stringify(compiled.vastPlan, null, 2));
      }
      if (compileOpts.songOut && compiled.ok) {
        const song = await runtime.bakeSong(code, compileOpts);
        const p = resolve(compileOpts.songOut);
        await mkdir(dirname(p), { recursive: true });
        await writeFile(p, JSON.stringify(song, null, 2));
      }
      const { vastPlan, ...publicRes } = compiled;
      return {
        ...publicRes,
        ...(compileOpts.includePlan ? { vastPlan } : {}),
      };
    },

    async bakeSong(code, compileOpts = {}) {
      if (workerPool) {
        return workerPool.call("bakeSong", code, compileOpts);
      }
      const compiled = await _compile(code, compileOpts);
      if (!compiled.ok || !compiled.vastPlan) {
        const firstErr = compiled.errors?.[0];
        throw scoreError(
          firstErr?.code || "E_EVAL_RUNTIME",
          firstErr?.message || "Bake requires a valid score.",
          { hint: firstErr?.hint || null, details: { errors: compiled.errors } },
        );
      }
      const { compileToSongTracks } = await loadHobbesCompilerMods();
      return compileToSongTracks(
        {
          ok: true,
          bpm: compiled.bpm,
          cycles: compiled.cycles,
          beatsPerCycle: compiled.beatsPerCycle,
          vastPlan: compiled.vastPlan,
          channelMap: compiled.channels,
        },
        { title: compileOpts.title },
      );
    },

    async renderPlan(plan, renderOpts = {}) {
      const requestedEngine = renderOpts.engine || defaultEngine;
      const useNative =
        requestedEngine === "native" ||
        (requestedEngine === "auto" && !assetStore.wasmPath && assetStore.nativeHostPath);
      if (useNative) {
        if (renderOpts.stemsDir || renderOpts.busStems) {
          throw usageError(
            "E_INVALID_FLAG",
            "--stems and --bus-stems are supported by the default WASM engine (--engine wasm).",
          );
        }
        return nativeEngine.renderPlan(plan, renderOpts);
      }
      return wasmEngine.renderPlan(plan, renderOpts);
    },

    async render(code, renderOpts = {}) {
      const compiled = await _compile(code, renderOpts);
      if (!compiled.ok || !compiled.vastPlan) {
        const firstErr = compiled.errors?.[0];
        throw scoreError(
          firstErr?.code || "E_EVAL_RUNTIME",
          firstErr?.message || "Hobbes score failed validation.",
          {
            hint: firstErr?.hint || null,
            line: firstErr?.line ?? null,
            column: firstErr?.column ?? null,
            details: { errors: compiled.errors, warnings: compiled.warnings },
          },
        );
      }

      if (renderOpts.planOut) {
        const p = resolve(renderOpts.planOut);
        await mkdir(dirname(p), { recursive: true });
        await writeFile(p, JSON.stringify(compiled.vastPlan, null, 2));
      }

      const channelLabels = new Map();
      for (const ch of compiled.channels || []) {
        channelLabels.set(ch.channel, ch.name);
      }

      const planResult = await runtime.renderPlan(compiled.vastPlan, {
        outPath: renderOpts.metricsOnly ? null : renderOpts.outPath || null,
        stemsDir: renderOpts.stemsDir || null,
        stemsDry: Boolean(renderOpts.stemsDry),
        busStems: Boolean(renderOpts.busStems),
        voiceCapacity: Number(renderOpts.voiceCapacity ?? 24),
        engine: renderOpts.engine || defaultEngine,
        channelLabels,
      });

      return {
        ok: true,
        engine: planResult.engine,
        mode: compiled.mode,
        bpm: compiled.bpm,
        cycles: compiled.cycles,
        tailSeconds: renderOpts.tailSeconds ?? 0.75,
        outPath: planResult.outPath,
        outBytes: planResult.outBytes,
        renderTimeMs: planResult.renderTimeMs,
        realtimeFactor: planResult.realtimeFactor,
        downloadedSamples: planResult.downloadedSamples,
        channels: compiled.channels,
        stems: planResult.stems,
        metrics: planResult.metrics,
        health: planResult.health,
        warnings: compiled.warnings,
      };
    },

    setupStatus(statusOpts = {}) {
      return assetStore.setupStatus(statusOpts);
    },

    fetchSamples(fetchOpts = {}) {
      return assetStore.fetchSamples(fetchOpts);
    },

    cleanCache() {
      return assetStore.cleanCache();
    },

    encodeReplUrl(code, baseUrl) {
      return encodeReplUrl(code, baseUrl);
    },

    async startReplServer(replOpts = {}) {
      return startReplServer({ assetStore, ...replOpts });
    },

    openBrowserUrl,
    detectAudioPlayer,
    spawnWavPlayback,

    async dispose() {
      wasmEngine.dispose();
      if (workerPool) await workerPool.dispose();
    },
  };

  return runtime;
}

export { AssetStore, HobbesError, encodeReplUrl, startReplServer, detectAudioPlayer, spawnWavPlayback };

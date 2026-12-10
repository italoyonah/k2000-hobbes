/**
 * Fast, Cache-API-backed K2000 backend pre-warmed during Bardo.
 *
 * - Caches immutable core assets (vast_wasm.wasm, 8 MiB k2000_pcm.bin,
 *   factory-effects.json, k2000-schema.json.gz, bank .json.gz) in the browser
 *   Cache API (`k2000-hobbes-v1`) so repeat visits boot in ~90 ms with 0 network bytes.
 * - Decompresses & parses gzipped JSON off the main thread in a tiny Blob Worker
 *   so Bardo stays locked at 60 fps even on a cold cache.
 * - Routes AudioWorklet through a master GainNode for click-free graceful Stop
 *   (first Stop = natural K2000 AMPENV + DigiTech hall tail via `vast_hush`;
 *   second Stop = 60 ms smooth mute ramp + `vast_panic`).
 */
import { K2000Backend, parseMidiNote } from "./k2000Backend.js";
export { parseMidiNote };

const CACHE_NAME = "k2000-hobbes-v1";

const isLocalhost = () =>
  typeof location !== "undefined" &&
  (location.hostname === "localhost" || location.hostname === "127.0.0.1" || location.hostname === "::1");

let jsonWorker = null;
let jsonWorkerSeq = 0;
const jsonWorkerPending = new Map();

function getJsonWorker() {
  if (jsonWorker) return jsonWorker;
  if (typeof Worker === "undefined" || typeof Blob === "undefined") return null;
  try {
    const src = `
      self.onmessage = async (e) => {
        const { id, buf, gzip } = e.data;
        try {
          let text;
          if (gzip) {
            const ds = new DecompressionStream("gzip");
            const stream = new Blob([buf]).stream().pipeThrough(ds);
            text = await new Response(stream).text();
          } else {
            text = new TextDecoder().decode(buf);
          }
          self.postMessage({ id, data: JSON.parse(text) });
        } catch (err) {
          self.postMessage({ id, error: String(err && err.message || err) });
        }
      };
    `;
    const url = URL.createObjectURL(new Blob([src], { type: "text/javascript" }));
    jsonWorker = new Worker(url);
    jsonWorker.onmessage = (e) => {
      const { id, data, error } = e.data;
      const p = jsonWorkerPending.get(id);
      if (!p) return;
      jsonWorkerPending.delete(id);
      if (error) p.reject(new Error(error));
      else p.resolve(data);
    };
    jsonWorker.onerror = () => {
      for (const p of jsonWorkerPending.values()) p.reject(new Error("json worker error"));
      jsonWorkerPending.clear();
      jsonWorker = null;
    };
    return jsonWorker;
  } catch {
    return null;
  }
}

async function cachedFetch(url, optional = false) {
  let cache = null;
  try {
    if (typeof caches !== "undefined") cache = await caches.open(CACHE_NAME);
  } catch {
    // Private/opaque origins may disallow CacheStorage
  }
  if (cache) {
    const hit = await cache.match(url);
    if (hit && hit.ok) return hit;
  }
  const res = await fetch(url);
  if (!res.ok) {
    if (optional) return null;
    throw new Error(`Failed to fetch ${url}`);
  }
  if (cache) {
    cache.put(url, res.clone()).catch(() => {});
  }
  return res;
}

async function cachedBytes(url, optional = false) {
  const res = await cachedFetch(url, optional);
  return res ? res.arrayBuffer() : null;
}

async function gunzipJson(response) {
  const w = getJsonWorker();
  if (w) {
    const buf = await response.arrayBuffer();
    const id = ++jsonWorkerSeq;
    return await new Promise((resolve, reject) => {
      jsonWorkerPending.set(id, { resolve, reject });
      w.postMessage({ id, buf, gzip: true }, [buf]);
    });
  }
  const stream = response.body.pipeThrough(new DecompressionStream("gzip"));
  return JSON.parse(await new Response(stream).text());
}

const nextTick = () => new Promise((r) => setTimeout(r, 0));

export class PhosphorBackend extends K2000Backend {
  constructor() {
    super();
    this.timeline = { t0: performance.now() };
    this.engineBytes = null;
    this.masterGain = null;
    this._muteTimer = null;
  }

  mark(label) {
    this.timeline[label] = Math.round(performance.now() - this.timeline.t0);
  }

  get outputNode() {
    return this.masterGain ?? this.wasmNode;
  }

  prewarm() {
    if (!this.engineBytes) {
      this.engineBytes = Promise.all([
        cachedBytes("/vast_wasm.wasm"),
        cachedBytes("/bundle/k2000_pcm.bin"),
        cachedBytes("/bundle/factory-effects.json", true),
      ]).then((res) => {
        this.mark("engineBytes");
        return res;
      });
    }
    this.ready ??= this.init();
    return this.ready;
  }

  async init() {
    const schemaP = cachedFetch("/bundle/k2000-schema.json.gz").then((r) => gunzipJson(r));
    const manifestP = cachedFetch("/bundle/manifest.json", true)
      .then((r) => (r ? r.json() : null))
      .catch(() => null);
    const nativeP = isLocalhost()
      ? fetch("/api/hobbes/reference", { signal: AbortSignal.timeout(250) })
          .then((r) => (r.ok && /json/.test(r.headers.get("content-type") ?? "") ? r.json() : null))
          .catch(() => null)
      : Promise.resolve(null);

    const [native, manifest] = await Promise.all([nativeP, manifestP]);
    if (native?.vastSchema && native?.effectSchema) {
      const catRes = await fetch("/api/catalog").catch(() => null);
      const cat = catRes?.ok ? await catRes.json() : { patches: [] };
      this.schema = {
        catalog: { ...native.catalog, patches: cat.patches ?? native.catalog?.patches ?? [] },
        vastSchema: native.vastSchema,
        effectSchema: native.effectSchema,
      };
      this.kind = "native";
      this.mark("schema");
      return this.schema;
    }

    try {
      this.schema = await schemaP;
    } catch {
      this.schema = await (await cachedFetch("/k2000-schema.json")).json();
    }
    this.mark("schema");
    if (manifest) {
      this.manifest = manifest;
      for (const b of manifest.banks || []) this.bankByLower.set(b.bankFile.toLowerCase(), b);
      this.kind = "wasm";
    }
    return this.schema;
  }

  async fetchPatchJson(patchId) {
    const colon = patchId.indexOf(":");
    if (colon < 0) return null;
    const bankKey = patchId.slice(0, colon).toLowerCase();
    const bank = this.bankByLower.get(bankKey);
    if (!bank) return null;

    if (!this.bankPatchesCache.has(bankKey)) {
      const res = await cachedFetch("/bundle/" + bank.gzFile, true);
      if (!res) return null;
      const rows = await gunzipJson(res);
      const map = new Map();
      for (const row of rows) {
        const id = `${(row.file || bank.bankFile).toLowerCase()}:${(row.record_id || "").toLowerCase()}`;
        map.set(id, row);
      }
      this.bankPatchesCache.set(bankKey, map);
    }
    return super.fetchPatchJson(patchId);
  }

  async ensureWasmReady(audioCtx) {
    if (this.kind !== "wasm") return false;
    if (this.wasmNode) return true;
    if (this.wasmBootPromise) return this.wasmBootPromise;
    this.wasmBootPromise = (async () => {
      const [, [wasmBytes, pcmRomBytes, factoryEffectsBytes]] = await Promise.all([
        audioCtx.audioWorklet.addModule("/vast-worklet.js"),
        this.prewarmBytes(),
      ]);
      const node = new AudioWorkletNode(audioCtx, "vast-k2000-processor", {
        numberOfInputs: 0,
        numberOfOutputs: 1,
        outputChannelCount: [2],
      });
      const gain = audioCtx.createGain();
      gain.gain.value = 1.0;
      node.connect(gain);
      gain.connect(audioCtx.destination);
      this.masterGain = gain;
      await new Promise((resolve, reject) => {
        node.port.onmessage = (e) => {
          const d = e.data;
          if (d?.type === "ready") resolve(d);
          else if (d?.type === "ack" && d.reqId !== undefined) {
            const p = this.pendingReqs.get(d.reqId);
            if (p) {
              this.pendingReqs.delete(d.reqId);
              p.resolve(d);
            }
          } else if (d?.type === "error") {
            const p = d.reqId !== undefined ? this.pendingReqs.get(d.reqId) : null;
            if (p) {
              this.pendingReqs.delete(d.reqId);
              p.reject(new Error(d.message));
            } else reject(new Error(d.message));
          }
        };
        const xfer = [wasmBytes, pcmRomBytes];
        if (factoryEffectsBytes) xfer.push(factoryEffectsBytes);
        node.port.postMessage({ type: "init", wasmBytes, pcmRomBytes, factoryEffectsBytes }, xfer);
      });
      this.wasmNode = node;
      this.mark("worklet");
      return true;
    })().catch((err) => {
      console.warn("[phosphor] WASM AudioWorklet init failed, falling back to preview:", err);
      this.kind = "preview";
      this.wasmBootPromise = null;
      return false;
    });
    return this.wasmBootPromise;
  }

  restoreGain() {
    if (this._muteTimer) {
      clearTimeout(this._muteTimer);
      this._muteTimer = null;
    }
    const g = this.masterGain;
    if (!g) return;
    const ctx = g.context;
    const now = ctx.currentTime;
    g.gain.cancelScheduledValues(now);
    g.gain.setValueAtTime(Math.max(0.0001, g.gain.value), now);
    g.gain.linearRampToValueAtTime(1.0, now + 0.015);
  }

  /**
   * Second-press Stop: smooth 60 ms click-free fade to silence -> vast_panic -> restore gain.
   */
  async hardMute(fadeMs = 60) {
    for (const t of this.activeTimers) clearTimeout(t);
    this.activeTimers.clear();
    const g = this.masterGain;
    if (g && this.wasmNode) {
      const ctx = g.context;
      const now = ctx.currentTime;
      const dur = Math.max(0.02, fadeMs / 1000);
      g.gain.cancelScheduledValues(now);
      g.gain.setValueAtTime(Math.max(0.0001, g.gain.value), now);
      g.gain.exponentialRampToValueAtTime(0.0001, now + dur);
      await new Promise((r) => {
        this._muteTimer = setTimeout(() => {
          this._muteTimer = null;
          this.wasmNode?.port.postMessage({ type: "panic" });
          const t2 = ctx.currentTime;
          g.gain.cancelScheduledValues(t2);
          g.gain.setValueAtTime(1.0, t2 + 0.02);
          r();
        }, fadeMs + 15);
      });
    } else {
      this.wasmNode?.port.postMessage({ type: "panic" });
    }
    if (this.kind === "native") {
      await fetch("/api/hobbes/hush", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ releaseActive: false }),
      }).catch(() => {});
    }
  }

  prewarmBytes() {
    const p =
      this.engineBytes ??
      Promise.all([
        cachedBytes("/vast_wasm.wasm"),
        cachedBytes("/bundle/k2000_pcm.bin"),
        cachedBytes("/bundle/factory-effects.json", true),
      ]);
    this.engineBytes = null;
    return p;
  }


  async applyCompiledToWasm(compiled, audioCtx) {
    const ok = await this.ensureWasmReady(audioCtx);
    if (!ok || !compiled?.vastPlan) return false;
    const plan = compiled.vastPlan;
    const channels = plan.channels || [];
    // Fetch all needed patch JSONs in parallel BEFORE touching the worklet
    const patches = await Promise.all(channels.map((part) => this.fetchPatchJson(part.patch)));

    if (plan.master && Object.keys(plan.master).length) {
      this.wasmNode.port.postMessage({ type: "setMaster", master: plan.master });
    }
    if (plan.audio?.busFolddown) {
      this.wasmNode.port.postMessage({ type: "setBusFolddown", ...plan.audio.busFolddown });
    }
    if (plan.audio?.channelOutputPairs) {
      const busIdx = { program: -1, A: 0, B: 1, C: 2, D: 3 };
      for (const [ch, pair] of Object.entries(plan.audio.channelOutputPairs)) {
        this.wasmNode.port.postMessage({
          type: "setChannelOutputPair",
          channel: Number(ch),
          pair: busIdx[pair] ?? -1,
        });
      }
    }
    // Pipeline all channel selectPatch / editProgram / mix + effect in one quantum,
    // awaiting only the final ack so worklet processes them atomically in order.
    let lastReq = null;
    for (let i = 0; i < channels.length; i++) {
      const part = channels[i];
      const patchObj = patches[i];
      if (!patchObj) continue;
      lastReq = this.sendWorkletReq({
        type: "selectPatch",
        channel: part.channel,
        patchId: part.patch,
        patchJson: patchObj,
      });
      if (part.programEdits?.length) {
        lastReq = this.sendWorkletReq({
          type: "editProgram",
          channel: part.channel,
          edits: part.programEdits,
        });
      }
      this.wasmNode.port.postMessage({
        type: "setChannelMix",
        channel: part.channel,
        gainDB: part.gainDB ?? 0,
        pan: part.pan ?? 0,
      });
    }
    if (plan.effect) {
      lastReq = this.sendWorkletReq({ type: "setEffect", effect: plan.effect });
    }
    if (lastReq) await lastReq;
    return true;
  }

  async warmScore(audioCtx, compile) {
    await this.ready;
    if (this.kind !== "wasm") return false;
    const booted = this.ensureWasmReady(audioCtx);
    await nextTick();
    const compiled = await compile().catch(() => null);
    if (compiled?.ok) {
      await nextTick();
      await Promise.all(
        (compiled.vastPlan?.channels ?? []).map((c) => this.fetchPatchJson(c.patch).catch(() => null)),
      );
      this.mark("patches");
    }
    return booted;
  }
}

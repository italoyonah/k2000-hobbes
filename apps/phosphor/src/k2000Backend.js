/**
 * Unified K2000 audio backend adapter for the browser REPL.
 * Priority:
 *   1. Native Rust K2000 engine via local HTTP/WS bridge (/api/hobbes/*) when running
 *   2. Zero-install Browser Rust WASM AudioWorklet (vast-wasm + /bundle/*)
 *   3. Lightweight WebAudio preview fallback if AudioWorklet/WASM is unavailable
 */

async function gunzipJson(arrayBuffer) {
  const ds = new DecompressionStream("gzip");
  const stream = new Response(arrayBuffer).body.pipeThrough(ds);
  const text = await new Response(stream).text();
  return JSON.parse(text);
}

const NOTE_SEMITONES = { c: 0, d: 2, e: 4, f: 5, g: 7, a: 9, b: 11 };

export function parseMidiNote(val) {
  if (typeof val === "number" && Number.isFinite(val)) return Math.max(0, Math.min(127, Math.round(val)));
  if (typeof val !== "string") return null;
  const m = /^([a-gA-G])([#b]?)(-?\d+)$/.exec(val.trim());
  if (!m) {
    const n = Number(val);
    return Number.isFinite(n) ? Math.max(0, Math.min(127, Math.round(n))) : null;
  }
  const base = NOTE_SEMITONES[m[1].toLowerCase()];
  const acc = m[2] === "#" ? 1 : m[2] === "b" ? -1 : 0;
  const oct = Number(m[3]);
  return Math.max(0, Math.min(127, (oct + 1) * 12 + base + acc));
}

export class K2000Backend {
  constructor() {
    this.kind = "preview"; // "native" | "wasm" | "preview"
    this.schema = null;
    this.manifest = null;
    this.bankByLower = new Map();
    this.bankPatchesCache = new Map();
    this.uploadedRamKeys = new Set();
    this.wasmNode = null;
    this.wasmBootPromise = null;
    this.reqSerial = 0;
    this.pendingReqs = new Map();
    this.activeTimers = new Set();
  }

  async init() {
    // 1. Try live local Rust K2000 server first
    try {
      const res = await fetch("/api/hobbes/reference", { signal: AbortSignal.timeout(1200) });
      if (res.ok) {
        const ref = await res.json();
        const catRes = await fetch("/api/catalog");
        const cat = catRes.ok ? await catRes.json() : { patches: [] };
        this.schema = {
          catalog: { ...ref.catalog, patches: cat.patches ?? ref.catalog?.patches ?? [] },
          vastSchema: ref.vastSchema ?? ref.schema?.vastSchema,
          effectSchema: ref.effectSchema ?? ref.schema?.effectSchema,
        };
        if (this.schema.vastSchema && this.schema.effectSchema) {
          this.kind = "native";
          return this.schema;
        }
      }
    } catch {
      // No local native bridge running — use static browser schema + browser Rust WASM
    }

    const res = await fetch("/k2000-schema.json");
    if (!res.ok) throw new Error("Failed to load K2000 schema manifest (/k2000-schema.json)");
    this.schema = await res.json();

    // Probe bundle manifest so we know zero-install Rust WASM is ready
    try {
      const mRes = await fetch("/bundle/manifest.json", { signal: AbortSignal.timeout(2000) });
      if (mRes.ok) {
        this.manifest = await mRes.json();
        for (const b of this.manifest.banks || []) {
          this.bankByLower.set(b.bankFile.toLowerCase(), b);
        }
        this.kind = "wasm";
      }
    } catch {
      this.kind = "preview";
    }
    return this.schema;
  }

  sendWorkletReq(msg, transfer = []) {
    if (!this.wasmNode) return Promise.resolve({ ok: false });
    const reqId = ++this.reqSerial;
    return new Promise((resolve, reject) => {
      this.pendingReqs.set(reqId, { resolve, reject });
      this.wasmNode.port.postMessage({ ...msg, reqId }, transfer);
    });
  }

  async ensureWasmReady(audioCtx) {
    if (this.kind !== "wasm") return false;
    if (this.wasmNode) return true;
    if (this.wasmBootPromise) return this.wasmBootPromise;

    this.wasmBootPromise = (async () => {
      await audioCtx.audioWorklet.addModule("/vast-worklet.js");
      const [wasmBytes, pcmRomBytes, factoryEffectsBytes] = await Promise.all([
        fetch("/vast_wasm.wasm").then((r) => {
          if (!r.ok) throw new Error("Failed to fetch /vast_wasm.wasm");
          return r.arrayBuffer();
        }),
        fetch("/bundle/k2000_pcm.bin").then((r) => {
          if (!r.ok) throw new Error("Failed to fetch /bundle/k2000_pcm.bin");
          return r.arrayBuffer();
        }),
        fetch("/bundle/factory-effects.json").then((r) => (r.ok ? r.arrayBuffer() : null)),
      ]);

      const node = new AudioWorkletNode(audioCtx, "vast-k2000-processor", {
        numberOfInputs: 0,
        numberOfOutputs: 1,
        outputChannelCount: [2],
      });
      node.connect(audioCtx.destination);

      await new Promise((resolve, reject) => {
        node.port.onmessage = (e) => {
          const d = e.data;
          if (d?.type === "ready") {
            resolve(d);
          } else if (d?.type === "ack" && d.reqId !== undefined) {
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
            } else {
              reject(new Error(d.message));
            }
          }
        };
        const xfer = [wasmBytes, pcmRomBytes];
        if (factoryEffectsBytes) xfer.push(factoryEffectsBytes);
        node.port.postMessage({ type: "init", wasmBytes, pcmRomBytes, factoryEffectsBytes }, xfer);
      });

      this.wasmNode = node;
      return true;
    })().catch((err) => {
      console.warn("[K2000Backend] WASM AudioWorklet init failed, falling back to preview:", err);
      this.kind = "preview";
      this.wasmBootPromise = null;
      return false;
    });
    return this.wasmBootPromise;
  }

  async fetchPatchJson(patchId) {
    const colon = patchId.indexOf(":");
    if (colon < 0) return null;
    const bankKey = patchId.slice(0, colon).toLowerCase();
    const bank = this.bankByLower.get(bankKey);
    if (!bank) return null;

    if (!this.bankPatchesCache.has(bankKey)) {
      const res = await fetch("/bundle/" + bank.gzFile);
      if (!res.ok) return null;
      const rows = await gunzipJson(await res.arrayBuffer());
      const map = new Map();
      for (const row of rows) {
        const id = `${(row.file || bank.bankFile).toLowerCase()}:${(row.record_id || "").toLowerCase()}`;
        map.set(id, row);
      }
      this.bankPatchesCache.set(bankKey, map);
    }

    const patchObj = this.bankPatchesCache.get(bankKey)?.get(patchId.toLowerCase()) || null;
    if (patchObj && bank.sampleMap) {
      // Lazily fetch & upload any RAM sample WAVs referenced by this patch
      const needed = new Set();
      const layers = patchObj.layers || [patchObj];
      for (const l of layers) {
        for (const z of l.sample_zones || []) {
          if (z.sample_file) {
            const keyed = `${z.sample_id}:${z.sample_file.toLowerCase()}`;
            if (bank.sampleMap[keyed]) needed.add(keyed);
            else if (bank.sampleMap[z.sample_file.toLowerCase()]) needed.add(z.sample_file.toLowerCase());
          }
        }
      }
      for (const key of needed) {
        const cacheKey = `${bankKey}|${key}`;
        if (this.uploadedRamKeys.has(cacheKey)) continue;
        const rel = bank.sampleMap[key];
        const wRes = await fetch("/bundle/" + rel);
        if (wRes.ok) {
          const wavBytes = await wRes.arrayBuffer();
          await this.sendWorkletReq({ type: "registerRamWav", key, wavBytes }, [wavBytes]);
          this.uploadedRamKeys.add(cacheKey);
        }
      }
    }
    return patchObj;
  }

  async applyCompiledToWasm(compiled, audioCtx) {
    const ok = await this.ensureWasmReady(audioCtx);
    if (!ok || !compiled?.vastPlan) return false;
    const plan = compiled.vastPlan;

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
    for (const part of plan.channels || []) {
      const patchObj = await this.fetchPatchJson(part.patch);
      if (!patchObj) continue;
      await this.sendWorkletReq({
        type: "selectPatch",
        channel: part.channel,
        patchId: part.patch,
        patchJson: patchObj,
      });
      if (part.programEdits?.length) {
        await this.sendWorkletReq({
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
      await this.sendWorkletReq({ type: "setEffect", effect: plan.effect });
    }
    this.wasmNode.port.postMessage({ type: "setTempo", bpm: plan.bpm ?? 120 });
    return true;
  }

  triggerWasmNote({ channel = 0, midi, velocity = 0.8, durationSec = 0.25, delayMs = 0 }) {
    if (!this.wasmNode || midi === null || midi === undefined) return;
    const fire = () => {
      this.wasmNode?.port.postMessage({ type: "noteOn", channel, midi, velocity });
      const offTimer = setTimeout(() => {
        this.activeTimers.delete(offTimer);
        this.wasmNode?.port.postMessage({ type: "noteOff", channel, midi, relVel: 0 });
      }, Math.max(20, Math.round(durationSec * 1000)));
      this.activeTimers.add(offTimer);
    };
    if (delayMs > 4) {
      const onTimer = setTimeout(() => {
        this.activeTimers.delete(onTimer);
        fire();
      }, Math.round(delayMs));
      this.activeTimers.add(onTimer);
    } else {
      fire();
    }
  }

  hushWasm() {
    for (const t of this.activeTimers) clearTimeout(t);
    this.activeTimers.clear();
    this.wasmNode?.port.postMessage({ type: "hush" });
  }

  async evalNative(code, mode) {
    if (this.kind !== "native") return null;
    const res = await fetch("/api/hobbes/eval", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ code, mode }),
    });
    return res.json();
  }

  async hushNative() {
    this.hushWasm();
    if (this.kind !== "native") return;
    await fetch("/api/hobbes/hush", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ releaseActive: true }),
    }).catch(() => {});
  }
}

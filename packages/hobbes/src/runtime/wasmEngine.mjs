import { mkdir, open, stat } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { runtimeError, scoreError } from "./errors.mjs";

const CHUNK_FRAMES = 4096;
const SAMPLE_RATE = 44100;

export function computeHealth(metrics) {
  const peak = Math.max(metrics.peakLeft ?? 0, metrics.peakRight ?? 0);
  const rmsMax = Math.max(metrics.rmsLeftDB ?? -120, metrics.rmsRightDB ?? -120);
  const silent = rmsMax <= -90 || peak < 1e-5;
  const clipped = (metrics.clipCount ?? 0) > 0 || peak >= 0.999;
  const hasNan = (metrics.nanCount ?? 0) > 0;
  const headroomDB = peak > 1e-9 ? Number((-20 * Math.log10(peak)).toFixed(2)) : 120;
  const buses = metrics.perBusRMS || {};
  const activeBuses = ["A", "B", "C", "D"].filter((b) => (buses[b.toLowerCase()] ?? -120) > -90);
  const issues = [];
  if (hasNan) issues.push(`Non-finite samples detected (nanCount=${metrics.nanCount})`);
  if (silent) issues.push("Rendered audio is silent (RMS <= -90 dBFS)");
  if (clipped) issues.push(`Audio clipped (clipCount=${metrics.clipCount}, peak=${peak.toFixed(4)})`);
  return {
    ok: !silent && !clipped && !hasNan,
    silent,
    clipped,
    hasNan,
    headroomDB,
    activeBuses,
    issues,
  };
}

function buildWavHeader(totalFrames, sampleRate = SAMPLE_RATE) {
  const dataBytes = totalFrames * 4;
  const header = Buffer.alloc(44);
  header.write("RIFF", 0, 4, "ascii");
  header.writeUInt32LE((36 + dataBytes) >>> 0, 4);
  header.write("WAVEfmt ", 8, 8, "ascii");
  header.writeUInt32LE(16, 16); // fmt chunk size
  header.writeUInt16LE(1, 20); // PCM
  header.writeUInt16LE(2, 22); // stereo
  header.writeUInt32LE(sampleRate, 24);
  header.writeUInt32LE(sampleRate * 4, 28); // byte rate
  header.writeUInt16LE(4, 32); // block align
  header.writeUInt16LE(16, 34); // bits per sample
  header.write("data", 36, 4, "ascii");
  header.writeUInt32LE(dataBytes >>> 0, 40);
  return header;
}

class StreamingWavFile {
  constructor(filePath) {
    this.filePath = resolve(filePath);
    this.fh = null;
    this.totalFrames = 0;
    this.pcmScratch = Buffer.allocUnsafe(CHUNK_FRAMES * 4);
  }

  async open() {
    await mkdir(dirname(this.filePath), { recursive: true });
    this.fh = await open(this.filePath, "w");
    await this.fh.write(buildWavHeader(0), 0, 44, 0);
  }

  async appendFloatChunk(leftView, rightView, count) {
    const needed = count * 4;
    if (this.pcmScratch.length < needed) {
      this.pcmScratch = Buffer.allocUnsafe(needed);
    }
    const buf = this.pcmScratch;
    for (let i = 0; i < count; i++) {
      let lv = leftView[i];
      let rv = rightView[i];
      if (!Number.isFinite(lv)) lv = 0;
      if (!Number.isFinite(rv)) rv = 0;
      if (lv > 1) lv = 1;
      else if (lv < -1) lv = -1;
      if (rv > 1) rv = 1;
      else if (rv < -1) rv = -1;
      // Match Rust `(x.clamp(-1.0, 1.0) * 32767.0) as i16` exact truncation toward zero
      const li = Math.fround(lv * 32767.0) | 0;
      const ri = Math.fround(rv * 32767.0) | 0;
      buf.writeInt16LE(li, i * 4);
      buf.writeInt16LE(ri, i * 4 + 2);
    }
    await this.fh.write(buf, 0, needed, 44 + this.totalFrames * 4);
    this.totalFrames += count;
  }

  async close() {
    if (!this.fh) return 0;
    const header = buildWavHeader(this.totalFrames);
    await this.fh.write(header, 0, 44, 0);
    await this.fh.close();
    this.fh = null;
    return 44 + this.totalFrames * 4;
  }
}

function slugifyName(name, fallback) {
  const clean = String(name || fallback || "track")
    .replace(/^\$/, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return clean || fallback || "track";
}

export class WasmEngineHost {
  constructor(assetStore) {
    this.assetStore = assetStore;
    this.instance = null;
    this.exports = null;
    this.enginePtr = 0;
    this.registeredRamKeys = new Set();
    this.encoder = new TextEncoder();
    this.decoder = new TextDecoder();
  }

  async ensureInitialized() {
    if (this.enginePtr) return;
    const wasmBytes = await this.assetStore.getWasmBytes();
    let instantiated;
    try {
      instantiated = await WebAssembly.instantiate(wasmBytes, {});
    } catch (err) {
      throw runtimeError("E_WASM_INIT", `Failed to instantiate vast_wasm.wasm: ${err.message}`);
    }
    this.instance = instantiated.instance;
    this.exports = this.instance.exports;
    this.enginePtr = this.exports.vast_new();
    if (!this.enginePtr) {
      throw runtimeError("E_WASM_INIT", "vast_new() returned null engine pointer.");
    }

    // Load 8 MiB PCM ROM once
    const pcmBytes = await this.assetStore.getPcmRomBytes();
    const rcPcm = this._withBytes(pcmBytes, (ptr, len) =>
      this.exports.vast_load_pcm_rom(this.enginePtr, ptr, len),
    );
    if (rcPcm < 0) {
      throw runtimeError("E_WASM_INIT", `vast_load_pcm_rom failed (${rcPcm}): ${this._lastError()}`);
    }

    // Load 47 factory DigiTech effects once
    const fxBytes = await this.assetStore.getFactoryEffectsRaw();
    const rcFx = this._withBytes(fxBytes, (ptr, len) =>
      this.exports.vast_load_factory_effects(this.enginePtr, ptr, len),
    );
    if (rcFx < 0) {
      throw runtimeError("E_WASM_INIT", `vast_load_factory_effects failed (${rcFx}): ${this._lastError()}`);
    }
  }

  _lastError() {
    if (!this.exports || !this.enginePtr) return "";
    const len = this.exports.vast_last_error_len(this.enginePtr);
    if (!len) return "";
    const ptr = this.exports.vast_last_error_ptr(this.enginePtr);
    const bytes = new Uint8Array(this.exports.memory.buffer, ptr, len);
    return this.decoder.decode(bytes);
  }

  _withBytes(bytes, fn) {
    const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    const ptr = this.exports.vast_alloc(view.length);
    if (!ptr && view.length > 0) {
      throw runtimeError("E_WASM_INIT", `vast_alloc(${view.length}) failed`);
    }
    try {
      new Uint8Array(this.exports.memory.buffer, ptr, view.length).set(view);
      return fn(ptr, view.length);
    } finally {
      if (ptr && view.length > 0) {
        this.exports.vast_dealloc(ptr, view.length);
      }
    }
  }

  _withString(str, fn) {
    return this._withBytes(this.encoder.encode(str), fn);
  }

  async _prepareSessionForPlan(plan, { voiceCapacity = 24, downloadedSamples = [] } = {}) {
    await this.ensureInitialized();
    const rcReset = this.exports.vast_reset_session(this.enginePtr, voiceCapacity);
    if (rcReset !== 0) {
      throw scoreError("E_INVALID_PLAN", `vast_reset_session failed: ${this._lastError()}`);
    }

    const patchIndex = await this.assetStore.getPatchIndex();
    const byId = new Map(patchIndex.patches.map((p) => [p.id.toLowerCase(), p]));

    for (const ch of plan.channels || []) {
      const chNum = Number(ch.channel ?? 0);
      const patchId = ch.patch;
      if (!patchId) continue;

      const idxEntry = byId.get(String(patchId).toLowerCase());
      if (idxEntry && idxEntry.sampleKind === "ram") {
        const wavs = await this.assetStore.loadPatchRamWavEntries(idxEntry, downloadedSamples);
        for (const w of wavs) {
          const cacheKey = `${w.bank.toLowerCase()}|${w.key.toLowerCase()}`;
          if (!this.registeredRamKeys.has(cacheKey)) {
            const rc = this._withString(w.bank, (bPtr, bLen) =>
              this._withString(w.key, (kPtr, kLen) =>
                this._withBytes(w.bytes, (wPtr, wLen) =>
                  this.exports.vast_register_bank_ram_wav(
                    this.enginePtr,
                    bPtr,
                    bLen,
                    kPtr,
                    kLen,
                    wPtr,
                    wLen,
                  ),
                ),
              ),
            );
            if (rc !== 0) {
              throw runtimeError("E_WASM_INIT", `vast_register_bank_ram_wav failed: ${this._lastError()}`);
            }
            this.registeredRamKeys.add(cacheKey);
          }
        }
      }

      const { patch } = await this.assetStore.loadPatchObject(patchId);
      const patchJson = JSON.stringify(patch);
      const rcSel = this._withString(patchId, (idPtr, idLen) =>
        this._withString(patchJson, (pPtr, pLen) =>
          this.exports.vast_select_patch_json(this.enginePtr, chNum, idPtr, idLen, pPtr, pLen),
        ),
      );
      if (rcSel !== 0) {
        throw scoreError("E_INVALID_PLAN", `Failed to load patch "${patchId}" on ch ${chNum}: ${this._lastError()}`);
      }

      if (ch.programEdits) {
        const editsList = Array.isArray(ch.programEdits) ? ch.programEdits : [ch.programEdits];
        for (const editObj of editsList) {
          if (!editObj || (typeof editObj === "object" && Object.keys(editObj).length === 0)) continue;
          const editsJson = JSON.stringify(editObj);
          const rcEd = this._withString(editsJson, (ePtr, eLen) =>
            this.exports.vast_edit_program_json(this.enginePtr, chNum, ePtr, eLen),
          );
          if (rcEd !== 0) {
            throw scoreError(
              "E_INVALID_PLAN",
              `Failed to apply programEdits on ch ${chNum}: ${this._lastError()}`,
            );
          }
        }
      }

      if (ch.pan !== undefined || ch.gainDB !== undefined) {
        this.exports.vast_set_channel_mix(
          this.enginePtr,
          chNum,
          Number(ch.gainDB ?? 0),
          Number(ch.pan ?? 0),
        );
      }

      if (Array.isArray(ch.mutedLayers) && ch.mutedLayers.length > 0) {
        let mask = 0;
        for (const layerIdx of ch.mutedLayers) {
          if (Number.isInteger(layerIdx) && layerIdx >= 0 && layerIdx < 32) {
            mask |= (1 << layerIdx) >>> 0;
          }
        }
        this.exports.vast_set_channel_layer_mute(this.enginePtr, chNum, mask >>> 0);
      }
    }
  }

  async _runOfflinePass(plan, { outPath = null, busStemPaths = null, soloMask = 0, forceDryFx = false, voiceCapacity = 24, downloadedSamples = [] } = {}) {
    await this._prepareSessionForPlan(plan, { voiceCapacity, downloadedSamples });

    const effectivePlan = forceDryFx
      ? { ...plan, effect: { ...(plan.effect || {}), bypassed: true } }
      : plan;
    const planJson = JSON.stringify(effectivePlan);
    const captureBus = busStemPaths ? 1 : 0;

    const rcBegin = this._withString(planJson, (ptr, len) =>
      this.exports.vast_offline_begin(this.enginePtr, ptr, len, soloMask >>> 0, captureBus),
    );
    if (rcBegin !== 0) {
      throw scoreError("E_INVALID_PLAN", `vast_offline_begin failed: ${this._lastError()}`);
    }

    const mixWriter = outPath ? new StreamingWavFile(outPath) : null;
    if (mixWriter) await mixWriter.open();

    const busWriters = busStemPaths
      ? [
          busStemPaths.A ? new StreamingWavFile(busStemPaths.A) : null,
          busStemPaths.B ? new StreamingWavFile(busStemPaths.B) : null,
          busStemPaths.C ? new StreamingWavFile(busStemPaths.C) : null,
          busStemPaths.D ? new StreamingWavFile(busStemPaths.D) : null,
        ]
      : null;
    if (busWriters) {
      for (const w of busWriters) {
        if (w) await w.open();
      }
    }

    try {
      while (true) {
        const frames = this.exports.vast_offline_step(this.enginePtr, CHUNK_FRAMES);
        if (!frames) break;
        const memBuf = this.exports.memory.buffer;
        if (mixWriter) {
          const lPtr = this.exports.vast_offline_left_ptr(this.enginePtr, 0);
          const rPtr = this.exports.vast_offline_right_ptr(this.enginePtr, 0);
          const lView = new Float32Array(memBuf, lPtr, frames);
          const rView = new Float32Array(memBuf, rPtr, frames);
          await mixWriter.appendFloatChunk(lView, rView, frames);
        }
        if (busWriters) {
          for (let b = 0; b < 4; b++) {
            const bw = busWriters[b];
            if (!bw) continue;
            const lPtr = this.exports.vast_offline_left_ptr(this.enginePtr, b + 1);
            const rPtr = this.exports.vast_offline_right_ptr(this.enginePtr, b + 1);
            const lView = new Float32Array(memBuf, lPtr, frames);
            const rView = new Float32Array(memBuf, rPtr, frames);
            await bw.appendFloatChunk(lView, rView, frames);
          }
        }
      }
    } finally {
      if (mixWriter) await mixWriter.close();
      if (busWriters) {
        for (const w of busWriters) {
          if (w) await w.close();
        }
      }
    }

    const mLen = this.exports.vast_offline_metrics_json_len(this.enginePtr);
    if (mLen <= 0) {
      throw runtimeError("E_WASM_INIT", `vast_offline_metrics_json_len failed: ${this._lastError()}`);
    }
    const mPtr = this.exports.vast_offline_metrics_json_ptr(this.enginePtr);
    const metrics = JSON.parse(
      this.decoder.decode(new Uint8Array(this.exports.memory.buffer, mPtr, mLen)),
    );

    const outBytes = outPath ? (await stat(resolve(outPath))).size : 0;
    return { metrics, outPath: outPath ? resolve(outPath) : null, outBytes };
  }

  async renderPlan(
    plan,
    {
      outPath = null,
      stemsDir = null,
      stemsDry = false,
      busStems = false,
      voiceCapacity = 24,
      channelLabels = null,
    } = {},
  ) {
    const t0 = performance.now();
    const downloadedSamples = [];
    const stems = [];

    const absStemsDir = stemsDir ? resolve(stemsDir) : null;
    if (absStemsDir) {
      await mkdir(absStemsDir, { recursive: true });
    }

    const primaryOutPath = outPath
      ? resolve(outPath)
      : absStemsDir
        ? join(absStemsDir, "mix.wav")
        : null;

    const busStemPaths =
      absStemsDir && busStems
        ? {
            A: join(absStemsDir, "bus-A.wav"),
            B: join(absStemsDir, "bus-B.wav"),
            C: join(absStemsDir, "bus-C.wav"),
            D: join(absStemsDir, "bus-D.wav"),
          }
        : null;

    const mainPass = await this._runOfflinePass(plan, {
      outPath: primaryOutPath,
      busStemPaths,
      soloMask: 0,
      forceDryFx: false,
      voiceCapacity,
      downloadedSamples,
    });

    // If both outPath AND stemsDir were specified, also copy/write stemsDir/mix.wav if distinct
    if (absStemsDir && outPath && resolve(outPath) !== join(absStemsDir, "mix.wav")) {
      const { copyFile } = await import("node:fs/promises");
      const stemMix = join(absStemsDir, "mix.wav");
      await copyFile(primaryOutPath, stemMix);
      stems.push({
        kind: "mix",
        path: stemMix,
        rmsLeftDB: mainPass.metrics.rmsLeftDB,
        rmsRightDB: mainPass.metrics.rmsRightDB,
        peak: Math.max(mainPass.metrics.peakLeft, mainPass.metrics.peakRight),
      });
    } else if (absStemsDir && primaryOutPath) {
      stems.push({
        kind: "mix",
        path: primaryOutPath,
        rmsLeftDB: mainPass.metrics.rmsLeftDB,
        rmsRightDB: mainPass.metrics.rmsRightDB,
        peak: Math.max(mainPass.metrics.peakLeft, mainPass.metrics.peakRight),
      });
    }

    if (busStemPaths) {
      for (const bus of ["A", "B", "C", "D"]) {
        stems.push({
          kind: "bus",
          bus,
          path: busStemPaths[bus],
          rmsDB: mainPass.metrics.perBusRMS?.[bus.toLowerCase()] ?? -120,
        });
      }
    }

    // Per-channel solo stems
    if (absStemsDir) {
      for (const ch of plan.channels || []) {
        const chNum = Number(ch.channel ?? 0);
        const label = channelLabels?.get(chNum) || ch.name || `ch${String(chNum + 1).padStart(2, "0")}`;
        const slug = slugifyName(label, `ch${chNum + 1}`);
        const stemPath = join(absStemsDir, `ch${String(chNum + 1).padStart(2, "0")}-${slug}.wav`);
        const soloMask = (1 << chNum) >>> 0;
        const pass = await this._runOfflinePass(plan, {
          outPath: stemPath,
          soloMask,
          forceDryFx: Boolean(stemsDry),
          voiceCapacity,
          downloadedSamples,
        });
        stems.push({
          kind: "channel",
          channel: chNum,
          name: label,
          dry: Boolean(stemsDry),
          path: stemPath,
          rmsLeftDB: pass.metrics.rmsLeftDB,
          rmsRightDB: pass.metrics.rmsRightDB,
          peak: Math.max(pass.metrics.peakLeft, pass.metrics.peakRight),
        });
      }
    }

    const renderTimeMs = Math.max(1, Math.round(performance.now() - t0));
    const realtimeFactor = Number(
      ((mainPass.metrics.durationSec || 0) / (renderTimeMs / 1000)).toFixed(2),
    );

    return {
      engine: "wasm",
      outPath: mainPass.outPath,
      outBytes: mainPass.outBytes,
      renderTimeMs,
      realtimeFactor,
      downloadedSamples,
      stems,
      metrics: mainPass.metrics,
      health: computeHealth(mainPass.metrics),
    };
  }

  dispose() {
    if (this.exports && this.enginePtr) {
      this.exports.vast_free(this.enginePtr);
      this.enginePtr = 0;
    }
    this.registeredRamKeys.clear();
  }
}

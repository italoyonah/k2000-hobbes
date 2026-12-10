import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";
import { runtimeError, scoreError } from "./errors.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = resolve(__dirname, "../../../..");

const DEFAULT_SAMPLES_BASE_URL =
  process.env.HOBBES_SAMPLES_URL ||
  "https://github.com/italoyonah/k2000-hobbes/releases/download/krz-samples-v1";

function sha256Hex(buf) {
  return createHash("sha256").update(buf).digest("hex");
}

function defaultCacheDir() {
  if (process.env.HOBBES_CACHE_DIR) return resolve(process.env.HOBBES_CACHE_DIR);
  const xdg = process.env.XDG_CACHE_HOME;
  if (xdg) return join(resolve(xdg), "k2000-hobbes");
  return join(homedir(), ".cache", "k2000-hobbes");
}

function discoverBundleDir(explicit) {
  const candidates = [
    explicit,
    process.env.KRZ_BUNDLE_DIR,
    join(REPO_ROOT, "assets/bundle"),
    join(process.cwd(), "assets/bundle"),
  ].filter(Boolean);
  for (const dir of candidates) {
    const abs = resolve(dir);
    if (existsSync(join(abs, "manifest.json"))) return abs;
  }
  return resolve(candidates[0] || join(REPO_ROOT, "assets/bundle"));
}

function discoverWasmPath(bundleDir, explicit) {
  const candidates = [
    explicit,
    process.env.HOBBES_WASM_PATH,
    join(bundleDir, "../vast_wasm.wasm"),
    join(REPO_ROOT, "assets/vast_wasm.wasm"),
    join(REPO_ROOT, "apps/phosphor/public/vast_wasm.wasm"),
    join(REPO_ROOT, "engine-rs/target/wasm32-unknown-unknown/release/vast_wasm.wasm"),
  ].filter(Boolean);
  for (const p of candidates) {
    const abs = resolve(p);
    if (existsSync(abs)) return abs;
  }
  return resolve(candidates[0] || join(REPO_ROOT, "assets/vast_wasm.wasm"));
}

function discoverNativeHostPath(explicit) {
  const candidates = [
    explicit,
    process.env.HOBBES_NATIVE_HOST,
    join(REPO_ROOT, "engine-rs/target/release/vast-host"),
    join(REPO_ROOT, "engine-rs/target/debug/vast-host"),
  ].filter(Boolean);
  for (const p of candidates) {
    const abs = resolve(p);
    if (existsSync(abs)) return abs;
  }
  return null;
}

export class AssetStore {
  constructor(opts = {}) {
    this.bundleDir = discoverBundleDir(opts.bundleDir);
    this.cacheDir = resolve(opts.cacheDir || defaultCacheDir());
    this.wasmPath = discoverWasmPath(this.bundleDir, opts.wasmPath);
    this.nativeHostPath = discoverNativeHostPath(opts.nativeHostPath);
    this.samplesBaseUrl = (opts.samplesBaseUrl || DEFAULT_SAMPLES_BASE_URL).replace(/\/+$/, "");
    this.offline = Boolean(opts.offline);

    this._manifest = null;
    this._patchIndex = null;
    this._schema = null;
    this._factoryEffects = null;
    this._bankCache = new Map();
    this._bankByLower = null;
    this._samplesIndex = null;
  }

  async getManifest() {
    if (this._manifest) return this._manifest;
    const p = join(this.bundleDir, "manifest.json");
    if (!existsSync(p)) {
      throw runtimeError("E_BUNDLE_MISSING", `Core bundle manifest not found at ${p}`, {
        hint: "Pass --bundle-dir <path> or set KRZ_BUNDLE_DIR to the assets/bundle directory.",
      });
    }
    this._manifest = JSON.parse(await readFile(p, "utf8"));
    this._bankByLower = new Map();
    for (const b of this._manifest.banks || []) {
      this._bankByLower.set(b.bankFile.toLowerCase(), b);
      this._bankByLower.set(b.bankFile.toLowerCase().replace(/\.krz$/i, ""), b);
    }
    return this._manifest;
  }

  async getBankEntry(bankName) {
    await this.getManifest();
    const key = String(bankName || "").toLowerCase();
    return this._bankByLower.get(key) || this._bankByLower.get(key.replace(/\.krz$/i, "")) || null;
  }

  async getPatchIndex() {
    if (this._patchIndex) return this._patchIndex;
    const manifest = await this.getManifest();
    const rel = manifest.patchIndex?.file || "patch-index.json.gz";
    const gzPath = join(this.bundleDir, rel);
    if (existsSync(gzPath)) {
      const raw = gunzipSync(await readFile(gzPath));
      this._patchIndex = JSON.parse(raw.toString("utf8"));
      return this._patchIndex;
    }
    // Fallback: synthesize from schema catalog if patch-index.json.gz missing
    const schema = await this.getSchema();
    const patches = (schema?.catalog?.patches || []).map((p) => {
      const [bank, recordId] = String(p.id || "").split(":");
      return {
        id: p.id,
        name: p.name,
        bank: bank || "",
        recordId: recordId || "",
        algorithm: p.algorithm ?? 1,
        algorithms: [...new Set((p.layerMeta || []).map((l) => l.algorithm).filter(Boolean))],
        layers: p.layers ?? 1,
        sampleKind: p.samples === "complete" ? "rom" : "ram",
        fxPresetId: p.fxPresetId ?? null,
        fxPresetName: p.fxPresetName ?? null,
        fxWetPercent: p.fxWetPercent ?? 0,
        mono: Boolean(p.mono),
        portamento: Boolean(p.portamento),
      };
    });
    this._patchIndex = { format: "krz-patch-index-v1", count: patches.length, patches };
    return this._patchIndex;
  }

  async getSchema() {
    if (this._schema) return this._schema;
    const gzPath = join(this.bundleDir, "k2000-schema.json.gz");
    if (existsSync(gzPath)) {
      this._schema = JSON.parse(gunzipSync(await readFile(gzPath)).toString("utf8"));
      return this._schema;
    }
    const rawCandidates = [
      join(this.bundleDir, "../k2000-schema.json"),
      join(REPO_ROOT, "assets/k2000-schema.json"),
    ];
    for (const p of rawCandidates) {
      if (existsSync(p)) {
        this._schema = JSON.parse(await readFile(p, "utf8"));
        return this._schema;
      }
    }
    throw runtimeError("E_BUNDLE_MISSING", "k2000-schema.json(.gz) not found in bundle or assets directory.");
  }

  async getFactoryEffectsRaw() {
    const p = join(this.bundleDir, "factory-effects.json");
    if (!existsSync(p)) {
      throw runtimeError("E_BUNDLE_MISSING", `factory-effects.json not found at ${p}`);
    }
    return readFile(p);
  }

  async getFactoryEffects() {
    if (this._factoryEffects) return this._factoryEffects;
    const raw = JSON.parse((await this.getFactoryEffectsRaw()).toString("utf8"));
    this._factoryEffects = Array.isArray(raw) ? raw : Array.isArray(raw.objects) ? raw.objects : [];
    return this._factoryEffects;
  }

  async getPcmRomBytes() {
    const manifest = await this.getManifest();
    const p = join(this.bundleDir, manifest.pcmRom?.file || "k2000_pcm.bin");
    if (!existsSync(p)) {
      throw runtimeError("E_BUNDLE_MISSING", `K2000 8 MiB PCM ROM not found at ${p}`);
    }
    return readFile(p);
  }

  async getWasmBytes() {
    if (!existsSync(this.wasmPath)) {
      throw runtimeError("E_WASM_INIT", `vast_wasm.wasm not found at ${this.wasmPath}`, {
        hint: "Ensure assets/vast_wasm.wasm is present or rebuild with cargo build --release --target wasm32-unknown-unknown -p vast-wasm.",
      });
    }
    return readFile(this.wasmPath);
  }

  async loadBankPatches(bankFile) {
    const entry = await this.getBankEntry(bankFile);
    if (!entry) {
      throw scoreError("E_UNKNOWN_PATCH", `Unknown K2000 bank "${bankFile}"`, {
        hint: "Run hobbes banks list --json to list all 260 banks.",
      });
    }
    const cacheKey = entry.bankFile.toLowerCase();
    if (this._bankCache.has(cacheKey)) return this._bankCache.get(cacheKey);
    const gzPath = join(this.bundleDir, entry.gzFile);
    const rows = JSON.parse(gunzipSync(await readFile(gzPath)).toString("utf8"));
    this._bankCache.set(cacheKey, rows);
    return rows;
  }

  async resolvePatchSelector(selector) {
    const idx = await this.getPatchIndex();
    const raw = String(selector || "").trim();
    if (!raw) {
      throw scoreError("E_UNKNOWN_PATCH", "Patch selector is empty.", {
        hint: "Run hobbes patches list --search <query> --rom-only --json to pick a valid patch.",
      });
    }
    const lower = raw.toLowerCase();
    const toCand = (p) => ({
      id: p.id,
      name: p.name,
      bank: p.bank,
      algorithm: p.algorithm,
      sampleKind: p.sampleKind,
      samplesReady: this.isPatchSamplesReady(p),
    });
    const sortRomFirst = (list) =>
      [...list].sort((a, b) =>
        a.sampleKind === b.sampleKind ? a.id.localeCompare(b.id) : a.sampleKind === "rom" ? -1 : 1,
      );

    // 1. Exact ID match (e.g. 10prg099.krz:0x90c9)
    const hit = idx.patches.find((p) => p.id.toLowerCase() === lower);
    if (hit) return hit;

    // 2. Exact name match (fail consistently on ambiguity with ROM-first candidates)
    const exactNames = sortRomFirst(idx.patches.filter((p) => p.name.toLowerCase() === lower));
    if (exactNames.length === 1) return exactNames[0];
    if (exactNames.length > 1) {
      throw scoreError(
        "E_AMBIGUOUS_PATCH",
        `Ambiguous patch selector "${raw}" matched ${exactNames.length} patches.`,
        {
          hint: `Use a bank-qualified ID such as "${exactNames[0].id}" or run hobbes patches list --search "${raw}" --json.`,
          details: { totalMatches: exactNames.length, candidates: exactNames.slice(0, 10).map(toCand) },
        },
      );
    }

    // 3. Substring match
    const subs = sortRomFirst(
      idx.patches.filter((p) => p.name.toLowerCase().includes(lower) || p.id.toLowerCase().includes(lower)),
    );
    if (subs.length === 1) return subs[0];
    if (subs.length > 1) {
      throw scoreError("E_AMBIGUOUS_PATCH", `Ambiguous patch selector "${raw}" matched ${subs.length} patches.`, {
        hint: `Use a bank-qualified ID such as "${subs[0].id}" or run hobbes patches list --search "${raw}" --json.`,
        details: { totalMatches: subs.length, candidates: subs.slice(0, 10).map(toCand) },
      });
    }

    // 4. Token-based fuzzy suggestions
    const tokens = lower.split(/[^a-z0-9]+/).filter((t) => t.length >= 2);
    const fuzzy = tokens.length
      ? sortRomFirst(
          idx.patches.filter((p) => {
            const hay = `${p.name} ${p.id}`.toLowerCase();
            return tokens.some((t) => hay.includes(t));
          }),
        ).slice(0, 6)
      : [];
    throw scoreError("E_UNKNOWN_PATCH", `No K2000 patch matching "${raw}".`, {
      hint: "Run hobbes patches list --search <query> --rom-only --json to discover valid patch IDs.",
      ...(fuzzy.length ? { details: { candidates: fuzzy.map(toCand) } } : {}),
    });
  }

  async loadPatchObject(patchId) {
    const colon = patchId.indexOf(":");
    if (colon < 0) {
      const resolved = await this.resolvePatchSelector(patchId);
      return this.loadPatchObject(resolved.id);
    }
    const bankFile = patchId.slice(0, colon);
    const recordId = patchId.slice(colon + 1);
    const rows = await this.loadBankPatches(bankFile);
    const match = rows.find((r, i) => (r.record_id || `#${i}`).toLowerCase() === recordId.toLowerCase());
    if (!match) {
      throw scoreError("E_UNKNOWN_PATCH", `Patch record "${recordId}" not found in bank "${bankFile}".`);
    }
    return { bankFile, recordId, patch: match };
  }

  resolveLocalSamplePath(relPath) {
    if (!relPath) return null;
    const inBundle = join(this.bundleDir, relPath);
    if (existsSync(inBundle)) return inBundle;
    const inCache = join(this.cacheDir, relPath);
    if (existsSync(inCache)) return inCache;
    return null;
  }

  isSampleAvailable(relPath) {
    return this.resolveLocalSamplePath(relPath) !== null;
  }

  isPatchSamplesReady(patchEntry) {
    if (!patchEntry || patchEntry.sampleKind !== "ram" || !patchEntry.ramSamples?.length) {
      return true;
    }
    return patchEntry.ramSamples.every((s) => s.relPath && this.isSampleAvailable(s.relPath));
  }

  getMissingSamplesForPatch(patchEntry) {
    if (!patchEntry || patchEntry.sampleKind !== "ram" || !patchEntry.ramSamples?.length) {
      return [];
    }
    return patchEntry.ramSamples.filter((s) => !s.relPath || !this.isSampleAvailable(s.relPath));
  }

  async _fetchSamplesIndex() {
    if (this._samplesIndex) return this._samplesIndex;
    const url = `${this.samplesBaseUrl}/samples-index.json`;
    const res = await fetch(url);
    if (!res.ok) {
      throw runtimeError("E_DOWNLOAD_FAILED", `Failed to fetch ${url} (HTTP ${res.status})`, {
        hint: "Check network connectivity, HOBBES_SAMPLES_URL, or run with --rom-only patches offline.",
      });
    }
    this._samplesIndex = await res.json();
    return this._samplesIndex;
  }

  async _downloadAndExtractArchive(archiveName, expectedSha256 = null) {
    const url = `${this.samplesBaseUrl}/${archiveName}`;
    const res = await fetch(url);
    if (!res.ok) {
      throw runtimeError("E_DOWNLOAD_FAILED", `Failed to download ${url} (HTTP ${res.status})`, {
        hint: "Verify the GitHub Release krz-samples-v1 assets or use --offline with ROM/synth patches.",
      });
    }
    const buf = Buffer.from(await res.arrayBuffer());
    if (expectedSha256) {
      const actual = sha256Hex(buf);
      if (actual !== expectedSha256) {
        throw runtimeError(
          "E_CHECKSUM_MISMATCH",
          `SHA-256 mismatch for ${archiveName}: expected ${expectedSha256}, got ${actual}`,
        );
      }
    }
    await mkdir(this.cacheDir, { recursive: true });
    const tmpFile = join(tmpdir(), `hobbes-${process.pid}-${Date.now()}-${archiveName}`);
    await writeFile(tmpFile, buf);
    try {
      execFileSync("tar", ["-xzf", tmpFile, "-C", this.cacheDir], { stdio: "pipe" });
    } finally {
      await rm(tmpFile, { force: true });
    }
    return { archive: archiveName, bytes: buf.length, sha256: sha256Hex(buf) };
  }

  async ensurePatchRamSamples(patchEntry, downloadedOut = []) {
    const missing = this.getMissingSamplesForPatch(patchEntry);
    if (missing.length === 0) return [];
    if (this.offline) {
      throw runtimeError(
        "E_RAM_SAMPLE_MISSING",
        `Patch "${patchEntry.id}" (${patchEntry.name}) requires ${missing.length} RAM sample WAV(s) not found locally while --offline is set.`,
        {
          hint: `Run "hobbes setup --bank ${patchEntry.bank}" or "hobbes setup --samples", or choose a ROM/synth patch via "hobbes patches --rom-only".`,
          details: { patchId: patchEntry.id, bank: patchEntry.bank, missing: missing.map((m) => m.relPath || m.file) },
        },
      );
    }
    const bankEntry = await this.getBankEntry(patchEntry.bank);
    const hash = patchEntry.sampleBankHash || bankEntry?.sampleBankHash;
    if (!hash) {
      throw runtimeError("E_RAM_SAMPLE_MISSING", `No sample bank hash recorded for "${patchEntry.bank}".`);
    }
    let expectedSha = null;
    try {
      const sIdx = await this._fetchSamplesIndex();
      const bRow = sIdx.banks?.find((b) => b.hash === hash);
      expectedSha = bRow?.archiveSha256 || null;
    } catch {
      // Allow direct bank tarball download if index is absent on custom mirrors
    }
    const dl = await this._downloadAndExtractArchive(`bank-${hash}.tar.gz`, expectedSha);
    downloadedOut.push({ bank: patchEntry.bank, hash, ...dl });
    return [dl];
  }

  async loadPatchRamWavEntries(patchEntry, downloadedOut = []) {
    if (!patchEntry || patchEntry.sampleKind !== "ram" || !patchEntry.ramSamples?.length) {
      return [];
    }
    await this.ensurePatchRamSamples(patchEntry, downloadedOut);
    const out = [];
    for (const s of patchEntry.ramSamples) {
      const localPath = this.resolveLocalSamplePath(s.relPath);
      if (!localPath) {
        throw runtimeError(
          "E_RAM_SAMPLE_MISSING",
          `RAM sample "${s.relPath || s.file}" for patch "${patchEntry.id}" could not be resolved.`,
        );
      }
      const bytes = await readFile(localPath);
      out.push({
        bank: patchEntry.bank,
        key: s.key,
        file: s.file,
        relPath: s.relPath,
        bytes,
      });
    }
    return out;
  }

  async fetchSamples({ bank = null } = {}) {
    if (this.offline) {
      throw runtimeError("E_DOWNLOAD_FAILED", "Cannot download RAM samples while --offline is enabled.");
    }
    if (bank) {
      const entry = await this.getBankEntry(bank);
      if (!entry) {
        throw scoreError("E_UNKNOWN_PATCH", `Unknown bank "${bank}".`);
      }
      if (!entry.sampleBankHash) {
        return { ok: true, bank: entry.bankFile, downloaded: [], message: "Bank uses ROM/synth only; no RAM samples needed." };
      }
      let expectedSha = null;
      try {
        const sIdx = await this._fetchSamplesIndex();
        expectedSha = sIdx.banks?.find((b) => b.hash === entry.sampleBankHash)?.archiveSha256 || null;
      } catch {}
      const dl = await this._downloadAndExtractArchive(`bank-${entry.sampleBankHash}.tar.gz`, expectedSha);
      return { ok: true, bank: entry.bankFile, cacheDir: this.cacheDir, downloaded: [dl] };
    }
    const sIdx = await this._fetchSamplesIndex();
    const allArchive = sIdx.allArchive?.archive || "krz-samples-v1-all.tar.gz";
    const expectedSha = sIdx.allArchive?.sha256 || null;
    const dl = await this._downloadAndExtractArchive(allArchive, expectedSha);
    return { ok: true, cacheDir: this.cacheDir, downloaded: [dl] };
  }

  async cleanCache() {
    const samplesDir = join(this.cacheDir, "samples");
    const existed = existsSync(samplesDir);
    if (existed) {
      await rm(samplesDir, { recursive: true, force: true });
    }
    return { ok: true, cacheDir: this.cacheDir, removed: existed };
  }

  async setupStatus({ verify = false } = {}) {
    const manifest = await this.getManifest();
    const pcmPath = join(this.bundleDir, manifest.pcmRom?.file || "k2000_pcm.bin");
    const pcmReady = existsSync(pcmPath);
    let pcmShaOk = pcmReady;
    if (verify && pcmReady && manifest.pcmRom?.sha256) {
      pcmShaOk = sha256Hex(await readFile(pcmPath)) === manifest.pcmRom.sha256;
    }

    const wasmReady = existsSync(this.wasmPath);
    const wasmBytes = wasmReady ? (await stat(this.wasmPath)).size : 0;

    // Count unique RAM WAVs across manifest banks
    const allRelPaths = new Set();
    for (const b of manifest.banks || []) {
      for (const rel of Object.values(b.sampleMap || {})) {
        allRelPaths.add(rel);
      }
    }
    let inBundle = 0;
    let inCache = 0;
    let missing = 0;
    for (const rel of allRelPaths) {
      if (existsSync(join(this.bundleDir, rel))) inBundle++;
      else if (existsSync(join(this.cacheDir, rel))) inCache++;
      else missing++;
    }
    const available = inBundle + inCache;
    const source =
      available === 0 ? "none" : inBundle > 0 && inCache > 0 ? "mixed" : inBundle > 0 ? "bundle" : "cache";

    return {
      ok: wasmReady && pcmReady && pcmShaOk,
      bundleDir: this.bundleDir,
      cacheDir: this.cacheDir,
      core: {
        wasmReady,
        wasmPath: this.wasmPath,
        wasmBytes,
        pcmRomReady: pcmReady,
        pcmRomSha256Ok: pcmShaOk,
        bankCount: manifest.summary?.bankCount ?? manifest.banks?.length ?? 0,
        factoryEffectsCount: manifest.factoryEffects?.count ?? 47,
        romSynthPatchesReady:
          (manifest.summary?.romOnlyPatches ?? 0) + (manifest.summary?.synthOnlyPatches ?? 0),
      },
      samples: {
        totalRamPatches: manifest.summary?.ramSamplePatches ?? 0,
        totalWavCount: allRelPaths.size || manifest.summary?.ramSampleWavCount || 0,
        totalWavBytes: manifest.summary?.ramSampleWavBytes ?? 0,
        availableWavCount: available,
        missingWavCount: missing,
        complete: missing === 0,
        source,
      },
      nativeHost: {
        available: Boolean(this.nativeHostPath),
        path: this.nativeHostPath,
      },
    };
  }
}

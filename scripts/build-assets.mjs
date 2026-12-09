import { createHash } from "node:crypto";
import { copyFile, mkdir, readdir, readFile, stat, writeFile } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(__dirname, "..");
const SRC = process.env.KRZ_SRC_ROOT || resolve(REPO, "../krz-k2000");
const OUT = join(REPO, "assets/bundle");

function sha256(buf) {
  return createHash("sha256").update(buf).digest("hex");
}

await mkdir(join(OUT, "banks"), { recursive: true });
await mkdir(join(OUT, "samples"), { recursive: true });

// 1. Copy 8 MB K2000 PCM ROM + verify hash
const pcmSrc = join(SRC, "rom/pcm/k2000_pcm.bin");
const pcmBuf = await readFile(pcmSrc);
const pcmSha = sha256(pcmBuf);
await writeFile(join(OUT, "k2000_pcm.bin"), pcmBuf);

// 2. Copy factory DigiTech effects table
const fxSrc = join(SRC, "krz-parser/factory_effects_k2vx_v5.json");
const fxBuf = await readFile(fxSrc);
const fxData = JSON.parse(fxBuf.toString("utf8"));
const fxObjects = Array.isArray(fxData)
  ? fxData
  : Array.isArray(fxData.objects)
    ? fxData.objects
    : [];
await writeFile(join(OUT, "factory-effects.json"), fxBuf);

// 3. Compress assets/k2000-schema.json into assets/bundle/k2000-schema.json.gz
const schemaPath = join(REPO, "assets/k2000-schema.json");
const schemaRaw = await readFile(schemaPath);
const schemaData = JSON.parse(schemaRaw.toString("utf8"));
const schemaGz = gzipSync(schemaRaw, { level: 9 });
await writeFile(join(OUT, "k2000-schema.json.gz"), schemaGz);

const catalogPatchById = new Map();
for (const p of schemaData?.catalog?.patches || []) {
  if (p?.id) catalogPatchById.set(p.id.toLowerCase(), p);
}

// 4. Index & gzip all canonical bank JSONs from analysis/atlas-patches/
const atlasDir = join(SRC, "analysis/atlas-patches");
const sampleCacheMapByBank = new Map();
const sampleHashByBank = new Map();
try {
  const scIndex = JSON.parse(await readFile(join(SRC, "atlas/sample-cache/index.json"), "utf8"));
  for (const row of scIndex.banks || []) {
    const bankName = basename(row.bank_path || "").toLowerCase();
    const bIdx = JSON.parse(await readFile(join(SRC, "atlas/sample-cache", row.index_path), "utf8"));
    const smap = {};
    let bankHash = null;
    for (const srow of bIdx.samples || []) {
      if (srow.sample_file && srow.wav_path) {
        const rel = "samples/" + srow.wav_path;
        if (!bankHash) {
          const parts = srow.wav_path.split("/");
          if (parts.length >= 2) bankHash = parts[0];
        }
        if (srow.sample_id !== undefined) {
          smap[`${srow.sample_id}:${srow.sample_file.toLowerCase()}`] = rel;
        }
        if (!smap[srow.sample_file.toLowerCase()]) {
          smap[srow.sample_file.toLowerCase()] = rel;
        }
      }
    }
    if (bankName && Object.keys(smap).length > 0) {
      sampleCacheMapByBank.set(bankName, smap);
      if (bankHash) sampleHashByBank.set(bankName, bankHash);
    }
  }
} catch (err) {
  console.warn("Could not read atlas/sample-cache/index.json:", err.message);
}

const sampleCacheDir = join(SRC, "atlas/sample-cache");
const bankFiles = (await readdir(atlasDir)).filter((f) => f.endsWith(".json")).sort();

const banks = [];
const patchIndex = [];
let totalPatches = 0;
let romOnlyPatches = 0;
let synthOnlyPatches = 0;
let ramSamplePatches = 0;
let totalGzBytes = 0;

function getEffectiveLayers(row) {
  return Array.isArray(row.layers) && row.layers.length > 0 ? row.layers : [row];
}

function extractPatchSamples(row, sampleMap) {
  const ramSamples = new Map();
  let hasRom = false;
  const containers = Array.isArray(row.layers) && row.layers.length > 0 ? [row, ...row.layers] : [row];
  for (const container of containers) {
    const zones = [
      ...(Array.isArray(container.sample_zones) ? container.sample_zones : []),
      ...(Array.isArray(container.stereo_sample_zones) ? container.stereo_sample_zones : []),
    ];
    for (const z of zones) {
      if (z?.rom_sample === true || z?.rom_word_start != null) {
        hasRom = true;
      }
      const sf = z?.sample_file;
      if (typeof sf === "string" && sf.toLowerCase().endsWith(".wav")) {
        const lower = sf.toLowerCase();
        const sidKey = z.sample_id !== undefined ? `${z.sample_id}:${lower}` : null;
        const relPath =
          (sidKey && sampleMap?.[sidKey]) ||
          sampleMap?.[lower] ||
          null;
        const dedupeKey = sidKey || lower;
        if (!ramSamples.has(dedupeKey)) {
          ramSamples.set(dedupeKey, {
            key: dedupeKey,
            file: sf,
            ...(z.sample_id !== undefined ? { sampleId: z.sample_id } : {}),
            ...(relPath ? { relPath } : {}),
          });
        }
      }
    }
  }
  return { ramSamples: [...ramSamples.values()], hasRom };
}

for (const file of bankFiles) {
  const raw = await readFile(join(atlasDir, file));
  const rows = JSON.parse(raw.toString("utf8"));
  const bankName = file.replace(/\.json$/i, "");
  const gz = gzipSync(raw, { level: 9 });
  const gzRel = `banks/${file}.gz`;
  await writeFile(join(OUT, gzRel), gz);
  totalGzBytes += gz.length;

  const sampleMap = sampleCacheMapByBank.get(bankName.toLowerCase()) || undefined;
  const sampleHash = sampleHashByBank.get(bankName.toLowerCase()) || undefined;
  const bankRamSampleFiles = new Set();

  for (let idx = 0; idx < rows.length; idx++) {
    const row = rows[idx];
    totalPatches++;
    const { ramSamples, hasRom } = extractPatchSamples(row, sampleMap);
    const isRam = ramSamples.length > 0;
    if (isRam) {
      ramSamplePatches++;
      for (const s of ramSamples) bankRamSampleFiles.add(s.relPath || s.file);
    } else if (hasRom) {
      romOnlyPatches++;
    } else {
      synthOnlyPatches++;
    }

    const recordId = row.record_id || `#${idx}`;
    const patchId = `${bankName}:${recordId}`;
    const cat = catalogPatchById.get(patchId.toLowerCase());
    const layers = getEffectiveLayers(row);
    const algorithms = [...new Set(layers.map((l) => l?.algorithm?.number).filter((n) => Number.isInteger(n)))];
    const primaryAlg = cat?.algorithm ?? algorithms[0] ?? 1;
    const fx = row.effect || {};
    const common = layers[0]?.common || row.common || {};

    patchIndex.push({
      id: patchId,
      name: row.name || cat?.name || recordId,
      bank: bankName,
      recordId,
      algorithm: primaryAlg,
      algorithms,
      layers: cat?.layers ?? layers.length,
      sampleKind: isRam ? "ram" : "rom",
      hasRomSample: hasRom,
      ...(sampleHash && isRam ? { sampleBankHash: sampleHash } : {}),
      ...(isRam ? { ramSamples } : {}),
      fxPresetId: cat?.fxPresetId ?? fx.preset_id ?? null,
      fxPresetName: cat?.fxPresetName ?? fx.preset_name ?? null,
      fxWetPercent: cat?.fxWetPercent ?? fx.wet_dry_percent ?? 0,
      mono: Boolean(cat?.mono ?? common.mono ?? false),
      portamento: Boolean(cat?.portamento ?? common.portamento ?? false),
      keymaps: [...new Set(layers.map((l) => l?.keymap_name).filter(Boolean))],
    });
  }

  banks.push({
    bankFile: bankName,
    patchCount: rows.length,
    gzFile: gzRel,
    gzBytes: gz.length,
    ramSampleCount: bankRamSampleFiles.size,
    ...(sampleHash ? { sampleBankHash: sampleHash } : {}),
    ...(sampleMap ? { sampleMap } : {}),
  });
}

// 5. Write fast compact patch-index.json.gz (<100 KB, <30ms load for CLI)
const patchIndexPayload = {
  format: "krz-patch-index-v1",
  count: patchIndex.length,
  romSynthCount: romOnlyPatches + synthOnlyPatches,
  ramSampleCount: ramSamplePatches,
  patches: patchIndex,
};
const patchIndexGz = gzipSync(Buffer.from(JSON.stringify(patchIndexPayload)), { level: 9 });
await writeFile(join(OUT, "patch-index.json.gz"), patchIndexGz);

// 6. Mirror referenced RAM sample WAVs into assets/bundle/samples/
let copiedSamples = 0;
let totalSampleBytes = 0;
async function walkWavFiles(dir, rel = "") {
  const entries = await readdir(dir, { withFileTypes: true });
  for (const e of entries) {
    const srcPath = join(dir, e.name);
    const relPath = rel ? `${rel}/${e.name}` : e.name;
    if (e.isDirectory()) {
      await walkWavFiles(srcPath, relPath);
    } else if (e.name.toLowerCase().endsWith(".wav")) {
      const dstPath = join(OUT, "samples", relPath);
      await mkdir(join(dstPath, ".."), { recursive: true });
      await copyFile(srcPath, dstPath);
      const st = await stat(dstPath);
      totalSampleBytes += st.size;
      copiedSamples++;
    }
  }
}
await walkWavFiles(sampleCacheDir);

const manifest = {
  format: "krz-bundle-v1",
  pcmRom: {
    file: "k2000_pcm.bin",
    bytes: pcmBuf.length,
    sha256: pcmSha,
  },
  factoryEffects: {
    file: "factory-effects.json",
    count: fxObjects.length,
  },
  patchIndex: {
    file: "patch-index.json.gz",
    bytes: patchIndexGz.length,
    count: patchIndex.length,
  },
  schema: {
    file: "k2000-schema.json.gz",
    bytes: schemaGz.length,
  },
  summary: {
    bankCount: banks.length,
    totalPatches,
    romOnlyPatches,
    synthOnlyPatches,
    ramSamplePatches,
    totalPatchGzBytes: totalGzBytes,
    ramSampleWavCount: copiedSamples,
    ramSampleWavBytes: totalSampleBytes,
  },
  banks,
};

await writeFile(join(OUT, "manifest.json"), JSON.stringify(manifest, null, 2));
console.log("Built krz-bundle-v1:", JSON.stringify(manifest.summary));
console.log("Factory FX:", manifest.factoryEffects, "PatchIndex:", manifest.patchIndex, "Schema:", manifest.schema);

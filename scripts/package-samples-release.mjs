#!/usr/bin/env node
/**
 * Package RAM sample WAVs from assets/bundle/samples/ into GitHub Release assets
 * for the `krz-samples-v1` release tag:
 *   - 202 per-bank `bank-<hash>.tar.gz` archives (for 1-request on-demand fetch)
 *   - 1 `krz-samples-v1-all.tar.gz` full archive (for `hobbes setup --samples`)
 *   - `samples-index.json` (bank -> hash -> wavs -> sha256 + bytes)
 *   - `SHA256SUMS.txt`
 *
 * Usage:
 *   node scripts/package-samples-release.mjs --out /tmp/krz-samples-v1 [--tag krz-samples-v1]
 */

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, readdir, readFile, stat, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(__dirname, "..");

const args = process.argv.slice(2);
let outDir = resolve(REPO, "dist/samples-release");
let bundleDir = resolve(REPO, "assets/bundle");
let releaseTag = "krz-samples-v1";
let skipAllArchive = false;

for (let i = 0; i < args.length; i++) {
  if (args[i] === "--out" && args[i + 1]) outDir = resolve(args[++i]);
  else if (args[i] === "--bundle-dir" && args[i + 1]) bundleDir = resolve(args[++i]);
  else if (args[i] === "--tag" && args[i + 1]) releaseTag = args[++i];
  else if (args[i] === "--skip-all-archive") skipAllArchive = true;
}

function sha256(buf) {
  return createHash("sha256").update(buf).digest("hex");
}

const manifest = JSON.parse(await readFile(join(bundleDir, "manifest.json"), "utf8"));
const samplesRoot = join(bundleDir, "samples");

await mkdir(outDir, { recursive: true });

const hashToBanks = new Map();
for (const b of manifest.banks || []) {
  if (!b.sampleBankHash) continue;
  const arr = hashToBanks.get(b.sampleBankHash) || [];
  arr.push(b.bankFile);
  hashToBanks.set(b.sampleBankHash, arr);
}

const sampleDirs = (await readdir(samplesRoot, { withFileTypes: true }))
  .filter((d) => d.isDirectory())
  .map((d) => d.name)
  .sort();

const indexBanks = [];
const checksumLines = [];
let totalWavFiles = 0;
let totalWavBytes = 0;

for (const hash of sampleDirs) {
  const dirPath = join(samplesRoot, hash);
  const files = (await readdir(dirPath))
    .filter((f) => f.toLowerCase().endsWith(".wav"))
    .sort();
  if (files.length === 0) continue;

  const wavEntries = [];
  for (const f of files) {
    const buf = await readFile(join(dirPath, f));
    wavEntries.push({
      relPath: `samples/${hash}/${f}`,
      bytes: buf.length,
      sha256: sha256(buf),
    });
    totalWavFiles++;
    totalWavBytes += buf.length;
  }

  const archiveName = `bank-${hash}.tar.gz`;
  const archivePath = join(outDir, archiveName);
  execFileSync("tar", ["-czf", archivePath, "-C", bundleDir, `samples/${hash}`], {
    stdio: "pipe",
  });
  const archiveBuf = await readFile(archivePath);
  const archiveSha = sha256(archiveBuf);

  checksumLines.push(`${archiveSha}  ${archiveName}`);
  indexBanks.push({
    hash,
    banks: hashToBanks.get(hash) || [],
    archive: archiveName,
    archiveBytes: archiveBuf.length,
    archiveSha256: archiveSha,
    wavCount: wavEntries.length,
    wavBytes: wavEntries.reduce((s, w) => s + w.bytes, 0),
    wavs: wavEntries,
  });
}

let allArchiveInfo = null;
if (!skipAllArchive) {
  const allName = `${releaseTag}-all.tar.gz`;
  const allPath = join(outDir, allName);
  execFileSync("tar", ["-czf", allPath, "-C", bundleDir, "samples"], { stdio: "pipe" });
  const allBuf = await readFile(allPath);
  const allSha = sha256(allBuf);
  checksumLines.push(`${allSha}  ${allName}`);
  allArchiveInfo = {
    archive: allName,
    bytes: allBuf.length,
    sha256: allSha,
  };
}

const samplesIndex = {
  format: "krz-samples-index-v1",
  tag: releaseTag,
  bankArchiveCount: indexBanks.length,
  totalWavFiles,
  totalWavBytes,
  allArchive: allArchiveInfo,
  banks: indexBanks,
};

const indexBuf = Buffer.from(JSON.stringify(samplesIndex, null, 2));
await writeFile(join(outDir, "samples-index.json"), indexBuf);
checksumLines.push(`${sha256(indexBuf)}  samples-index.json`);
await writeFile(join(outDir, "SHA256SUMS.txt"), checksumLines.join("\n") + "\n");

console.log(
  JSON.stringify(
    {
      outDir,
      tag: releaseTag,
      bankArchiveCount: indexBanks.length,
      totalWavFiles,
      totalWavBytes,
      allArchiveBytes: allArchiveInfo?.bytes ?? null,
      totalReleaseAssets: checksumLines.length + 1,
    },
    null,
    2,
  ),
);

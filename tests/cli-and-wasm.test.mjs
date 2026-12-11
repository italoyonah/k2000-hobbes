import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, readdir, rm, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { createHobbesRuntime } from "../index.mjs";

const REPO = resolve(new URL("..", import.meta.url).pathname);
const CLI = join(REPO, "bin/hobbes.mjs");

async function runCli(args, { stdin = null, cwd = REPO, env = {} } = {}) {
  return new Promise((resolvePromise) => {
    const child = spawn(process.execPath, [CLI, ...args], {
      cwd,
      env: { ...process.env, ...env },
      stdio: ["pipe", "pipe", "pipe"],
    });
    let stdout = "";
    let stderr = "";
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (d) => (stdout += d));
    child.stderr.on("data", (d) => (stderr += d));
    child.on("close", (code) => resolvePromise({ code, stdout, stderr }));
    if (stdin !== null) child.stdin.write(stdin);
    child.stdin.end();
  });
}

function compareWavInt16(bufA, bufB) {
  assert.equal(bufA.subarray(0, 4).toString("ascii"), "RIFF");
  assert.equal(bufB.subarray(0, 4).toString("ascii"), "RIFF");
  assert.equal(bufA.length, bufB.length, `WAV byte length mismatch: ${bufA.length} vs ${bufB.length}`);
  assert.equal(bufA.subarray(0, 44).equals(bufB.subarray(0, 44)), true, "WAV 44-byte header mismatch");
  let maxDiff = 0;
  let diffSamples = 0;
  for (let off = 44; off < bufA.length; off += 2) {
    const a = bufA.readInt16LE(off);
    const b = bufB.readInt16LE(off);
    const d = Math.abs(a - b);
    if (d > 0) diffSamples++;
    if (d > maxDiff) maxDiff = d;
  }
  return { maxDiff, diffSamples, totalSamples: (bufA.length - 44) / 2 };
}

test("WASM offline render matches native vast-host sample-for-sample (ROM + wet DigiTech FX + multi-channel + RAM sample)", async () => {
  const work = await mkdtemp(join(tmpdir(), "hobbes-parity-"));
  const runtime = await createHobbesRuntime();
  try {
    const ramHits = await runtime.listPatches({ sampleKind: "ram", limit: 1 });
    assert.ok(ramHits.patches.length === 1, "Expected at least 1 RAM-sample patch");
    const ramPatchId = ramHits.patches[0].id;

    const cases = [
      {
        name: "rom-sweeper-wet-sweet-hall",
        code: `setcpm(124/4)
k2fx({ mode: "master", preset: "Sweet Hall", wet: 45 })
$pad: note("c3 eb3 g3 bb3").prog("10prg099.krz:0x90c9").level(-6)`,
      },
      {
        name: "alg2-acid-bass-lfo-filter",
        code: `setcpm(132/4)
$acid: note("c2 c2 eb2 g2").prog("10prg099.krz:0x90c9")
  .alg(2).f1("2POLE LOWPASS", { freq: 600, res: 18 }).lfo(1, { maxRate: 40, shape: "Sine" }).level(-4)`,
      },
      {
        name: "multi-channel-bus-ab",
        code: `setcpm(120/4)
k2fx({ mode: "master", preset: "Sweet Hall", wet: 30 })
$a: note("c3 g3").prog("10prg099.krz:0x90c9").bus("A").level(-6)
$b: note("e4 b4").prog("10prg099.krz:0x90dd").bus("B").level(-9)`,
      },
      {
        name: "ram-sample-patch",
        code: `setcpm(120/4)
$ram: note("c3 e3 g3").prog("${ramPatchId}").level(-3)`,
      },
    ];

    for (const c of cases) {
      const wasmWav = join(work, `${c.name}-wasm.wav`);
      const nativeWav = join(work, `${c.name}-native.wav`);
      const rWasm = await runtime.render(c.code, {
        outPath: wasmWav,
        cycles: 1,
        tailSeconds: 0.25,
        engine: "wasm",
      });
      const rNative = await runtime.render(c.code, {
        outPath: nativeWav,
        cycles: 1,
        tailSeconds: 0.25,
        engine: "native",
      });

      assert.equal(rWasm.health.hasNan, false, `${c.name}: NaN in WASM`);
      assert.equal(rWasm.health.silent, false, `${c.name}: WASM silent`);

      const diff = compareWavInt16(await readFile(wasmWav), await readFile(nativeWav));
      assert.equal(
        diff.maxDiff,
        0,
        `${c.name}: WASM vs native differed (maxDiff=${diff.maxDiff}, diffSamples=${diff.diffSamples}/${diff.totalSamples})`,
      );
      assert.ok(
        Math.abs(rWasm.metrics.rmsLeftDB - rNative.metrics.rmsLeftDB) < 1e-4,
        `${c.name}: RMS L mismatch (${rWasm.metrics.rmsLeftDB} vs ${rNative.metrics.rmsLeftDB})`,
      );
      assert.ok(
        Math.abs(rWasm.metrics.rmsRightDB - rNative.metrics.rmsRightDB) < 1e-4,
        `${c.name}: RMS R mismatch`,
      );
    }
  } finally {
    await runtime.dispose();
    await rm(work, { recursive: true, force: true });
  }
});

test("CLI noun-verb commands, resolved inspect, JSONL, schema-backed --fields, and legacy aliases", async () => {
  const pSearch = await runCli(["patches", "list", "--search", "Sweeper", "--rom-only", "--json", "--fields", "id,name,algorithm"]);
  assert.equal(pSearch.code, 0, pSearch.stderr);
  const pRows = JSON.parse(pSearch.stdout);
  assert.ok(Array.isArray(pRows) && pRows.length >= 1);
  assert.deepEqual(Object.keys(pRows[0]).sort(), ["algorithm", "id", "name"]);

  // Empty search + valid row --fields must succeed with [] (not exit 2!)
  const pEmpty = await runCli(["patches", "list", "--search", "zzzznotapatch", "--rom-only", "--json", "--fields", "id,name,algorithm"]);
  assert.equal(pEmpty.code, 0, pEmpty.stdout + pEmpty.stderr);
  assert.deepEqual(JSON.parse(pEmpty.stdout), []);

  // Empty search + invalid field still fails with availableRowFields
  const pEmptyBad = await runCli(["patches", "list", "--search", "zzzznotapatch", "--json", "--fields", "bogusField"]);
  assert.equal(pEmptyBad.code, 2);
  const pEmptyBadJson = JSON.parse(pEmptyBad.stdout);
  assert.equal(pEmptyBadJson.error.code, "E_INVALID_JSON_FIELD");
  assert.ok(pEmptyBadJson.error.details.availableRowFields.includes("id"));

  // JSONL streaming output
  const pJsonl = await runCli(["patches", "list", "--search", "bass", "--rom-only", "--limit", "3", "--jsonl", "--fields", "id,name"]);
  assert.equal(pJsonl.code, 0, pJsonl.stderr);
  const jsonlLines = pJsonl.stdout.trim().split("\n").map((l) => JSON.parse(l));
  assert.equal(jsonlLines.length, 3);
  assert.deepEqual(Object.keys(jsonlLines[0]).sort(), ["id", "name"]);

  // banks list + legacy patches --banks
  const pBanks = await runCli(["banks", "list", "--limit", "5", "--json"]);
  assert.equal(pBanks.code, 0);
  const banksData = JSON.parse(pBanks.stdout);
  assert.equal(banksData.total, 260);
  assert.equal(banksData.banks.length, 5);

  const pBanksLegacy = await runCli(["patches", "--banks", "--limit", "2", "--json"]);
  assert.equal(pBanksLegacy.code, 0);
  assert.equal(JSON.parse(pBanksLegacy.stdout).banks.length, 2);

  // patches get resolves numeric DSP slot & control source IDs into readable names
  const pInsp = await runCli(["patches", "get", "10prg099.krz:0x90c9", "--json"]);
  assert.equal(pInsp.code, 0);
  const insp = JSON.parse(pInsp.stdout);
  assert.equal(insp.patch.name, "Sweeper");
  assert.equal(insp.patch.layers, 3);
  assert.equal(insp.patch.sampleKind, "rom");
  assert.equal(insp.patch.layerMeta[0].slots["1"].name, "2POLE LOWPASS");
  assert.equal(insp.patch.layerMeta[0].blocks["F1:0"].control, "ENV2");

  // patches get on ambiguous bare name fails consistently with E_AMBIGUOUS_PATCH + candidates
  const pAmb = await runCli(["patches", "get", "Sweeper", "--json"]);
  assert.equal(pAmb.code, 1);
  const pAmbJson = JSON.parse(pAmb.stdout);
  assert.equal(pAmbJson.ok, false);
  assert.equal(pAmbJson.error.code, "E_AMBIGUOUS_PATCH");
  assert.ok(pAmbJson.error.details.candidates.length >= 2);
  assert.equal(pAmbJson.error.details.candidates[0].sampleKind, "rom");

  // fx presets, fx configs, fx get
  const fxList = await runCli(["fx", "presets", "--json"]);
  assert.equal(fxList.code, 0);
  assert.equal(JSON.parse(fxList.stdout).total, 47);

  const fxCfgs = await runCli(["fx", "configs", "--json"]);
  assert.equal(fxCfgs.code, 0);
  assert.equal(JSON.parse(fxCfgs.stdout).total, 27);

  const fxInsp = await runCli(["fx", "get", "Sweet Hall", "--json"]);
  assert.equal(fxInsp.code, 0);
  const fxData = JSON.parse(fxInsp.stdout);
  assert.equal(fxData.preset.id, 1);
  assert.equal(fxData.preset.configurationId, 6);
  assert.ok(fxData.preset.parameters.length > 0);
  assert.notEqual(fxData.preset.parameters[0].defaultValue, null);

  // schema get
  const schSum = await runCli(["schema", "get", "--json"]);
  assert.equal(schSum.code, 0);
  const sum = JSON.parse(schSum.stdout);
  assert.equal(sum.counts.patches, 2377);
  assert.equal(sum.counts.algorithms, 31);
  assert.equal(sum.counts.dspFunctions, 66);

  const schAlg = await runCli(["schema", "get", "--alg", "2", "--json"]);
  assert.equal(schAlg.code, 0);
  assert.equal(JSON.parse(schAlg.stdout).algorithm.number, 2);

  const schFn = await runCli(["schema", "get", "--fn", "2POLE LOWPASS", "--json"]);
  assert.equal(schFn.code, 0);
  assert.ok(JSON.parse(schFn.stdout).function.compatibleSlots.length > 0);

  // setup status + dry-run clean
  const st = await runCli(["setup", "status", "--verify", "--json"]);
  assert.equal(st.code, 0);
  const stData = JSON.parse(st.stdout);
  assert.equal(stData.core.wasmReady, true);
  assert.equal(stData.core.pcmRomSha256Ok, true);
  assert.equal(stData.core.factoryEffectsCount, 47);
  assert.equal(stData.core.romSynthPatchesReady, 1829);

  const dryClean = await runCli(["setup", "clean", "--dry-run", "--json"]);
  assert.equal(dryClean.code, 0);
  assert.equal(JSON.parse(dryClean.stdout).dryRun, true);

  // describe & --help --json
  const desc = await runCli(["describe"]);
  assert.equal(desc.code, 0);
  const descJson = JSON.parse(desc.stdout);
  assert.equal(descJson.ok, true);
  assert.ok(descJson.commands.some((c) => c.id === "score.render"));
  assert.equal(descJson.commands.some((c) => c.id === "mcp"), false, "MCP command must be removed");

  const helpJson = await runCli(["score", "render", "--help", "--json"]);
  assert.equal(helpJson.code, 0);
  assert.equal(JSON.parse(helpJson.stdout).command.id, "score.render");
});

test("CLI strict parser rejects unknown flags with didYouMean, prevents --json filename swallowing, and catches conflicts", async () => {
  // Unknown flag --output suggests --out
  const badFlag = await runCli(["score", "render", "-e", 'note("c3").prog("10prg099.krz:0x90c9")', "--output", "/tmp/x.wav", "--json"]);
  assert.equal(badFlag.code, 2);
  const badFlagJson = JSON.parse(badFlag.stdout);
  assert.equal(badFlagJson.ok, false);
  assert.equal(badFlagJson.error.code, "E_UNKNOWN_FLAG");
  assert.ok(badFlagJson.error.details.didYouMean.includes("--out"));

  // Unknown flag on patches list fails loudly
  const bogus = await runCli(["patches", "list", "--bogus-flag", "--json"]);
  assert.equal(bogus.code, 2);
  assert.equal(JSON.parse(bogus.stdout).error.code, "E_UNKNOWN_FLAG");

  // --json never swallows a typo'd filename
  const typoFile = await runCli(["validate", "--json", "nonexistent-score-file.js"]);
  assert.equal(typoFile.code, 2);
  assert.equal(JSON.parse(typoFile.stdout).error.code, "E_FILE_NOT_FOUND");

  // Conflicting legacy action flags fail loudly
  const conflict = await runCli(["patches", "--banks", "--inspect", "10prg099.krz:0x90c9", "--json"]);
  assert.equal(conflict.code, 2);
  assert.equal(JSON.parse(conflict.stdout).error.code, "E_CONFLICTING_FLAGS");

  // Conflicting -e and file positional fail loudly
  const bothInputs = await runCli(["validate", "-", "-e", 'note("c3").prog("10prg099.krz:0x90c9")', "--json"]);
  assert.equal(bothInputs.code, 2);
  assert.equal(JSON.parse(bothInputs.stdout).error.code, "E_CONFLICTING_FLAGS");

  // Removed `mcp` command fails cleanly with exit 2
  const mcpGone = await runCli(["mcp", "--json"]);
  assert.equal(mcpGone.code, 2);
  assert.equal(JSON.parse(mcpGone.stdout).error.code, "E_UNKNOWN_COMMAND");
});

test("CLI validate, render (no-disk-write default, stems, --fail-on-health), -e inline, repl, and exit codes 0/1/2/3", async () => {
  const work = await mkdtemp(join(tmpdir(), "hobbes-cli-"));
  try {
    // validate strict failure has unified top-level error + exitCode
    const badStrict = await runCli(["score", "validate", "-e", 'note("c3 e3").prog("10prg099.krz:0x90c9").lpf(800)', "--mode", "strict", "--json"]);
    assert.equal(badStrict.code, 1);
    const badJson = JSON.parse(badStrict.stdout);
    assert.equal(badJson.ok, false);
    assert.equal(badJson.exitCode, 1);
    assert.equal(badJson.error.code, "E_WEBAUDIO_ONLY");
    assert.equal(badJson.errors[0].code, "E_WEBAUDIO_ONLY");
    assert.ok(badJson.error.hint);

    // validate ambiguous patch includes self-healing candidates
    const ambVal = await runCli(["score", "validate", "-e", 'note("c3").prog("Sweeper")', "--json"]);
    assert.equal(ambVal.code, 1);
    const ambJson = JSON.parse(ambVal.stdout);
    assert.equal(ambJson.error.code, "E_AMBIGUOUS_PATCH");
    assert.ok(Array.isArray(ambJson.error.details.candidates) && ambJson.error.details.candidates.length >= 2);
    assert.equal(ambJson.error.details.candidates[0].sampleKind, "rom");

    const hyb = await runCli(["validate", "-", "--mode", "hybrid", "--json"], {
      stdin: 'stack(note("c3").prog("10prg099.krz:0x90c9"), note("c4").s("sawtooth"))',
    });
    assert.equal(hyb.code, 0);
    const hybJson = JSON.parse(hyb.stdout);
    assert.ok(hybJson.warnings.some((w) => w.code === "W_HYBRID_STRUDEL_LANES_SKIPPED"));

    const badField = await runCli(["schema", "get", "--json", "--fields", "nonExistentField"]);
    assert.equal(badField.code, 2);
    const badFieldJson = JSON.parse(badField.stdout);
    assert.equal(badFieldJson.error.code, "E_INVALID_JSON_FIELD");
    assert.ok(Array.isArray(badFieldJson.error.details.availableFields));

    // Render without -o writes ZERO files in CWD
    const emptyCwd = join(work, "clean-cwd");
    await mkdir(emptyCwd, { recursive: true });
    const noDisk = await runCli(
      ["score", "render", "-e", 'note("c3 eb3 g3").prog("10prg099.krz:0x90c9")', "--cycles", "1", "--tail", "0.2", "--fail-on-health", "--json"],
      { cwd: emptyCwd },
    );
    assert.equal(noDisk.code, 0, noDisk.stdout + noDisk.stderr);
    const noDiskJson = JSON.parse(noDisk.stdout);
    assert.equal(noDiskJson.ok, true);
    assert.equal(noDiskJson.wroteWav, false);
    assert.equal(noDiskJson.outPath, null);
    assert.deepEqual(await readdir(emptyCwd), []);

    // --fail-on-health exits 1 with E_AUDIO_HEALTH on silent audio
    const silentFail = await runCli(
      ["score", "render", "-e", 'note("c3").prog("PINKFL25.k25.krz:0x90ce")', "--cycles", "1", "--tail", "0.1", "--fail-on-health", "--json"],
    );
    assert.equal(silentFail.code, 1, silentFail.stdout);
    const silentJson = JSON.parse(silentFail.stdout);
    assert.equal(silentJson.ok, false);
    assert.equal(silentJson.error.code, "E_AUDIO_HEALTH");
    assert.equal(silentJson.health.silent, true);

    // Explicit -o + --stems + --bus-stems writes all WAVs
    const stemsDir = join(work, "stems");
    const outWav = join(work, "mix.wav");
    const ren = await runCli(
      ["score", "render", "-", "-o", outWav, "--stems", stemsDir, "--bus-stems", "--stems-dry", "--cycles", "1", "--tail", "0.2", "--json"],
      {
        stdin: `setcpm(120/4)
k2fx({ mode: "master", preset: "Sweet Hall", wet: 40 })
$bass: note("c2 g2").prog("10prg099.krz:0x90c9").bus("A").level(-6)
$lead: note("e4 b4").prog("10prg099.krz:0x90dd").bus("B").level(-9)`,
      },
    );
    assert.equal(ren.code, 0, ren.stderr);
    const renJson = JSON.parse(ren.stdout);
    assert.equal(renJson.ok, true);
    assert.equal(renJson.wroteWav, true);
    assert.equal(renJson.health.ok, true);
    assert.equal(existsSync(outWav), true);
    assert.equal(existsSync(join(stemsDir, "mix.wav")), true);
    assert.equal(existsSync(join(stemsDir, "bus-A.wav")), true);
    assert.equal(existsSync(join(stemsDir, "bus-B.wav")), true);
    assert.equal(existsSync(join(stemsDir, "ch01-bass.wav")), true);
    assert.equal(existsSync(join(stemsDir, "ch02-lead.wav")), true);

    // repl --url-only works with inline -e
    const replUrl = await runCli(["repl", "-e", 'note("c3 e3 g3").prog("10prg099.krz:0x90c9")', "--url-only", "--json"]);
    assert.equal(replUrl.code, 0);
    const replJson = JSON.parse(replUrl.stdout);
    assert.match(replJson.url, /#code=[zu]:/);

    // Offline missing RAM sample exits 3
    const shadowBundle = join(work, "shadow-bundle");
    const emptyCache = join(work, "empty-cache");
    await mkdir(shadowBundle, { recursive: true });
    for (const f of ["manifest.json", "k2000_pcm.bin", "factory-effects.json", "patch-index.json.gz", "k2000-schema.json.gz", "banks"]) {
      await symlink(join(REPO, "assets/bundle", f), join(shadowBundle, f));
    }
    const ramList = JSON.parse((await runCli(["patches", "list", "--ram-only", "--limit", "1", "--json"])).stdout);
    const ramId = ramList.patches[0].id;
    const offlineFail = await runCli(
      ["score", "render", "-e", `note("c3").prog("${ramId}")`, "--offline", "--bundle-dir", shadowBundle, "--cache-dir", emptyCache, "--json"],
    );
    assert.equal(offlineFail.code, 3, offlineFail.stdout + offlineFail.stderr);
    const offlineJson = JSON.parse(offlineFail.stdout);
    assert.equal(offlineJson.error.code, "E_RAM_SAMPLE_MISSING");
  } finally {
    await rm(work, { recursive: true, force: true });
  }
});

test("Audit regressions: text validate, bakeSong --song-out, --stems-dry bypass, patterned .alg + .enable/.xfade WASM render, global FUN auto-common, fxcc routing, effectId error", async () => {
  const work = await mkdtemp(join(tmpdir(), "hobbes-audit-reg-"));
  const runtime = await createHobbesRuntime();
  try {
    // 1. hobbes score validate text mode does not crash and prints duration
    const valTxt = await runCli([
      "score",
      "validate",
      "-e",
      '$lead: note("c3 e3").prog("10prg099.krz:0x90c9").bus("B").pan(-0.5).level(-7)',
      "--cycles",
      "1",
    ]);
    assert.equal(valTxt.code, 0, valTxt.stderr + valTxt.stdout);
    assert.match(valTxt.stdout, /OK \(strict\).*\(\d+\.\d{2}s\)/);

    // 2. runtime.validate returns accurate channels[].bus/pan/gainDB
    const v = await runtime.validate(
      '$lead: note("c3 e3").prog("10prg099.krz:0x90c9").bus("B").pan(-0.5).level(-7)',
      { cycles: 1 },
    );
    assert.equal(v.ok, true);
    assert.equal(v.channels[0].bus, "B");
    assert.equal(v.channels[0].pan, -0.5);
    assert.equal(v.channels[0].gainDB, -7);

    // 3. runtime.bakeSong & CLI --song-out work end-to-end
    const songOut = join(work, "baked-song.json");
    const songRes = await runCli([
      "score",
      "validate",
      "-e",
      'note("c3 e3 g3").prog("10prg099.krz:0x90c9").level(-6)',
      "--cycles",
      "1",
      "--song-out",
      songOut,
      "--json",
    ]);
    assert.equal(songRes.code, 0, songRes.stderr + songRes.stdout);
    assert.equal(existsSync(songOut), true);
    const baked = JSON.parse(await readFile(songOut, "utf8"));
    assert.equal(baked.tracks.length, 1);
    assert.equal(baked.tracks[0].events.length, 3);

    // 4. Patterned .alg("1 2") + LayerBuilder .enable()/.xfade() render cleanly in WASM
    const algRen = await runtime.render(
      `setcpm(120/4)
note("c2 g2 c3 g2").prog("10prg099.krz:0x90d9").alg("1 2").k2layer(0, l => l.enable("ModWheel", 0, 127).xfade("Data")).mwheel(1).data(1).level(-6)`,
      { cycles: 1, tailSeconds: 0.2, metricsOnly: true },
    );
    assert.equal(algRen.ok, true);
    assert.equal(algRen.health.ok, true, algRen.health.issues.join("; "));

    // 5. Global FUN2 auto-enables common.globals without explicit .common({ globals: true })
    const gfunBase = await runtime.render(
      `setcpm(120/4)
note("c2 ~").prog("10prg099.krz:0x90d9").alg(2).f1("2POLE LOWPASS", { freq: 300, res: 12 }).level(-6)`,
      { cycles: 1, tailSeconds: 0.1, metricsOnly: true },
    );
    const gfunMod = await runtime.render(
      `setcpm(120/4)
note("c2 ~").prog("10prg099.krz:0x90d9").alg(2).f1("2POLE LOWPASS", { freq: 300, res: 12, src1: ["FUN2", 64] }).fun(2, { op: "a+b", a: "On", b: "On", global: true }).level(-6)`,
      { cycles: 1, tailSeconds: 0.1, metricsOnly: true },
    );
    assert.equal(gfunMod.ok, true);
    assert.ok(Math.abs(gfunMod.metrics.rmsLeftDB - gfunBase.metrics.rmsLeftDB) > 0.5, `global FUN2 should audibly modulate filter (${gfunMod.metrics.rmsLeftDB} vs ${gfunBase.metrics.rmsLeftDB})`);

    // 6. --stems-dry actually bypasses DigiTech FX on per-channel stems
    const stemsDir = join(work, "dry-stems");
    const dryRen = await runCli(
      [
        "score",
        "render",
        "-e",
        `setcpm(120/4)
k2fx({ mode: "master", preset: "Delay Big Hall", wet: 90 })
$hit: note("~ ~ ~ c4").prog("10prg099.krz:0x90cd").bus("A").clip(0.1).level(-6)`,
        "--cycles",
        "1",
        "--tail",
        "0.8",
        "--stems",
        stemsDir,
        "--stems-dry",
        "--json",
      ],
    );
    assert.equal(dryRen.code, 0, dryRen.stderr + dryRen.stdout);
    const mixBuf = await readFile(join(stemsDir, "mix.wav"));
    const stemBuf = await readFile(join(stemsDir, "ch01-hit.wav"));
    // Compare tail RMS of last 0.5s (44100 Hz, 16-bit stereo = 4 bytes/frame)
    const tailBytes = 22050 * 4;
    const tailRms = (buf) => {
      const start = buf.length - tailBytes;
      let sum = 0;
      let n = 0;
      for (let i = start; i + 1 < buf.length; i += 2) {
        const v = buf.readInt16LE(i) / 32768;
        sum += v * v;
        n++;
      }
      return Math.sqrt(sum / Math.max(1, n));
    };
    assert.ok(tailRms(mixBuf) > 1e-4, `expected audible Cathedral wet tail in mix, got ${tailRms(mixBuf)}`);
    assert.ok(tailRms(stemBuf) < tailRms(mixBuf) * 0.25, `expected dry stem tail (${tailRms(stemBuf)}) << wet mix tail (${tailRms(mixBuf)})`);

    // 7. Global fxcc() on .ch(2) and per-lane .fxcc() on non-zero channel both reach master FX
    const fxDry = await runtime.render(
      `setcpm(120/4)
k2fx({ mode: "master", preset: "Delay Big Hall", wet: 50 })
fxcc(91, 0)
$a: note("~ ~ ~ c4").prog("10prg099.krz:0x90cd").ch(2).bus("A").clip(0.1).level(-6)`,
      { cycles: 1, tailSeconds: 1.0, metricsOnly: true },
    );
    const fxWet = await runtime.render(
      `setcpm(120/4)
k2fx({ mode: "master", preset: "Delay Big Hall", wet: 50 })
fxcc(91, 1)
$a: note("~ ~ ~ c4").prog("10prg099.krz:0x90cd").ch(2).bus("A").clip(0.1).level(-6)`,
      { cycles: 1, tailSeconds: 1.0, metricsOnly: true },
    );
    assert.ok(
      fxWet.metrics.tailRMSDB > fxDry.metrics.tailRMSDB + 6,
      `expected fxcc(91,1) on .ch(2) to boost tail (${fxWet.metrics.tailRMSDB} vs ${fxDry.metrics.tailRMSDB})`,
    );

    const laneFxDry = await runtime.render(
      `setcpm(120/4)
k2fx({ mode: "master", preset: "Delay Big Hall", wet: 50 })
$a: note("c2 ~ ~ ~").prog("10prg099.krz:0x90d9").bus("B").clip(0.1).level(-12)
$b: note("~ ~ ~ c4").prog("10prg099.krz:0x90cd").bus("A").clip(0.1).fxcc(91, 0).level(-6)`,
      { cycles: 1, tailSeconds: 1.0, metricsOnly: true },
    );
    const laneFxWet = await runtime.render(
      `setcpm(120/4)
k2fx({ mode: "master", preset: "Delay Big Hall", wet: 50 })
$a: note("c2 ~ ~ ~").prog("10prg099.krz:0x90d9").bus("B").clip(0.1).level(-12)
$b: note("~ ~ ~ c4").prog("10prg099.krz:0x90cd").bus("A").clip(0.1).fxcc(91, 1).level(-6)`,
      { cycles: 1, tailSeconds: 1.0, metricsOnly: true },
    );
    assert.ok(
      laneFxWet.metrics.tailRMSDB > laneFxDry.metrics.tailRMSDB + 6,
      `expected lane .fxcc(91,1) on ch2 to boost tail (${laneFxWet.metrics.tailRMSDB} vs ${laneFxDry.metrics.tailRMSDB})`,
    );

    // 8. Unsupported user effectId fails explicitly instead of being silently ignored
    await assert.rejects(
      () =>
        runtime.render(
          `setcpm(120/4)
k2fx({ mode: "master", effectId: "user-fx-1", wet: 40 })
note("c3").prog("10prg099.krz:0x90c9")`,
          { cycles: 1, tailSeconds: 0.1, metricsOnly: true },
        ),
      /effectId|user effect|not supported/i,
    );
  } finally {
    await runtime.dispose();
    await rm(work, { recursive: true, force: true });
  }
});

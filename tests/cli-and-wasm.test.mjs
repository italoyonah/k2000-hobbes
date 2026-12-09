import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { createHobbesRuntime } from "../index.mjs";

const REPO = resolve(new URL("..", import.meta.url).pathname);
const CLI = join(REPO, "bin/hobbes.mjs");

async function runCli(args, { stdin = null } = {}) {
  return new Promise((resolvePromise) => {
    const child = spawn(process.execPath, [CLI, ...args], {
      cwd: REPO,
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

test("CLI patches, fx, schema, and setup commands return clean projected JSON with exit 0", async () => {
  const pSearch = await runCli(["patches", "--search", "Sweeper", "--rom-only", "--json", "id,name,algorithm"]);
  assert.equal(pSearch.code, 0, pSearch.stderr);
  const pRows = JSON.parse(pSearch.stdout);
  assert.ok(Array.isArray(pRows) && pRows.length >= 1);
  assert.deepEqual(Object.keys(pRows[0]).sort(), ["algorithm", "id", "name"]);

  const pBanks = await runCli(["patches", "--banks", "--limit", "5", "--json"]);
  assert.equal(pBanks.code, 0);
  const banksData = JSON.parse(pBanks.stdout);
  assert.equal(banksData.total, 260);
  assert.equal(banksData.banks.length, 5);

  const pInsp = await runCli(["patches", "--inspect", "10prg099.krz:0x90c9", "--json"]);
  assert.equal(pInsp.code, 0);
  const insp = JSON.parse(pInsp.stdout);
  assert.equal(insp.patch.name, "Sweeper");
  assert.equal(insp.patch.layers, 3);
  assert.equal(insp.patch.sampleKind, "rom");

  const fxList = await runCli(["fx", "--list", "--json"]);
  assert.equal(fxList.code, 0);
  assert.equal(JSON.parse(fxList.stdout).total, 47);

  const fxCfgs = await runCli(["fx", "--configs", "--json"]);
  assert.equal(fxCfgs.code, 0);
  assert.equal(JSON.parse(fxCfgs.stdout).total, 27);

  const fxInsp = await runCli(["fx", "--inspect", "Sweet Hall", "--json"]);
  assert.equal(fxInsp.code, 0);
  const fxData = JSON.parse(fxInsp.stdout);
  assert.equal(fxData.preset.id, 1);
  assert.equal(fxData.preset.configurationId, 6);
  assert.ok(fxData.preset.parameters.length > 0);
  assert.notEqual(fxData.preset.parameters[0].defaultValue, null);

  const schSum = await runCli(["schema", "--json"]);
  assert.equal(schSum.code, 0);
  const sum = JSON.parse(schSum.stdout);
  assert.equal(sum.counts.patches, 2377);
  assert.equal(sum.counts.algorithms, 31);
  assert.equal(sum.counts.dspFunctions, 66);

  const schAlg = await runCli(["schema", "--alg", "2", "--json"]);
  assert.equal(schAlg.code, 0);
  assert.equal(JSON.parse(schAlg.stdout).algorithm.number, 2);

  const schFn = await runCli(["schema", "--fn", "2POLE LOWPASS", "--json"]);
  assert.equal(schFn.code, 0);
  assert.ok(JSON.parse(schFn.stdout).function.compatibleSlots.length > 0);

  const st = await runCli(["setup", "--status", "--verify", "--json"]);
  assert.equal(st.code, 0);
  const stData = JSON.parse(st.stdout);
  assert.equal(stData.core.wasmReady, true);
  assert.equal(stData.core.pcmRomSha256Ok, true);
  assert.equal(stData.core.factoryEffectsCount, 47);
  assert.equal(stData.core.romSynthPatchesReady, 1829);
});

test("CLI validate, render (stems + bus-stems), repl --url-only, and exit codes 0/1/2/3", async () => {
  const work = await mkdtemp(join(tmpdir(), "hobbes-cli-"));
  try {
    const badStrict = await runCli(["validate", "-", "--mode", "strict", "--json"], {
      stdin: 'note("c3 e3").prog("10prg099.krz:0x90c9").lpf(800)',
    });
    assert.equal(badStrict.code, 1);
    const badJson = JSON.parse(badStrict.stdout);
    assert.equal(badJson.ok, false);
    assert.equal(badJson.errors[0].code, "E_WEBAUDIO_ONLY");
    assert.ok(badJson.errors[0].hint);

    const hyb = await runCli(["validate", "-", "--mode", "hybrid", "--json"], {
      stdin: 'stack(note("c3").prog("10prg099.krz:0x90c9"), note("c4").s("sawtooth"))',
    });
    assert.equal(hyb.code, 0);
    const hybJson = JSON.parse(hyb.stdout);
    assert.ok(hybJson.warnings.some((w) => w.code === "W_HYBRID_STRUDEL_LANES_SKIPPED"));

    const badField = await runCli(["schema", "--json", "nonExistentField"]);
    assert.equal(badField.code, 2);
    const badFieldJson = JSON.parse(badField.stdout);
    assert.equal(badFieldJson.error.code, "E_INVALID_JSON_FIELD");
    assert.ok(Array.isArray(badFieldJson.error.details.availableFields));

    const stemsDir = join(work, "stems");
    const outWav = join(work, "mix.wav");
    const ren = await runCli(
      ["render", "-", "-o", outWav, "--stems", stemsDir, "--bus-stems", "--stems-dry", "--cycles", "1", "--tail", "0.2", "--json"],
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
    assert.equal(renJson.health.ok, true);
    assert.equal(existsSync(outWav), true);
    assert.equal(existsSync(join(stemsDir, "mix.wav")), true);
    assert.equal(existsSync(join(stemsDir, "bus-A.wav")), true);
    assert.equal(existsSync(join(stemsDir, "bus-B.wav")), true);
    assert.equal(existsSync(join(stemsDir, "ch01-bass.wav")), true);
    assert.equal(existsSync(join(stemsDir, "ch02-lead.wav")), true);

    const replUrl = await runCli(["repl", "-", "--url-only", "--json"], {
      stdin: 'note("c3 e3 g3").prog("10prg099.krz:0x90c9")',
    });
    assert.equal(replUrl.code, 0);
    const replJson = JSON.parse(replUrl.stdout);
    assert.match(replJson.url, /#code=[zu]:/);

    const shadowBundle = join(work, "shadow-bundle");
    const emptyCache = join(work, "empty-cache");
    await mkdir(shadowBundle, { recursive: true });
    for (const f of ["manifest.json", "k2000_pcm.bin", "factory-effects.json", "patch-index.json.gz", "k2000-schema.json.gz", "banks"]) {
      await symlink(join(REPO, "assets/bundle", f), join(shadowBundle, f));
    }
    const ramList = JSON.parse((await runCli(["patches", "--ram-only", "--limit", "1", "--json"])).stdout);
    const ramId = ramList.patches[0].id;
    const offlineFail = await runCli(
      ["render", "-", "--metrics-only", "--offline", "--bundle-dir", shadowBundle, "--cache-dir", emptyCache, "--json"],
      { stdin: `note("c3").prog("${ramId}")` },
    );
    assert.equal(offlineFail.code, 3, offlineFail.stdout + offlineFail.stderr);
    const offlineJson = JSON.parse(offlineFail.stdout);
    assert.equal(offlineJson.error.code, "E_RAM_SAMPLE_MISSING");
  } finally {
    await rm(work, { recursive: true, force: true });
  }
});

test("hobbes mcp stdio JSON-RPC 2.0 round-trip (tools, resources, render, play-gated)", async () => {
  const child = spawn(process.execPath, [CLI, "mcp", "--offline"], {
    cwd: REPO,
    stdio: ["pipe", "pipe", "pipe"],
  });

  const responses = new Map();
  let buf = "";
  child.stdout.setEncoding("utf8");
  child.stdout.on("data", (chunk) => {
    buf += chunk;
    let idx;
    while ((idx = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, idx).trim();
      buf = buf.slice(idx + 1);
      if (!line) continue;
      const msg = JSON.parse(line);
      if (msg.id !== undefined && responses.has(msg.id)) {
        responses.get(msg.id)(msg);
        responses.delete(msg.id);
      }
    }
  });

  let seq = 0;
  const rpc = (method, params = {}) => {
    const id = ++seq;
    return new Promise((resolvePromise, rejectPromise) => {
      const timer = setTimeout(() => rejectPromise(new Error(`MCP timeout on ${method}`)), 10000);
      responses.set(id, (msg) => {
        clearTimeout(timer);
        resolvePromise(msg);
      });
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  };

  try {
    const init = await rpc("initialize", { protocolVersion: "2024-11-05", clientInfo: { name: "test", version: "1" } });
    assert.equal(init.result.serverInfo.name, "k2000-hobbes");

    const listed = await rpc("tools/list");
    const names = listed.result.tools.map((t) => t.name);
    assert.ok(names.includes("hobbes_patches"));
    assert.ok(names.includes("hobbes_validate"));
    assert.ok(names.includes("hobbes_render"));
    assert.equal(names.includes("hobbes_play"), false, "hobbes_play must be hidden without --allow-play");

    const resList = await rpc("resources/list");
    assert.ok(resList.result.resources.some((r) => r.uri === "hobbes://llms.txt"));

    const resRead = await rpc("resources/read", { uri: "hobbes://schema/summary" });
    const summaryObj = JSON.parse(resRead.result.contents[0].text);
    assert.equal(summaryObj.counts.patches, 2377);

    const val = await rpc("tools/call", {
      name: "hobbes_validate",
      arguments: { code: 'note("c3 e3 g3").prog("10prg099.krz:0x90c9")', mode: "strict", cycles: 1 },
    });
    const valObj = JSON.parse(val.result.content[0].text);
    assert.equal(valObj.ok, true);

    const ren = await rpc("tools/call", {
      name: "hobbes_render",
      arguments: {
        code: 'note("c3 e3 g3").prog("10prg099.krz:0x90c9")',
        metricsOnly: true,
        cycles: 1,
        tailSeconds: 0.2,
      },
    });
    const renObj = JSON.parse(ren.result.content[0].text);
    assert.equal(renObj.ok, true);
    assert.equal(renObj.engine, "wasm");
    assert.equal(renObj.health.ok, true);

    const errCall = await rpc("tools/call", {
      name: "hobbes_render",
      arguments: { code: 'note("c3").prog("10prg099.krz:0x90c9").lpf(500)', metricsOnly: true },
    });
    assert.equal(errCall.result.isError, true);
    const errObj = JSON.parse(errCall.result.content[0].text);
    assert.equal(errObj.error.code, "E_WEBAUDIO_ONLY");
  } finally {
    child.stdin.end();
    child.kill("SIGTERM");
  }
});

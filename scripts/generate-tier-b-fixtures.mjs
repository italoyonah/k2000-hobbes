import { execFile } from "node:child_process";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { compileHobbes } from "../packages/hobbes/src/index.mjs";

const execFileAsync = promisify(execFile);
const REPO_ROOT = new URL("..", import.meta.url).pathname.replace(/\/$/, "");
const ENGINE_ROOT = process.env.KRZ_SRC_ROOT || `${REPO_ROOT}/../krz-k2000`;
const ENGINE_BIN = join(ENGINE_ROOT, "engine/.build/release/VASTEngine");
const OUT_DIR = `${REPO_ROOT}/engine-rs/crates/vast-parity/fixtures/plans`;

const schema = JSON.parse(
  await readFile(`${REPO_ROOT}/assets/k2000-schema.json`, "utf8"),
);
const baseOpts = {
  catalog: schema.catalog,
  vastSchema: schema.vastSchema,
  effectSchema: schema.effectSchema,
  mode: "strict",
};

// Pick 1 clean, complete, real canonical patch per VAST algorithm 1..31 from the catalog
const byAlg = new Map();
for (const p of schema.catalog.patches) {
  const alg = p.algorithm;
  if (!alg || alg < 1 || alg > 31) continue;
  if (p.samples !== "complete") continue;
  const existing = byAlg.get(alg);
  // Prefer single-layer or smaller layer count for focused topology coverage
  if (!existing || (p.layers ?? 99) < (existing.layers ?? 99)) {
    byAlg.set(alg, p);
  }
}

const cases = [
  // 5 Reference Hobbes Scores (short 1-cycle renders with 0.35s tail to keep fixture disk lean & fast)
  {
    id: "ref_01_alg10_acid_bass",
    gate: "dry",
    cycles: 1,
    tailSeconds: 0.35,
    code: `setcpm(30)
k2fx({ mode: "master", bypassed: true })
note("c2 [c3 eb2] g2 bb1").prog("Poly6 Saw Bass 1")
  .alg(10).f1("SAW").f2("SQUARE").f3("LOPASS", { freq: saw.range(120, 3200) }).f4("+ AMP")
  .clip(0.7).level(-8).bus("B")`,
  },
  {
    id: "ref_02_twin_peaks_just_intonation",
    gate: "dry",
    cycles: 1,
    tailSeconds: 0.35,
    code: `setcpm(24)
k2fx({ mode: "master", bypassed: true })
chord("<Dm7 Gm7>").voicing().prog("Poly6 Saw Bass 1")
  .alg(1).f1("TWIN PEAKS BANDPASS", { freq: 900, src1: ["PolyPr", 54] })
  .intonation("ClassicJust", "<D G>").polypress(sine.slow(2)).attack(0.1).release(0.3)
  .level(-12)`,
  },
  {
    id: "ref_03_alg27_hardsync_fun",
    gate: "dry",
    cycles: 1,
    tailSeconds: 0.3,
    code: `setcpm(36)
k2fx({ mode: "master", bypassed: true })
note("c3 eb3 [g3 c4] bb3").prog("Poly6 Saw Bass 1")
  .alg(27).f1("SYNC M").f2("SYNC S", { src1: ["FUN1", 60] }).f3("LOPASS", { freq: 3400 }).f4("AMP")
  .lfo(1, { shape: "Sine", minRate: 80, maxRate: 80 }).fun(1, "a+b", "LFO1", "ModWheel")
  .mwheel(saw.slow(2)).clip(0.8).level(-12)`,
  },
  {
    id: "ref_04_five_bus_wet_groove",
    gate: "wet",
    cycles: 1,
    tailSeconds: 0.4,
    code: `setcpm(30)
k2bus({ b: true, c: true, d: true })
k2fx({ mode: "master", preset: 4, wet: 58 })
$room: note("c4 ~ eb4 ~").prog("Poly6 Saw Bass 1").bus("A").clip(0.2).level(-12)
$bass: note("c2 c2 g1 ~").prog("Poly6 Saw Bass 1").bus("B").level(-8)
$left: note("~ g3 ~ bb3").prog("Poly6 Saw Bass 1").bus("C").pan(-0.7).level(-14)
$right: note("~ ~ eb3 g3").prog("Poly6 Saw Bass 1").bus("D").pan(0.7).level(-14)`,
  },
  {
    id: "ref_05_altswitch_slicer",
    gate: "dry",
    cycles: 1,
    tailSeconds: 0.25,
    code: `setcpm(32)
k2fx({ mode: "master", bypassed: true })
note("c3*4").prog("10prg099.krz:0x90cc").alt("0 0.25 0.5 0.75").clip(0.4).bus("B").level(-6)`,
  },
  // Stateful modulation, stereo shadow jux, pitch bend, 7-segment AMPENV
  {
    id: "edge_01_jux_shadow_bend_ampenv",
    gate: "dry",
    cycles: 1,
    tailSeconds: 0.3,
    code: `setcpm(36)
k2fx({ mode: "master", bypassed: true })
note("c3 e3 g3").prog("Poly6 Saw Bass 1")
  .ampenv("0.01:100 0.08:80 0.12:70 | 0.25:40 | 0.1:0 0.05:0 0.01:0")
  .bend(sine.range(-0.5, 0.5))
  .jux(rev)
  .level(-10)`,
  },
  // DigiTech FX sweeps across distinct effect families (wet gate)
  {
    id: "fx_01_sweet_hall_wet_sweep",
    gate: "wet",
    cycles: 1,
    tailSeconds: 0.5,
    code: `setcpm(30)
k2fx({ mode: "master", preset: "Sweet Hall", wet: saw.range(10, 75) })
note("c3 ~ g3 ~").prog("Poly6 Saw Bass 1").clip(0.35).level(-10)`,
  },
];

// Add a representative DigiTech preset from distinct configurations (up to 6 diverse configs)
const seenFxConfigs = new Set([schema.catalog.factoryEffects.find((e) => e.id === 4)?.configurationId]);
let fxCount = 1;
for (const preset of schema.catalog.factoryEffects) {
  if (seenFxConfigs.has(preset.configurationId)) continue;
  seenFxConfigs.add(preset.configurationId);
  fxCount++;
  cases.push({
    id: `fx_${String(fxCount).padStart(2, "0")}_cfg${String(preset.configurationId).padStart(2, "0")}`,
    gate: "wet",
    cycles: 0.5,
    tailSeconds: 0.35,
    code: `setcpm(30)
k2fx({ mode: "master", preset: ${preset.id}, wet: 50 })
note("c3 eb3").prog("Poly6 Saw Bass 1").clip(0.4).level(-10)`,
  });
  if (fxCount >= 8) break;
}

// Add 1 dry render per VAST algorithm 1..31 using real canonical patches
for (let alg = 1; alg <= 31; alg++) {
  const patch = byAlg.get(alg);
  if (!patch) continue;
  cases.push({
    id: `alg_${String(alg).padStart(2, "0")}`,
    gate: "dry",
    cycles: 0.5,
    tailSeconds: 0.2,
    code: `setcpm(30)
k2fx({ mode: "master", bypassed: true })
note("c3 g3").prog(${JSON.stringify(patch.id)}).clip(0.6).level(-8)`,
  });
}

await mkdir(OUT_DIR, { recursive: true });
const index = [];

// Render in parallel batches of 8
async function runCase(tc) {
  const compiled = await compileHobbes(tc.code, {
    ...baseOpts,
    cycles: tc.cycles,
    tailSeconds: tc.tailSeconds,
  });
  if (!compiled.ok) {
    throw new Error(`Failed compiling ${tc.id}: ${compiled.errors.map((e) => e.message).join("; ")}`);
  }
  const caseDir = join(OUT_DIR, tc.id);
  await mkdir(caseDir, { recursive: true });
  const planPath = join(caseDir, "plan.json");
  const wavPath = join(caseDir, "expected.wav");
  const telPath = join(caseDir, "telemetry.json");
  await writeFile(planPath, JSON.stringify(compiled.vastPlan, null, 2));

  const { stdout } = await execFileAsync(
    ENGINE_BIN,
    ["--render-vast-plan", planPath, "--out", wavPath],
    { cwd: ENGINE_ROOT, timeout: 60000 },
  );
  const telemetry = JSON.parse(stdout);
  await writeFile(telPath, JSON.stringify(telemetry, null, 2));
  return {
    id: tc.id,
    gate: tc.gate,
    channels: compiled.vastPlan.channels.length,
    events: compiled.vastPlan.events.length,
    durationSec: telemetry.durationSec,
    rmsLeftDB: telemetry.rmsLeftDB,
    peakLeft: telemetry.peakLeft,
    nanCount: telemetry.nanCount,
  };
}

for (let i = 0; i < cases.length; i += 8) {
  const batch = cases.slice(i, i + 8);
  const results = await Promise.all(batch.map(runCase));
  index.push(...results);
}

await writeFile(join(OUT_DIR, "index.json"), JSON.stringify({ format: "tier-b-golden-v1", count: index.length, fixtures: index }, null, 2));
console.log(`Generated ${index.length} Tier B golden fixtures (algs covered: ${byAlg.size}/31)`);
console.log("Audible fixtures:", index.filter((r) => r.rmsLeftDB > -90).length, "/", index.length, "nanTotal:", index.reduce((a, r) => a + r.nanCount, 0));

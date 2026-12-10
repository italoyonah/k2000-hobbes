import test, { before, after } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHobbesServer } from "./server.mjs";

let srv, tempDir;

async function api(path, body) {
  const res = await fetch(
    srv.url + path,
    body !== undefined
      ? { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }
      : {},
  );
  return { status: res.status, data: await res.json() };
}

before(async () => {
  tempDir = await mkdtemp(join(tmpdir(), "hobbes-srv-test-"));
  srv = await createHobbesServer({
    port: 0,
    rendersDir: join(tempDir, "renders"),
    enableAudioPower: false,
  });
});

after(async () => {
  if (srv) await srv.close();
  if (tempDir) await rm(tempDir, { recursive: true, force: true });
});

test("discovery, health, catalog, reference, and structured 404/400 error handling", async () => {
  const root = await api("/api");
  assert.equal(root.status, 200);
  assert.equal(root.data.ok, true);
  assert.ok(Array.isArray(root.data.endpoints) && root.data.endpoints.includes("POST /api/hobbes/render"));

  const health = await api("/api/health");
  assert.equal(health.status, 200);
  assert.equal(health.data.ok, true);
  assert.match(health.data.engine, /Rust native/i);
  assert.ok(health.data.patches > 2000);
  assert.equal(health.data.algorithms, 31);
  assert.equal(health.data.fxConfigs, 27);

  const ref = await api("/api/hobbes/reference");
  assert.equal(ref.status, 200);
  assert.equal(ref.data.vastSchema.algorithms.length, 31);
  assert.equal(ref.data.effectSchema.configurations.length, 27);

  const missing = await api("/api/hobbes/does-not-exist");
  assert.equal(missing.status, 404);
  assert.equal(missing.data.ok, false);
  assert.equal(missing.data.error.code, "E_NOT_FOUND");

  const badJson = await fetch(srv.url + "/api/hobbes/validate", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: "{not-json",
  });
  assert.equal(badJson.status, 400);
  const badJsonBody = await badJson.json();
  assert.equal(badJsonBody.ok, false);
  assert.equal(badJsonBody.error.code, "E_INVALID_JSON");
});

test("strict Hobbes ALG 10 acid bass with upstream Strudel .ply(2) renders real non-silent K2000 WAV audio", async () => {
  const code = `
    setcpm(30)
    note("c2 [c3 eb2] g2 bb1")
      .ply(2)
      .prog("Poly6 Saw Bass 1")
      .alg(10).f1("SAW").f2("SQUARE").f3("LOPASS", { freq: saw.range(120, 3200) }).f4("+ AMP")
      .clip(0.7).level(-8).bus("B")
  `;
  const r = await api("/api/hobbes/render", { code, mode: "strict", cycles: 1, tailSeconds: 0.35 });
  assert.equal(r.status, 200, JSON.stringify(r.data));
  assert.equal(r.data.ok, true);
  assert.equal(r.data.telemetry.nanCount, 0);
  assert.equal(r.data.telemetry.clipCount, 0);
  assert.equal(r.data.health.ok, true);
  assert.ok(r.data.telemetry.rmsLeftDB > -50, `Expected audible RMS, got ${r.data.telemetry.rmsLeftDB}`);
  assert.ok(r.data.telemetry.peakLeft > 0.01);
  // Confirm WAV download works
  const wavRes = await fetch(srv.url + r.data.wavUrl);
  assert.equal(wavRes.status, 200);
  const wavBytes = new Uint8Array(await wavRes.arrayBuffer());
  assert.equal(String.fromCharCode(...wavBytes.slice(0, 4)), "RIFF");
});

test("strict Hobbes ALG 27 hard-sync FUN lead + fxv renders real K2000 audio", async () => {
  const code = `
    setcpm(36)
    note("c3 eb3 [g3 c4] bb3")
      .prog("Poly6 Saw Bass 1")
      .alg(27).f1("SYNC M").f2("SYNC S", { src1: ["FUN1", 60] }).f3("LOPASS", { freq: 3400 }).f4("AMP")
      .lfo(1, { shape: "Sine", minRate: 80, maxRate: 80 })
      .fun(1, "a+b", "LFO1", "ModWheel")
      .mwheel(saw.slow(2)).clip(0.8).level(-12)
      .hobbes().fxv("lightning", { color: "violet" })
  `;
  const val = await api("/api/hobbes/validate", { code, mode: "strict", cycles: 1 });
  assert.equal(val.status, 200);
  assert.equal(val.data.visualEventCount, 5);

  const r = await api("/api/hobbes/render", { code, mode: "strict", cycles: 1, tailSeconds: 0.3, saveWav: false });
  assert.equal(r.status, 200);
  assert.equal(r.data.telemetry.nanCount, 0);
  assert.ok(r.data.telemetry.rmsLeftDB > -55);
});

test("hybrid Strudel + Hobbes + Hydra score validates and renders K2000 lane while preserving Superdough lane", async () => {
  const code = `
    await initHydra({ detectAudio: true })
    osc(H("4 8 ~ 12"), 0.1, 0.8).kaleid(4).out()
    setcpm(30)
    $bass: note("c2 eb2 g2 bb1")
      .prog("Poly6 Saw Bass 1")
      .alg(10).f1("SAW").f3("LOPASS", { freq: saw.range(180, 2800) }).f4("+ AMP")
      .level(-8)
    $drums: s("bd sd hh*2").bank("RolandTR909").lpf(4000).room(0.3)
  `;
  const r = await api("/api/hobbes/render", { code, mode: "hybrid", cycles: 1, tailSeconds: 0.25, saveWav: false });
  assert.equal(r.status, 200, JSON.stringify(r.data));
  assert.equal(r.data.mode, "hybrid");
  assert.equal(r.data.channelMap.length, 1);
  assert.equal(r.data.channelMap[0].name, "$bass");
  assert.equal(r.data.strudelLanes.length, 1);
  assert.equal(r.data.strudelLanes[0].name, "$drums");
  assert.equal(r.data.telemetry.nanCount, 0);
  assert.ok(r.data.telemetry.rmsLeftDB > -55);
});

test("compat mode (.k2compat()) renders real K2000 audio with DigiTech FX wet mapping", async () => {
  const code = `
    setcpm(30)
    note("c3 eb3 g3").prog("Poly6 Saw Bass 1")
      .alg(10).f1("SAW").f3("LOPASS").f4("+ AMP")
      .lpf(1100).room(0.4).level(-10).k2compat()
  `;
  const r = await api("/api/hobbes/render", { code, mode: "strict", cycles: 1, tailSeconds: 0.3, saveWav: false });
  assert.equal(r.status, 200, JSON.stringify(r.data));
  assert.equal(r.data.telemetry.nanCount, 0);
  assert.ok(r.data.telemetry.rmsLeftDB > -55);
});

test("strict mode rejects WebAudio-only controls and Hydra calls with HTTP 422", async () => {
  const r1 = await api("/api/hobbes/validate", {
    code: `note("c3").prog("Poly6 Saw Bass 1").lpf(800)`,
    mode: "strict",
  });
  assert.equal(r1.status, 422);
  assert.match(r1.data.errors[0].message, /lpf/i);

  const r2 = await api("/api/hobbes/validate", {
    code: `await initHydra()\nosc(5).out()\nnote("c3").prog("Poly6 Saw Bass 1")`,
    mode: "strict",
  });
  assert.equal(r2.status, 422);
  assert.match(r2.data.errors[0].message, /Hydra/i);
});

test("live eval, hush, and bake-song work over the K2000 native bridge", async () => {
  const code = `setcpm(30)\nnote("c3 e3 g3").prog("Poly6 Saw Bass 1").level(-10)`;
  const ev = await api("/api/hobbes/eval", { code, mode: "strict" });
  assert.equal(ev.status, 200, JSON.stringify(ev.data));
  assert.equal(ev.data.ok, true);
  assert.equal(ev.data.playing, true);

  const hush = await api("/api/hobbes/hush", { releaseActive: true });
  assert.equal(hush.status, 200);
  assert.equal(hush.data.ok, true);

  const baked = await api("/api/hobbes/bake-song", { code, mode: "strict", title: "Hobbes Live Test" });
  assert.equal(baked.status, 200);
  assert.equal(baked.data.song.ppq, 384);
  assert.equal(baked.data.song.tracks.length, 1);
  assert.equal(baked.data.song.tracks[0].events.length, 6);
});

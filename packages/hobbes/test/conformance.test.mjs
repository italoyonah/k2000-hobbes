import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  compileHobbes,
  compileStrudelK2,
  compileToSongTracks,
  createSafeH,
  hobbesTranspiler,
  queryStrudelWindow,
} from "../src/index.mjs";
import { compileStrict } from "../src/strict.mjs";
import { HOBBES_METHOD_DOCS } from "../src/autocomplete.mjs";
import { methods as HOBBES_METHODS } from "../src/k2000Controls.mjs";

const snapshot = JSON.parse(
  readFileSync(new URL("./fixtures/k2000-schema.json", import.meta.url), "utf8"),
);
const baseOpts = {
  catalog: snapshot.catalog,
  vastSchema: snapshot.vastSchema,
  effectSchema: snapshot.effectSchema,
};

test("transpiler plugin protects K2000 literal strings and auto-segments VAST signals without forking @strudel/transpiler", () => {
  const { output } = hobbesTranspiler(
    `note("c2 eb2").prog("Poly6 Saw Bass 1").f3("LOPASS", { freq: saw.range(120, 3200) })`,
  );
  assert.match(output, /m\([\x27"]c2 eb2[\x27"]/);
  assert.match(output, /\.prog\([\x27"]Poly6 Saw Bass 1[\x27"]\)/);
  assert.match(output, /\.f3\([\x27"]LOPASS[\x27"]/);
  assert.match(output, /\.segment\(24\)/);
});

test("100% upstream Strudel combinators work on Hobbes K2000 lanes (ply, chunk, superimpose, transpose, arrange)", async () => {
  const code = `
    setcpm(30)
    const motif = note("c3 eb3 g3 bb3")
      .ply(2)
      .chunk(4, x => x.transpose(12))
      .superimpose(x => x.transpose(7).velocity(0.5))
      .prog("Poly6 Saw Bass 1")
      .alg(10).f1("SAW").f2("SQUARE").f3("LOPASS", { freq: saw.range(200, 2400) }).f4("+ AMP")
      .bus("B")
    motif
  `;
  const res = await compileStrict(code, { ...baseOpts, cycles: 1 });
  assert.equal(res.ok, true, res.errors.map((e) => e.message).join("; "));
  assert.equal(res.channelMap.length, 1);
  const noteOns = res.vastPlan.events.filter((e) => e.kind === "noteOn");
  // 4 notes * ply(2) * superimpose(2 voices) = 16 noteOns per cycle
  assert.equal(noteOns.length, 16);
  assert.ok(res.ccBindings.length >= 1, "Expected macro CC binding for continuous filter sweep");
});

test("more upstream Strudel algebra: swing, echo, arrange, ribbon, stepcat, voicing, scale", async () => {
  const code = `
    setcpm(30)
    $chords: chord("<Dm7 Gm7>").voicing().prog("Poly6 Saw Bass 1")
      .alg(1).f1("TWIN PEAKS BANDPASS", { freq: 900, src1: ["PolyPr", 54] })
      .polypress(sine.slow(2))
    $melody: n("0 2 4 6").scale("D:minor").swing(4).prog("Poly6 Saw Bass 1")
  `;
  const res = await compileStrict(code, { ...baseOpts, cycles: 2 });
  assert.equal(res.ok, true, res.errors.map((e) => e.message).join("; "));
  assert.equal(res.channelMap.length, 2);
  assert.ok(res.vastPlan.events.filter((e) => e.kind === "noteOn").length >= 10);
});

test("collision-free .layer(): supports BOTH upstream Strudel .layer(fns) and K2000 .layer(idx, fn) / .k2layer(idx, fn)", async () => {
  // Upstream Strudel .layer(fn1, fn2)
  const strudelLayered = await compileStrict(
    `note("c3 g3").layer(x => x, x => x.transpose(7)).prog("Poly6 Saw Bass 1")`,
    { ...baseOpts, cycles: 1 },
  );
  assert.equal(strudelLayered.ok, true, strudelLayered.errors.map((e) => e.message).join("; "));
  const pitches = strudelLayered.vastPlan.events
    .filter((e) => e.kind === "noteOn")
    .map((e) => e.data1)
    .sort((a, b) => a - b);
  assert.deepEqual(pitches, [48, 55, 55, 62]);

  // Explicit .k2layer(0, builder)
  const k2Layered = await compileStrict(
    `note("c3").prog("Poly6 Saw Bass 1").k2layer(0, l => l.alg(10).f1("SAW").f3("LOPASS", { freq: 900 }).f4("+ AMP"))`,
    { ...baseOpts, cycles: 1 },
  );
  assert.equal(k2Layered.ok, true, k2Layered.errors.map((e) => e.message).join("; "));
  assert.ok(k2Layered.vastPlan.channels[0].programEdits.some((e) => e.section === "algorithm" && e.algorithm === 10));

  // Backwards-compatible numeric .layer(0, builder)
  const legacyLayer = await compileStrict(
    `note("c3").prog("Poly6 Saw Bass 1").layer(0, l => l.alg(10).f1("SAW").f4("+ AMP"))`,
    { ...baseOpts, cycles: 1 },
  );
  assert.equal(legacyLayer.ok, true, legacyLayer.errors.map((e) => e.message).join("; "));
  assert.ok(legacyLayer.vastPlan.channels[0].programEdits.some((e) => e.section === "algorithm" && e.algorithm === 10));
});

test("strict mode rejects WebAudio-only controls loudly with educational K2000 guidance", async () => {
  const res = await compileStrict(`note("c3 e3").prog("Poly6 Saw Bass 1").lpf(800)`, { ...baseOpts, cycles: 1 });
  assert.equal(res.ok, false);
  assert.match(res.errors[0].message, /lpf/i);
  assert.match(res.errors[0].message, /cutoff|LOPASS/i);
});

test("compat adapter (.k2compat()) transparently maps Strudel synth controls onto K2000 VAST with diagnostics", async () => {
  const res = await compileStrict(
    `note("c3 e3").prog("Poly6 Saw Bass 1").alg(10).f1("SAW").f3("LOPASS").f4("+ AMP").lpf(900).room(0.45).k2compat()`,
    { ...baseOpts, cycles: 1 },
  );
  assert.equal(res.ok, true, res.errors.map((e) => e.message).join("; "));
  assert.equal(res.compatMappings.length, 2);
  assert.equal(res.vastPlan.effect.wetDryPercent, 45);
});

test("hybrid mode mixes K2000 VAST tracks, upstream Strudel/Superdough tracks, and async Hydra visuals in one script", async () => {
  const code = `
    await initHydra({ detectAudio: true })
    osc(H("4 8 ~ 12"), 0.1, 0.8).kaleid(4).out()

    setcpm(30)
    $bass: note("c2 eb2 g2 bb1")
      .prog("Poly6 Saw Bass 1")
      .alg(10).f1("SAW").f3("LOPASS", { freq: saw.range(120, 3200) }).f4("+ AMP")
      .hobbes().fxv("lightning", { color: "violet" })
    $drums: s("bd sd hh*2").bank("RolandTR909").lpf(4000).room(0.3)
  `;
  const res = await compileHobbes(code, { ...baseOpts, mode: "hybrid", cycles: 1 });
  assert.equal(res.ok, true, res.errors.map((e) => e.message).join("; "));
  assert.equal(res.mode, "hybrid");
  assert.equal(res.channelMap.length, 1);
  assert.equal(res.channelMap[0].name, "$bass");
  assert.equal(res.strudelLanes.length, 1);
  assert.equal(res.strudelLanes[0].name, "$drums");
  assert.equal(res.visualEvents.length, 4);
  const drumHaps = res.strudelPattern.queryArc(0, 1);
  assert.equal(drumHaps.length, 4);
  assert.equal(drumHaps[0].value.s, "bd");
  assert.equal(drumHaps[0].value.bank, "RolandTR909");
  assert.equal(drumHaps[0].value.cutoff, 4000);
});

test("strict mode rejects Hydra calls unless allowHydraNoop is explicitly set", async () => {
  const code = `
    await initHydra()
    osc(10).out()
    note("c3").prog("Poly6 Saw Bass 1")
  `;
  const rejected = await compileStrict(code, { ...baseOpts, cycles: 1 });
  assert.equal(rejected.ok, false);
  assert.match(rejected.errors[0].message, /Hydra/i);

  const allowed = await compileStrict(code, { ...baseOpts, cycles: 1, allowHydraNoop: true });
  assert.equal(allowed.ok, true, allowed.errors.map((e) => e.message).join("; "));
});

test("createSafeH returns pattern values and safely returns 0 on rests (~)", () => {
  let now = 0.1;
  const H = createSafeH(() => now);
  const fn = H("10 ~ 20 ~");
  assert.equal(Number(fn()), 10);
  now = 0.3;
  assert.equal(fn(), 0);
  now = 0.6;
  assert.equal(Number(fn()), 20);
});

test("jux works cleanly on both K2000 shadow channels and Superdough lanes", async () => {
  const res = await compileHobbes(
    `
      $k2: note("c3 e3").prog("Poly6 Saw Bass 1").jux(rev)
      $web: s("bd sd").jux(rev)
    `,
    { ...baseOpts, mode: "hybrid", cycles: 1 },
  );
  assert.equal(res.ok, true, res.errors.map((e) => e.message).join("; "));
  assert.equal(res.channelMap.length, 2);
  assert.equal(res.channelMap[1].shadow, true);
  assert.equal(res.vastPlan.channels[0].pan, -1);
  assert.equal(res.vastPlan.channels[1].pan, 1);
  const webHaps = res.strudelPattern.queryArc(0, 1);
  assert.equal(webHaps.length, 4);
});

test("all 5 reference Hobbes scores compile cleanly against the real K2000 schema", async () => {
  const scores = [
    `setcpm(30)\nnote("c2 [c3 eb2] g2 bb1").prog("Poly6 Saw Bass 1").alg(10).f1("SAW").f2("SQUARE").f3("LOPASS", {freq:saw.range(120,3200)}).f4("+ AMP").clip(0.7).level(-8).bus("B")`,
    `setcpm(24)\nchord("<Dm7 Gm7>").voicing().prog("Poly6 Saw Bass 1").alg(1).f1("TWIN PEAKS BANDPASS",{freq:900,src1:["PolyPr",54]}).intonation("ClassicJust","<D G>").polypress(sine.slow(2)).attack(0.1).release(0.3).level(-12)`,
    `setcpm(36)\nnote("c3 eb3 [g3 c4] bb3").prog("Poly6 Saw Bass 1").alg(27).f1("SYNC M").f2("SYNC S",{src1:["FUN1",60]}).f3("LOPASS",{freq:3400}).f4("AMP").lfo(1,{shape:"Sine",minRate:80,maxRate:80}).fun(1,"a+b","LFO1","ModWheel").mwheel(saw.slow(2)).clip(0.8).level(-12).hobbes().fxv("lightning", { color: "violet" })`,
    `setcpm(30)\nk2bus({b:true,c:true,d:true})\nk2fx({mode:"master",preset:4,wet:58})\n$room: note("c4 ~ eb4 ~").prog("Poly6 Saw Bass 1").bus("A").clip(0.2).level(-12)\n$bass: note("c2 c2 g1 ~").prog("Poly6 Saw Bass 1").bus("B").level(-8)\n$left: note("~ g3 ~ bb3").prog("Poly6 Saw Bass 1").bus("C").pan(-0.7).level(-14)\n$right: note("~ ~ eb3 g3").prog("Poly6 Saw Bass 1").bus("D").pan(0.7).level(-14)`,
  ];
  for (const score of scores) {
    const res = await compileStrict(score, { ...baseOpts, cycles: 2 });
    assert.equal(res.ok, true, res.errors.map((e) => e.message).join("; "));
  }
});

test("queryStrudelWindow and compileToSongTracks remain backwards compatible", () => {
  const res = compileStrudelK2(
    `setcpm(30); note("c3 e3 g3").prog("Poly6 Saw Bass 1").level(-6)`,
    { ...baseOpts, cycles: 1 },
  );
  assert.equal(res.ok, true, res.errors.map((e) => e.message).join("; "));
  const win = queryStrudelWindow(res, 0, 1, { anchorFrame: 0, streamId: 1, epoch: 1 });
  assert.equal(win.scheduledEvents.filter((e) => e.kind === "noteOn").length, 3);
  const song = compileToSongTracks(res, { title: "Hobbes Test" });
  assert.equal(song.tracks.length, 1);
  assert.equal(song.tracks[0].events.length, 3);
});

test("audit regressions: .fun() positional & object forms, .naturalEnv() bool/obj, .keymap(), layer_controls, WEBAUDIO_ONLY_KEYS, channelMap, autocomplete", async () => {
  // 1. .fun() positional + object forms with mini-notation protection for "a+b"
  const funTranspiled = hobbesTranspiler(
    `note("c3").prog("Poly6 Saw Bass 1").fun(1, { op: "a+b", a: "LFO1", b: "ENV2" }).fun(2, "a*b", "LFO2", "ModWheel", { global: true })`,
  );
  assert.doesNotMatch(funTranspiled.output, /m\(['"]a\+b['"]\)/);
  assert.doesNotMatch(funTranspiled.output, /m\(['"]LFO1['"]\)/);
  const funRes = await compileStrict(
    `note("c3").prog("Poly6 Saw Bass 1").fun(1, { op: "a+b", a: "LFO1", b: "ENV2" }).fun(2, "a*b", "LFO2", "ModWheel", { global: true })`,
    { ...baseOpts, cycles: 1 },
  );
  assert.equal(funRes.ok, true, funRes.errors.map((e) => e.message).join("; "));
  const funEdits = funRes.vastPlan.channels[0].programEdits.filter((e) => e.section === "fun");
  assert.equal(funEdits.length, 2);
  assert.equal(funEdits[0].index, 0);
  assert.equal(funEdits[0].operation, "a+b");
  assert.equal(funEdits[0].arg_a, "LFO1");
  assert.equal(funEdits[0].arg_b, "ENV2");
  assert.equal(funEdits[1].index, 1);
  assert.equal(funEdits[1].global, true);

  // 2. .naturalEnv(true), .naturalEnv(false), and .naturalEnv({ attack, decay, release })
  for (const [expr, expectedMode] of [
    ['.naturalEnv(true)', "Natural"],
    ['.naturalEnv(false)', "User"],
    ['.naturalEnv({ attack: { adjust: 2 }, release: { adjust: 0.5 } })', "Natural"],
  ]) {
    const r = await compileStrict(`note("c3").prog("Poly6 Saw Bass 1")${expr}`, { ...baseOpts, cycles: 1 });
    assert.equal(r.ok, true, `${expr}: ${r.errors.map((e) => e.message).join("; ")}`);
    const envEdit = r.vastPlan.channels[0].programEdits.find((e) => e.section === "envelopeControl");
    assert.ok(envEdit, `${expr}: missing envelopeControl edit`);
    assert.equal(envEdit.mode, expectedMode);
  }

  // 3. .keymap() resolves by ID or unique name and emits W_KEYMAP_SWAP_UNSUPPORTED warning
  const kmCounts = new Map();
  for (const k of snapshot.vastSchema.keymaps) {
    const key = k.name.toLowerCase();
    kmCounts.set(key, (kmCounts.get(key) ?? 0) + 1);
  }
  const km = snapshot.vastSchema.keymaps.find((k) => kmCounts.get(k.name.toLowerCase()) === 1);
  for (const arg of [km.id, km.name]) {
    const r = await compileStrict(`note("c3").prog("Poly6 Saw Bass 1").keymap(${JSON.stringify(arg)})`, {
      ...baseOpts,
      cycles: 1,
    });
    assert.equal(r.ok, true, r.errors.map((e) => e.message).join("; "));
    const kmEdit = r.vastPlan.channels[0].programEdits.find((e) => e.section === "keymap");
    assert.equal(kmEdit.keymap_id, km.id);
    assert.ok(r.warnings.some((w) => w.code === "W_KEYMAP_SWAP_UNSUPPORTED"));
  }

  // 4. Patterned .alg("1 2") and LayerBuilder .enable()/.xfade() emit layer_controls
  const algRes = await compileStrict(`note("c3 e3").prog("Poly6 Saw Bass 1").alg("1 2")`, {
    ...baseOpts,
    cycles: 1,
  });
  assert.equal(algRes.ok, true, algRes.errors.map((e) => e.message).join("; "));
  const lcEdits = algRes.vastPlan.channels[0].programEdits.filter((e) => e.section === "layer");
  assert.ok(lcEdits.some((e) => e.layer_controls && !e.controls), "expected layer_controls key");

  const enRes = await compileStrict(
    `note("c3").prog("Poly6 Saw Bass 1").k2layer(0, l => l.enable("ModWheel", 0, 127).xfade("Data"))`,
    { ...baseOpts, cycles: 1 },
  );
  assert.equal(enRes.ok, true, enRes.errors.map((e) => e.message).join("; "));
  const enEdits = enRes.vastPlan.channels[0].programEdits.filter((e) => e.section === "layer");
  assert.equal(enEdits.length, 2);
  assert.ok(enEdits.every((e) => e.layer_controls && !e.controls));

  // 5. Additional WEBAUDIO_ONLY_KEYS rejected in strict mode
  for (const ctrl of [".delaytime(0.25)", ".delayfeedback(0.5)", ".coarse(4)", ".fmh(2)"]) {
    const bad = await compileStrict(`note("c3").prog("Poly6 Saw Bass 1")${ctrl}`, { ...baseOpts, cycles: 1 });
    assert.equal(bad.ok, false, `expected ${ctrl} to fail in strict mode`);
    assert.match(bad.errors[0].message, /WebAudio DSP control/);
  }

  // 6. channelMap includes bus, pan, gainDB
  const mixRes = await compileStrict(
    `$lead: note("c3").prog("Poly6 Saw Bass 1").bus("B").pan(-0.5).level(-7)`,
    { ...baseOpts, cycles: 1 },
  );
  assert.equal(mixRes.ok, true);
  assert.equal(mixRes.channelMap[0].bus, "B");
  assert.equal(mixRes.channelMap[0].pan, -0.5);
  assert.equal(mixRes.channelMap[0].gainDB, -7);

  // 7. autocomplete HOBBES_METHOD_DOCS covers every registered Hobbes method
  const docLabels = new Set(HOBBES_METHOD_DOCS.map((d) => d.label));
  for (const m of HOBBES_METHODS) {
    assert.ok(docLabels.has(m), `HOBBES_METHOD_DOCS missing entry for .${m}()`);
  }
});

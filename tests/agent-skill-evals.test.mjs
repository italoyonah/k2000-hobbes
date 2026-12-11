import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { createHobbesRuntime } from "../index.mjs";

const REPO = resolve(new URL("..", import.meta.url).pathname);

function extractMarkdownLinks(md) {
  const links = [];
  const re = /\[[^\]]+\]\(([^)#]+)(?:#[^)]+)?\)/g;
  let m;
  while ((m = re.exec(md))) {
    const href = m[1].trim();
    if (!href.startsWith("http://") && !href.startsWith("https://")) {
      links.push(href);
    }
  }
  return links;
}

test("Agent skill, AGENTS.md, CLAUDE.md, plugin metadata, and docs:check meet all spec budgets", async () => {
  const skillPath = join(REPO, "skills/k2000-hobbes/SKILL.md");
  const skill = await readFile(skillPath, "utf8");
  const fm = skill.match(/^---\n([\s\S]*?)\n---\n/);
  assert.ok(fm, "SKILL.md must have YAML frontmatter");
  assert.match(fm[1], /^name:\s*k2000-hobbes$/m, "SKILL.md name must match directory name");
  const descMatch = fm[1].match(/^description:\s*(.+)$/m);
  assert.ok(descMatch && descMatch[1].length >= 60 && descMatch[1].length <= 1024);

  const lineCount = skill.split("\n").length;
  assert.ok(lineCount < 350, `SKILL.md too long (${lineCount} lines, target <350)`);

  // Every link in SKILL.md resolves and is 1-hop (references/*.md)
  const skillLinks = extractMarkdownLinks(skill);
  assert.ok(skillLinks.length >= 6, "SKILL.md should link all 6 references");
  for (const href of skillLinks) {
    const target = resolve(dirname(skillPath), href);
    assert.equal(existsSync(target), true, `Broken link in SKILL.md: ${href}`);
    assert.ok(href.startsWith("references/"), `Expected 1-hop reference link, got ${href}`);
  }

  // AGENTS.md <= 8 KB with markers, and CLAUDE.md imports @AGENTS.md
  const agents = await readFile(join(REPO, "AGENTS.md"), "utf8");
  assert.ok(Buffer.byteLength(agents, "utf8") <= 8192, "AGENTS.md exceeds 8 KB");
  assert.ok(agents.includes("<!-- BEGIN:HOBBES_COMPRESSED_INDEX -->"));
  assert.ok(agents.includes("<!-- END:HOBBES_COMPRESSED_INDEX -->"));
  assert.doesNotMatch(agents, /\|hobbes-methods:\{\}/, "AGENTS.md hobbes-methods index must not be empty");
  for (const docRel of [
    "AGENTS.md",
    "docs/hobbes-language.md",
    "docs/vast-reference.md",
    "skills/k2000-hobbes/SKILL.md",
    "skills/k2000-hobbes/references/modulators-and-envelopes.md",
    "skills/k2000-hobbes/references/digitech-fx-and-master.md",
    "skills/k2000-hobbes/references/dsp-functions-and-shorthands.md",
    "skills/k2000-hobbes/references/vast-algorithms.md",
  ]) {
    const content = await readFile(join(REPO, docRel), "utf8");
    assert.ok(!content.includes("[object Object]"), `${docRel} contains [object Object]`);
  }
  const claudeMd = (await readFile(join(REPO, "CLAUDE.md"), "utf8")).trim();
  assert.equal(claudeMd, "@AGENTS.md");

  // Plugin manifests
  const plugin = JSON.parse(await readFile(join(REPO, ".claude-plugin/plugin.json"), "utf8"));
  assert.equal(plugin.name, "k2000-hobbes");
  assert.deepEqual(plugin.skills, ["./skills/k2000-hobbes"]);
  const mkt = JSON.parse(await readFile(join(REPO, ".claude-plugin/marketplace.json"), "utf8"));
  assert.equal(mkt.plugins[0].name, "k2000-hobbes");

  // docs:check drift gate passes
  const check = spawnSync(process.execPath, [join(REPO, "scripts/build-agent-docs.mjs"), "--check"], {
    encoding: "utf8",
  });
  assert.equal(check.status, 0, check.stderr || check.stdout);

  // hobbes-check.mjs wrapper works
  const helper = spawnSync(
    process.execPath,
    [join(REPO, "skills/k2000-hobbes/scripts/hobbes-check.mjs"), "validate", "-"],
    {
      input: 'note("c3 e3 g3").prog("10prg099.krz:0x90c9")',
      encoding: "utf8",
    },
  );
  assert.equal(helper.status, 0, helper.stderr);
  assert.equal(JSON.parse(helper.stdout).ok, true);
});

test("14 deterministic Hobbes agent-skill scenarios validate and render cleanly via WASM", async () => {
  const runtime = await createHobbesRuntime();
  try {
    // 1. Positive render scenarios (must validate ok AND render non-silent, non-clipped, NaN-free)
    const positiveScores = [
      {
        name: "1-alg2-resonant-acid-bass",
        mode: "strict",
        code: `setcpm(130/4)
$acid: note("c2 c2 eb2 g2").prog("10prg099.krz:0x90d9")
  .alg(2).f1("2POLE LOWPASS", { freq: 500, res: 18 }).cutoff(sine.range(400, 2200)).level(-6)`,
      },
      {
        name: "2-alg1-4pole-sep",
        mode: "strict",
        code: `setcpm(120/4)
$sub: note("c2 g2").prog("10prg099.krz:0x90d9")
  .alg(1).f1("4POLE LOPASS W/SEP", { freq: 700, res: 12 }).sep(14).level(-6)`,
      },
      {
        name: "3-alg8-shaper-serial",
        mode: "strict",
        code: `setcpm(124/4)
$lead: note("c4 eb4 g4 bb4").prog("10prg099.krz:0x90d4")
  .alg(8).f1("SHAPER", { amount: 0.4 }).f3("LOPASS", { freq: 2400 }).level(-8)`,
      },
      {
        name: "4-k2layer-vs-strudel-layer",
        mode: "strict",
        code: `setcpm(120/4)
$multi: note("c3 eb3 g3").prog("10prg099.krz:0x90c9")
  .k2layer(1, l => l.cutoff(1200).res(12))
  .k2layer(2, l => l.cutoff(2400))
  .layer(x => x, x => x.add(note(12)).slow(2))
  .level(-8)`,
      },
      {
        name: "5-digitech-sweet-hall-fxcc",
        mode: "strict",
        code: `setcpm(118/4)
k2fx({ mode: "master", preset: "Sweet Hall", wet: 45 })
fxcc(91, sine.range(0.25, 0.7))
$keys: note("c3 e3 g3 b3").prog("10prg099.krz:0x90d2").level(-6)`,
      },
      {
        name: "6-just-intonation-and-bus-folddown",
        mode: "strict",
        code: `setcpm(110/4)
k2master({ intonation: "ClassicJust", tonic: "c" })
k2bus({ b: true })
$strings: note("<[c3,e3,g3] [f3,a3,c4]>").prog("10prg099.krz:0x90cc").bus("B").level(-8)`,
      },
      {
        name: "7-even-global-lfo2",
        mode: "strict",
        code: `setcpm(120/4)
$pad: note("c3 g3").prog("10prg099.krz:0x90c9")
  .lfo(2, { maxRate: 32, shape: "Sine", global: true }).level(-6)`,
      },
      {
        name: "8-compat-mode-strudel-port",
        mode: "compat",
        code: `setcpm(124/4)
$ported: note("c2 c2 eb2 g2").prog("10prg099.krz:0x90d9").lpf(900).lpq(12).room(0.35).level(-6)`,
      },
      {
        name: "9-skill-flagship-multitrack",
        mode: "strict",
        code: `setcpm(124/4)
k2fx({ mode: "master", preset: "Sweet Hall", wet: 42 })
k2master({ intonation: "ClassicJust", tonic: "c" })
$bass: note("c2 c2 eb2 g2")
  .prog("10prg099.krz:0x90d9")
  .alg(2)
  .f1("2POLE LOWPASS", { freq: 450, res: 16 })
  .cutoff(sine.range(350, 2200).slow(4))
  .bus("A")
  .level(-6)
$pad: note("<[c3,eb3,g3,bb3] [f3,ab3,c4,eb4]>")
  .prog("10prg099.krz:0x90c9")
  .bus("B")
  .level(-9)`,
      },
    ];

    for (const sc of positiveScores) {
      const r = await runtime.render(sc.code, {
        mode: sc.mode,
        cycles: 1,
        tailSeconds: 0.25,
        metricsOnly: true,
      });
      assert.equal(r.ok, true, `${sc.name}: render failed`);
      assert.equal(r.health.ok, true, `${sc.name}: unhealthy audio: ${r.health.issues.join("; ")}`);
      assert.equal(r.health.silent, false, `${sc.name}: audio silent`);
      assert.equal(r.health.clipped, false, `${sc.name}: audio clipped`);
      assert.equal(r.health.hasNan, false, `${sc.name}: audio NaN`);
    }

    // 10. Hybrid Hydra + null-safe H() compiles cleanly
    const hyb = await runtime.validate(
      `k2mode("hybrid")
await initHydra()
osc(8, 0.08, 1.2).kaleid(H("4 ~ 8 12")).out()
$p: note("c2 ~ eb2 g2").prog("10prg099.krz:0x90d9").level(-6)`,
      { mode: "hybrid", cycles: 1 },
    );
    assert.equal(hyb.ok, true, hyb.errors.map((e) => e.message).join("; "));

    // 11–14. Negative guardrails (must fail loudly with structured error codes!)
    const negativeCases = [
      {
        name: "11-strict-rejects-webaudio-lpf",
        code: 'note("c2 g2").prog("10prg099.krz:0x90d9").lpf(800)',
        mode: "strict",
        expectedCode: "E_WEBAUDIO_ONLY",
      },
      {
        name: "12-strict-rejects-hydra",
        code: 'await initHydra(); note("c3").prog("10prg099.krz:0x90c9")',
        mode: "strict",
        expectedCode: "E_HYDRA_STRICT",
      },
      {
        name: "13-ambiguous-bare-patch",
        code: 'note("c3").prog("Sweeper")',
        mode: "strict",
        expectedCode: "E_AMBIGUOUS_PATCH",
      },
      {
        name: "14-invalid-alg-slot-span",
        code: 'note("c2").prog("10prg099.krz:0x90d9").alg(2).f1("4POLE LOPASS W/SEP", { freq: 600 })',
        mode: "strict",
        expectedCode: "E_INVALID_SLOT",
      },
    ];

    for (const nc of negativeCases) {
      const v = await runtime.validate(nc.code, { mode: nc.mode, cycles: 1 });
      assert.equal(v.ok, false, `${nc.name}: expected validation failure`);
      assert.equal(v.errors[0].code, nc.expectedCode, `${nc.name}: got ${v.errors[0].code} (${v.errors[0].message})`);
    }
  } finally {
    await runtime.dispose();
  }
});

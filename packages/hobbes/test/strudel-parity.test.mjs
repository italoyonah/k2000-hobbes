import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as core from "@strudel/core";
import { mini } from "@strudel/mini";
import { compileHobbes, evaluateScoreAsync } from "../src/index.mjs";

const snapshot = JSON.parse(
  readFileSync(new URL("./fixtures/k2000-schema.json", import.meta.url), "utf8"),
);
const baseOpts = {
  catalog: snapshot.catalog,
  vastSchema: snapshot.vastSchema,
  effectSchema: snapshot.effectSchema,
};

function hapSummary(pattern, begin = 0, end = 2) {
  return pattern
    .queryArc(begin, end)
    .filter((h) => h.whole)
    .map((h) => ({
      b: Number(h.whole.begin),
      e: Number(h.whole.end),
      v: h.value,
    }))
    .sort((a, b) => a.b - b.b || a.e - b.e || JSON.stringify(a.v).localeCompare(JSON.stringify(b.v)));
}

test("1:1 hap timing and value parity against raw @strudel/core across rich Strudel algebra", async () => {
  const cases = [
    {
      name: "euclid + fast + rev",
      code: `note("c3").euclid(5, 8).fast(2).rev()`,
      expected: core.note(mini("c3")).euclid(5, 8).fast(2).rev(),
    },
    {
      name: "struct + scale + n",
      code: `n("0 1 2 3").struct("t ~ t t").scale("C:minor")`,
      expected: core.n(mini("0 1 2 3")).struct(mini("t ~ t t")).scale("C:minor"),
    },
    {
      name: "ply + iter + palindrome",
      code: `note("c3 e3 g3 b3").ply(2).iter(4).palindrome()`,
      expected: core.note(mini("c3 e3 g3 b3")).ply(2).iter(4).palindrome(),
    },
    {
      name: "arrange multi-cycle",
      code: `arrange([1, note("c3 e3")], [1, note("g3 b3")])`,
      expected: core.arrange([1, core.note(mini("c3 e3"))], [1, core.note(mini("g3 b3"))]),
    },
    {
      name: "off + transpose",
      code: `note("c3 g3").off(0.125, x => x.transpose(12))`,
      expected: core.note(mini("c3 g3")).off(0.125, (x) => x.transpose(12)),
    },
    {
      name: "ribbon + swing",
      code: `note("c3 d3 e3 f3").ribbon(0, 1).swing(4)`,
      expected: core.note(mini("c3 d3 e3 f3")).ribbon(0, 1).swing(4),
    },
  ];

  for (const tc of cases) {
    const state = await evaluateScoreAsync(tc.code, 4, { mode: "hybrid" });
    assert.deepEqual(
      hapSummary(state.rootPattern, 0, 2),
      hapSummary(tc.expected, 0, 2),
      `Mismatch on ${tc.name}`,
    );
  }
});

test("Strudel all(), each(), slider(), and arbitrary JS helpers work inside Hobbes scores", async () => {
  const code = `
    setcpm(30)
    const arp = (root) => note(root).superimpose(x => x.transpose(7))
    const cut = slider(1400, 120, 4000)
    $a: arp("c3 e3").prog("Poly6 Saw Bass 1").alg(10).f1("SAW").f3("LOPASS", { freq: cut }).f4("+ AMP")
    $b: arp("g2 b2").prog("Poly6 Saw Bass 1").bus("B")
    each(x => x.fast(2))
  `;
  const res = await compileHobbes(code, { ...baseOpts, mode: "strict", cycles: 1 });
  assert.equal(res.ok, true, res.errors.map((e) => e.message).join("; "));
  assert.equal(res.channelMap.length, 2);
  // Each track: 2 notes * superimpose(2) * fast(2) = 8 noteOns per track -> 16 total
  assert.equal(res.vastPlan.events.filter((e) => e.kind === "noteOn").length, 16);
});

test("All REPL starter recipes compile cleanly in their declared modes", async () => {
  const { RECIPES } = await import("../../../apps/repl/src/recipes.js");
  for (const recipe of RECIPES) {
    const res = await compileHobbes(recipe.code, {
      ...baseOpts,
      mode: recipe.mode,
      cycles: 2,
    });
    assert.equal(res.ok, true, `Recipe "${recipe.name}" failed: ${res.errors.map((e) => e.message).join("; ")}`);
  }
});

export const RECIPES = [
  {
    name: "Hybrid: K2000 Acid + Strudel Drums + Hydra",
    mode: "hybrid",
    code: `// Full Strudel + Hydra + Authentic K2000 VAST in one score!
// Press Ctrl+Enter (Cmd+Enter on macOS) to evaluate, Ctrl+. to hush.
await initHydra()

osc(H("4 8 12 6"), 0.08, 0.9)
  .kaleid(H("3 4 6 4"))
  .color(0.7, 0.3, 1.0)
  .rotate(0.15)
  .out()

setcpm(30)

$bass: note("c2 [c3 eb2] g2 bb1")
  .prog("Poly6 Saw Bass 1")
  .alg(10)
  .f1("SAW")
  .f2("SQUARE")
  .f3("LOPASS", { freq: saw.range(120, 3200) })
  .f4("+ AMP")
  .clip(0.7).level(-8).bus("B")

$drums: s("bd*2 [~ sd] hh*4 [sd ~]")
  .gain(0.75)
  .lpf(4200)
`,
  },
  {
    name: "Strict K2000: ALG 10 Hobbes Acid Bass",
    mode: "strict",
    code: `// Strict K2000 VAST mode — validates every ALG 1-31 slot & DigiTech param
setcpm(30)
note("c2 [c3 eb2] g2 bb1")
  .ply("<1 1 2 1>")
  .prog("Poly6 Saw Bass 1")
  .alg(10)
  .f1("SAW")
  .f2("SQUARE")
  .f3("LOPASS", { freq: saw.range(120, 3200) })
  .f4("+ AMP")
  .clip(0.7).level(-8).bus("B")
`,
  },
  {
    name: "Strict K2000: Twin Peaks Just-Intonation Pad",
    mode: "strict",
    code: `setcpm(24)
chord("<Dm7 Gm7>").voicing()
  .prog("Poly6 Saw Bass 1")
  .alg(1)
  .f1("TWIN PEAKS BANDPASS", { freq: 900, src1: ["PolyPr", 54] })
  .intonation("ClassicJust", "<D G>")
  .polypress(sine.slow(2))
  .attack(0.1).release(0.3)
  .level(-12)
`,
  },
  {
    name: "Strict K2000: ALG 27 Hard-Sync FUN Lead",
    mode: "strict",
    code: `setcpm(36)
note("c3 eb3 [g3 c4] bb3")
  .prog("Poly6 Saw Bass 1")
  .alg(27)
  .f1("SYNC M")
  .f2("SYNC S", { src1: ["FUN1", 60] })
  .f3("LOPASS", { freq: 3400 })
  .f4("AMP")
  .lfo(1, { shape: "Sine", minRate: 80, maxRate: 80 })
  .fun(1, "a+b", "LFO1", "ModWheel")
  .mwheel(saw.slow(2))
  .clip(0.8).level(-12)
  .hobbes().fxv("lightning", { color: "violet" })
`,
  },
  {
    name: "Pure Strudel + Hydra Drop-in (Zero K2000 Changes)",
    mode: "hybrid",
    code: `await initHydra()

shape(H("3 4 5 [6 7]*2"), 0.25, 0.1)
  .kaleid(5)
  .color(0.4, 0.8, 1.0)
  .out()

setcpm(32)
$: n("0 2 4 [6 7]").scale("A:minor").s("triangle").lpf(1800).room(0.4)
$: s("bd ~ sd ~, hh*8").gain(0.7)
`,
  },
];

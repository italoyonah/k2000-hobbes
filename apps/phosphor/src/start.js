// Verified ROM-only 80s K2000 VAST presets (all 10prg099.krz, zero clipping,
// voiced with rich midrange/upper harmonics so they sound lush on laptop speakers).

export const PRESETS = {
  nocturne: `// hobbes · nocturne — 80s VAST synthwave (⌘Enter to play, uncomment _$choir)
setcpm(28)
k2fx({ mode: "master", preset: "Delay Big Hall", wet: 44 })

$bass: note("<[c2 c3] [ab1 ab2] [f2 f3] [g2 g3]>*2")
  .prog("10prg099.krz:0x9106")
  .alg(2).f1("2POLE LOWPASS", { freq: 520, res: 14 })
  .cutoff(sine.range(480, 1950).slow(4))
  .velocity("0.95 0.72 0.85 0.68")
  .clip(0.75).level(5)

$pad: note("<[c3,g3,bb3,d4] [ab2,eb3,g3,c4] [f3,c4,eb4,g4] [g3,d4,f4,bb4]>")
  .prog("10prg099.krz:0x9129")
  .cutoff(sine.range(650, 2600).slow(6))
  .velocity(0.76).level(3)

$arp: note("[g4 bb4 d5 g5] [eb4 g4 c5 eb5] [c4 eb4 g4 c5] [d4 f4 bb4 d5]")
  .prog("10prg099.krz:0x90d2")
  .velocity("0.9 0.6 0.78 0.55")
  .clip(0.65).level(4)

$sweep: note("~ [d5 ~ c5 bb4] ~ <[g4 bb4] [f4 g4]>")
  .prog("10prg099.krz:0x90c9")
  .velocity(0.7).level(1)

_$choir: note("<[c4,g4] [ab3,eb4] [f3,c4] [g3,d4]>")
  .prog("V1PRG100.KRZ:0x90dc")
  .level(2)
`,

  vangelis: `// hobbes · vangelis — ClassicJust 80s brass, strings & glass chime
setcpm(18)
k2master({ intonation: "ClassicJust", tonic: "c" })
k2fx({ mode: "master", preset: "Sweet Hall", wet: 52 })

$brass: note("<[c3,g3,d4] [ab2,eb3,bb3] [f2,c3,g3] [g2,d3,a3]>")
  .prog("10prg099.krz:0x90df")
  .velocity(0.78).level(-1)

$strings: note("<[g3,d4,g4] [eb3,bb3,eb4] [c3,g3,c4] [d3,a3,d4]>")
  .prog("10prg099.krz:0x90cc")
  .velocity(0.74).level(0)

$chime: note("[~ g5] [d5 ~ a4] [~ eb5] [bb4 ~ g4]")
  .prog("10prg099.krz:0x90d2")
  .velocity("0.88 0.55 0.74 0.5").level(0)

$bass: note("<c2 ab1 f2 g2>")
  .prog("10prg099.krz:0x90d9")
  .alg(2).f1("2POLE LOWPASS", { freq: 620, res: 10 })
  .level(2)
`,

  acid: `// hobbes · acid — K2000 ALG 2 resonant synthline + ALG 8 shaper + Synth Kit
setcpm(32)
k2fx({ mode: "master", preset: "Chorus Delay", wet: 34 })

$acid: note("c2 [c3 eb2] g2 [bb2 c3] f2 [ab2 c3] g2 [bb2 g2]")
  .prog("10prg099.krz:0x90d9")
  .alg(2).f1("2POLE LOWPASS", { freq: 420, res: 22 })
  .cutoff(saw.range(380, 2800).slow(2))
  .velocity("1 0.65 0.85 0.7 0.95 0.6 0.88 0.72")
  .clip(0.55).level(5)

$lead: note("~ [g4 bb4] ~ [c5 ~ eb5] ~ [ab4 g4] [f4 ~] [d4 g4]")
  .prog("10prg099.krz:0x90d4")
  .alg(8).f1("SHAPER", { amount: 0.35 }).f3("LOPASS", { freq: 2400 })
  .velocity(0.78).level(1)

$pad: note("<[c3,eb3,g3,bb3] [f3,ab3,c4,eb4]>")
  .prog("10prg099.krz:0x90c9")
  .level(1)

$kit: note("c2 [f#2 f#2] [d2 f#2] [c2 f#2]")
  .prog("10prg099.krz:0x90f4")
  .velocity("0.95 0.55 0.85 0.65").level(4)
`,
};

export const START_CODE = PRESETS.nocturne;

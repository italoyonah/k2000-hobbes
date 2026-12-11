---
name: k2000-hobbes
description: Composes, edits, validates, and deterministically renders Kurzweil K2000 VAST synthesizer scores in Hobbes (the K2000-native Strudel 1.3 dialect) using the zero-Rust hobbes CLI and Node+WASM engine. Use when authoring or debugging K2000 VAST patches, algorithms (ALG 1-31), DSP blocks (F1-F4), LFO/ASR/FUN modulators, DigiTech global FX, multi-channel Hobbes scores, hybrid Strudel/Hydra sessions, or WAV/stem rendering.
---

# k2000-hobbes

Compose, validate, and render authentic Kurzweil K2000 VAST music in **Hobbes** (unforked Strudel 1.3 + K2000 VAST + DigiTech FX) through the zero-Rust-install Node + `vast_wasm.wasm` runtime.

## Core Mandate

Never guess K2000 patch IDs, VAST algorithm slot spans, DSP function names, or DigiTech FX parameter bounds from pre-training. Always query the live catalog/schema (`hobbes patches list`, `hobbes fx presets`, `hobbes schema get`, or `hobbes describe`) or read the targeted reference files below, then verify every score with `hobbes score validate` and `hobbes score render --fail-on-health`.

## 1. Mode Decision Table

| Goal | Mode | How to Activate |
| :--- | :--- | :--- |
| Authentic K2000 VAST score & offline WAV/stem rendering (default for CLI) | **`strict`** | Default in `hobbes score validate/render/play`, or `k2mode("strict")` |
| Mix K2000 VAST tracks with browser Strudel/Superdough or live Hydra `H()` visuals | **`hybrid`** | `k2mode("hybrid")` or `--mode hybrid` *(Superdough lanes are skipped in offline WASM)* |
| Port an existing vanilla Strudel script (`.lpf()`, `.lpq()`, `.room()`) onto K2000 | **`compat`** | `k2mode("compat")`, `--mode compat`, or per-lane `.k2compat()` |

## 2. Pre-Training Guardrails (Incorrect vs. Correct)

### Guardrail 1 — Never use WebAudio-only Strudel DSP controls on `strict` K2000 lanes
`lpf`, `lp`, `hpf`, `hp`, `bpf`, `bp`, `lpq`, `resonance`, `room`, `delay`, `delaytime`, `delayfeedback`, `crush`, `coarse`, `distort`, `vowel`, `fm`, `fmh`, `orbit`, `bank`, `phaser`, `phaserdepth` fail loudly (`E_WEBAUDIO_ONLY`) in `strict` mode.
```js
// INCORRECT (fails in strict mode):
note("c2 c2 eb2 g2").prog("10prg099.krz:0x90d9").lpf(800).lpq(6).room(0.4)

// CORRECT (authentic K2000 VAST filter + DigiTech global FX):
k2fx({ mode: "master", preset: "Sweet Hall", wet: 40 })
note("c2 c2 eb2 g2").prog("10prg099.krz:0x90d9")
  .alg(2).f1("2POLE LOWPASS", { freq: 800, res: 18 }).level(-6)
```

### Guardrail 2 — Use bank-qualified patch IDs, not ambiguous bare names
Multiple K2000 banks share names like `"Sweeper"` (raises `E_AMBIGUOUS_PATCH` with candidate IDs in `error.details.candidates`). Always discover exact IDs with `hobbes patches list --search <q> --rom-only --json --fields id,name,algorithm`.
```js
// INCORRECT (ambiguous across 4 banks):
note("c3 e3 g3").prog("Sweeper")

// CORRECT (exact ROM-backed offline patch ID):
note("c3 e3 g3").prog("10prg099.krz:0x90c9")
```

### Guardrail 3 — Match DSP function span to the active `.alg(1..31)` slot
Each ALG defines fixed slot spans (1-, 2-, or 3-block) for `F1..F4`. Check `hobbes schema get --alg <n> --json` or [references/vast-algorithms.md](references/vast-algorithms.md) before placing blocks.
```js
// INCORRECT (ALG 2 F1 is 2-block; 4POLE LOPASS W/SEP requires a 3-block slot):
note("c2 g2").prog("10prg099.krz:0x90d9").alg(2).f1("4POLE LOPASS W/SEP", { freq: 600 })

// CORRECT (ALG 1 F1 is a 3-block slot):
note("c2 g2").prog("10prg099.krz:0x90d9").alg(1).f1("4POLE LOPASS W/SEP", { freq: 600, res: 16 })
```

### Guardrail 4 — Use 0-based `.k2layer(idx, fn)` for K2000 layers, `.layer(fns)` for Strudel transforms
```js
// K2000 VAST layer 0..31 edit (0-based — first layer is 0):
note("c3 eb3 g3").prog("10prg099.krz:0x90c9")
  .k2layer(0, l => l.cutoff(1200).res(12))
  .k2layer(1, l => l.cutoff(2400))

// Upstream Strudel polyphonic pattern transform:
note("c3 eb3 g3").prog("10prg099.krz:0x90c9")
  .layer(x => x, x => x.add(note(12)).fast(2))
```

### Guardrail 5 — Respect K2000 hardware tempo, bus, modulator, and CC limits
- **Tempo:** Use `setcpm(124/4)` (Strudel cycles/min) or `setcps(124/60/4)` — `setbpm()` does not exist.
- **Bus routing & single DigiTech FX:** Bus `A` (`.bus("A")`) feeds the single shared DigiTech FX processor; buses `B`/`C`/`D` bypass FX completely and sum dry into the stereo Mix (unless detached via `k2bus({ b: "separate" })`).
- **Even-only `global: true` & `.fun()` forms:** Only `LFO2`, `ASR2`, `FUN2`, and `FUN4` allow `global: true` (auto-enables `common.globals`; odd modulators are per-voice only). `.fun()` accepts either `.fun(1..4, op, a, b, { global }?)` or `.fun(1..4, { op, a, b, global })`.
- **LFO rate words:** `minRate` / `maxRate` take K2000 hardware integer words `0..255` (e.g. `maxRate: 40`).
- **Reserved CCs:** `CC1` = `.mwheel()`, `CC6` = `.data()`, `CC16-31` = auto macros (max 16/ch), `CC24` = `.alt()`, `CC31` = patterned `.alg()`. Never manually bind `.cc(24, ...)` alongside `.alt()` or `.cc(31, ...)` alongside patterned `.alg()`.

## 3. Complete Verified Working Example

```js
setcpm(124/4)
k2fx({ mode: "master", preset: "Sweet Hall", wet: 42 })
k2master({ intonation: "ClassicJust", tonic: "c" })

$bass: note("c2 c2 eb2 g2")
  .prog("10prg099.krz:0x90d9")
  .alg(2)
  .f1("2POLE LOWPASS", { freq: 450, res: 16 })
  .cutoff(sine.range(350, 2200).slow(4))
  .bus("A")
  .level(-5)

$pad: note("<[c3,eb3,g3,bb3] [f3,ab3,c4,eb4]>")
  .prog("10prg099.krz:0x90c9")
  .bus("B")
  .level(-9)
```

## 4. Mandatory Closed-Loop Verification Workflow

Execute these steps in order for every musical composition or sound-design edit:

1. **Discover** authentic assets (zero guessing):
   ```bash
   hobbes patches list --search "pad" --rom-only --json --fields id,name,algorithm,layers
   hobbes patches get "10prg099.krz:0x90c9" --json
   hobbes fx presets --json --fields id,name,configurationName
   hobbes schema get --alg 2 --json
   ```
2. **Compose** the score using verified patch IDs, legal ALG/slot placements, and authentic K2000 controls.
3. **Validate** statically (<100 ms, no WASM boot; accepts a file, stdin `-`, or inline `-e '<code>'`):
   ```bash
   hobbes score validate score.js --mode strict --cycles 4 --json
   ```
   Fix every error (`ok: true`, `errors: []`). Inspect `warnings`, `summary.channelCount` (<=16), and `summary.eventCount > 0`.
4. **Render & Inspect Audio Health** (deterministic WASM render, 0-LSB identical to native `vast-host`; zero disk writes unless `-o` or `--stems` is passed):
   ```bash
   hobbes score render score.js --cycles 4 --fail-on-health --json --fields metrics,health,warnings
   ```
   *(Add `-o /tmp/preview.wav` to write a WAV file, or `--stems ./stems --bus-stems` to isolate channels/buses.)*
   - **Pass checklist:**
     - `health.ok === true`
     - `health.silent === false` (RMS well above `-90 dBFS`, typically `-24` to `-10 dBFS`)
     - `health.clipped === false` (`clipCount === 0`, peak `< 0.999`, `headroomDB > 0.1`)
     - `health.hasNan === false`
   - If silent, clipped, or unbalanced, adjust `.level()`, `.cutoff()`, `.alg()`, or `.prog()` and re-run steps 3–4.
5. **Audition or Share** (optional when requested by the user):
   - Local speakers: `hobbes score play score.js` (or `--loop --watch`)
   - Shareable browser link: `hobbes repl score.js --url-only`

*(Alternatively use `node skills/k2000-hobbes/scripts/hobbes-check.mjs` or inspect all CLI flags via `hobbes describe`.)*

## 5. Reference Map (Read On Demand)

- [references/vast-algorithms.md](references/vast-algorithms.md) — Read when choosing `.alg(1..31)` or debugging `E_INVALID_SLOT` block-span errors.
- [references/dsp-functions-and-shorthands.md](references/dsp-functions-and-shorthands.md) — Read when configuring `.f1()-.f4()`, `.pitch()`, or `.cutoff()/.res()/.sep()/.shape()/.wrap()/.pwm()`.
- [references/modulators-and-envelopes.md](references/modulators-and-envelopes.md) — Read when wiring `.lfo()`, `.asr()`, `.fun()`, `.ampenv()/.env2()/.env3()`, control sources, or CCs.
- [references/digitech-fx-and-master.md](references/digitech-fx-and-master.md) — Read when configuring `k2fx()`, `.wet()`, `fxcc()`, `k2master()`, `k2bus()`, or `.intonation()`.
- [references/patch-catalog-and-search.md](references/patch-catalog-and-search.md) — Read when picking from the 2,377 K2000 patches (includes verified offline-ready ROM/synth starter palette + search commands).
- [references/strudel-hybrid-and-hydra.md](references/strudel-hybrid-and-hydra.md) — Read when mixing K2000 + Superdough (`hybrid`), porting Strudel scripts (`.k2compat()`), using `.k2layer()` vs `.layer()`, Hydra `H()`, or `.fxv()` cues.

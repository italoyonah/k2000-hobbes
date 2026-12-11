# Hobbes Language Guide

**Hobbes** is a Kurzweil K2000 VAST-native dialect built on unforked upstream Strudel 1.3 (`@strudel/core`, `@strudel/mini`, `@strudel/tonal`, `@strudel/transpiler`) with optional `@strudel/hydra` interop.

## 1. Execution Modes (`strict`, `hybrid`, `compat`)

Choose the mode explicitly via `k2mode("strict" | "hybrid" | "compat")` inside a score or via `--mode` on the `hobbes` CLI (CLI defaults to `strict` so offline renders never silently drop tracks to browser Superdough).

| Mode | K2000 VAST Lanes | Browser Superdough Lanes | WebAudio-only DSP (`lpf`, `room`, `crush`, ...) | Hydra `initHydra()` / `H()` |
| :--- | :--- | :--- | :--- | :--- |
| **`strict`** (CLI default) | All lanes compile to K2000 VAST | Not allowed | Hard error (`E_WEBAUDIO_ONLY`) with K2000 replacement hint | Rejected (`E_HYDRA_STRICT`) unless `allowHydraNoop` |
| **`hybrid`** (REPL default) | Lanes with `.prog()` or any Hobbes method | Plain Strudel lanes (`s("bd sd")`) run in browser Superdough; skipped in offline WASM (`W_HYBRID_STRUDEL_LANES_SKIPPED`) | Allowed on Superdough lanes; rejected on K2000 lanes unless `.k2compat()` | Full live Hydra + null-safe `H()` |
| **`compat`** (or per-lane `.k2compat()`) | All lanes compile to K2000 VAST | Mapped onto K2000 | Maps static numeric `.lpf()/.lp()` -> `.cutoff()`, `.lpq()/.resonance()` -> `.res()`, `.room()` -> `k2fx({ wet })` with warnings (other/patterned WebAudio controls are ignored) | Allowed |

## 2. Tempo, Multi-Track Syntax & Routing

Hobbes supports standard Strudel tempo globals and labeled tracks (`$name:`):

- **Tempo & Scope Globals:** `setcpm(124/4)` / `setCpm(124/4)` (cycles per minute, e.g., 124 BPM at 4 beats/cycle) or `setcps(124/60/4)` / `setCps(124/60/4)`. Interactive UI helpers `slider(val, min, max, step)` and `sliderWithID(id, val, min, max, step)` are also available in score scope.
- **Tracks:** Declare up to **16 channels** using `$track:` labels or `stack(...)`:
  ```js
  setcpm(124/4)
  k2fx({ mode: "master", preset: "Sweet Hall", wet: 40 })

  $bass: note("c2 c2 eb2 g2")
    .prog("10prg099.krz:0x90d9")
    .bus("A")
    .level(-6)

  $pad: note("<[c3,eb3,g3] [f3,ab3,c4]>")
    .prog("10prg099.krz:0x90c9")
    .bus("B")
    .level(-9)
  ```
- **Patch selection:** Always prefer bank-qualified IDs from `hobbes patches list --search <q> --json` (e.g. `"10prg099.krz:0x90c9"`). Bare names like `"Sweeper"` fail with `E_AMBIGUOUS_PATCH` (including matching `candidates` in `error.details.candidates`).
- **Channel mix & routing:** `.ch(1..16)`, `.bus("A" | "B" | "C" | "D" | "program")`, `.pan(-1..1)` (static number), `.level(-48..24)` dB (static number; `<= 0` dB when baking a K2000 `.krz` Song via `--song-out`), `.muteLayers([1, 2])` (0-based layer indices `0..31`), and `.hobbes()` (explicitly marks a lane for K2000 routing in `hybrid` mode).
- **Single DigiTech FX vs. dry buses:** Bus `A` feeds the single shared DigiTech FX processor. Buses `B`, `C`, and `D` bypass DigiTech FX completely and sum dry into the stereo Mix by default (configurable via `k2bus({ b, c, d })`). `.bus("program")` (default) preserves each patch's per-layer output pair assignment.
- **Stereo shadow channels:** `.jux(fn)` works cleanly on K2000 lanes by allocating a paired stereo shadow channel from the top of the 16-channel bank.

## 3. Authentic K2000 VAST Synthesis Controls

Every K2000 voice flows through `Pitch -> F1 -> F2 -> F3 -> F4 (Amp)` according to **Algorithm 1–31** (`.alg(1..31)`):

- **Auto-literal strings:** The Hobbes transpiler plugin automatically protects K2000 literal strings inside `.prog()`, `.bus()`, `.f1()-.f4()`, `.ampenv()`, `.env2()`, `.env3()`, `.keymap()`, `.playMode()`, `.intonation()`, `.enable()`, `.xfade()`, `.fxv()`, `.k2mode()`, and `.fun()` (both positional and `{ op, a, b }` forms) so strings like `"2POLE LOWPASS"`, `"a+b"`, or `"10prg099.krz:0x90c9"` are never parsed as Strudel mini-notation.
- **Auto-segmented signals:** Continuous Strudel signals (`sine`, `saw`, `tri`, `rand`, `perlin`) passed into VAST controls automatically segment at 24 steps/cycle (`segment(24)`) into smooth MIDI CC16–31 automation.
- **DSP block placement:** `.f1(fnName, params)`, `.f2(...)`, `.f3(...)`, `.f4(...)`, `.pitch(params)`. Slot spans depend on the active `.alg(1..31)` — query `hobbes schema get --alg <n> --json` before placing blocks!
- **Shorthand helpers:**
  - `.cutoff(hzOrPattern)` — Frequency on a compatible filter block (e.g. ALG 2 F1 `2POLE LOWPASS` or ALG 1 F1 `4POLE LOPASS W/SEP`)
  - `.res(dBOrPattern)` — Resonance on a compatible resonant filter block
  - `.sep(val)` — Separation on `4POLE LOPASS W/SEP` (ALG 1 F1)
  - `.shape(val)` — Amount on `SHAPER` (ALG 8 F1)
  - `.wrap(val)` — Amount on `WRAP` (ALG 8 F1)
  - `.pwm(val)` — Pulse width on `PWM` (ALG 8 F1)
  - `.playMode("normal" | "reverse" | "bidirect" | "noise")`, `.timbreShift(-128..127)`, `.common({ monophonic, legato, portamento, globals, ... })`
- **Multi-layer editing:** Use **0-based** `.k2layer(index, l => l.alg(...).f1(...))` (`0..31`, first layer is `0`, alias `.vlayer()`). Reserve `.layer(fn1, fn2)` for upstream Strudel pattern transformations. Inside a layer callback, `LayerBuilder` also supports `.add()`, `.dup()`, `.del()`, `.keyRange(lo, hi)`, `.velRange(lo, hi)`, `.transpose(semi)`, `.output("A"|"B"|"C"|"D")`, `.enable(src, min, max)`, and `.xfade(src)`.

## 4. Modulators, Envelopes & Reserved CCs

- **Envelopes:**
  - `.ampenv(spec)` / `.env2(spec)` / `.env3(spec)` — Pass either a pipe-separated string `"0.01:1 | 0.2:0.8 | 0:0.8 | 0.4:0.5 | 0.3:0 | 0:0 | 0:0"` (`timeSec:level` for `A1..A3, D, R1..R3`) or `{ segments: [[timeSec, level], ...], bipolar?, loopType?, numLoops? }`.
  - `.naturalEnv(true | false | { attack?, decay?, release? })` — Switch AMPENV between Sample Natural Envelope (`true` or rate-adjustment object) and User Envelope (`false`).
  - Quick ADSR helpers: `.attack(s)`, `.decay(s)`, `.sustain(0..1)`, `.release(s)`.
- **LFO / ASR / FUN:**
  - `.lfo(1|2, { minRate, maxRate, rateCtrl, shape, phase, global })` (`minRate`/`maxRate` are hardware integers `0..255`; see `modulators-and-envelopes.md`)
  - `.asr(1|2, { trigger, mode, delay, attack, release, global })`
  - `.fun(1..4, op, a, b, { global }?)` or `.fun(1..4, { op, a, b, global })` — both positional and object forms are supported (e.g. `.fun(1, "a+b", "LFO1", "ENV2")` or `.fun(1, { op: "a+b", a: "LFO1", b: "ENV2" })`).
  - **Even-only global rule:** Only `LFO2`, `ASR2`, `FUN2`, and `FUN4` support `global: true` (K2000 hardware invariant). Editing a global modulator automatically enables `common.globals` unless overridden by `.common({ globals: false })`.
- **MIDI & Performance Controls:** `.mwheel(v)` (`CC 1`), `.data(v)` (`CC 6`), `.bend(-1..1)` (pitch bend), `.polypress(0..1)` (polyphonic aftertouch), `.cc(ccNum, 0..1)` (arbitrary MIDI CC), `.alt(0|1)` (`CC 24`).
- **Hardware CC reservations:**
  - `CC 1`: `.mwheel(v)` (ModWheel)
  - `CC 6`: `.data(v)` (Data Entry)
  - `CC 16–31`: Auto-allocated per-channel macro modulation slots (max 16/channel)
  - `CC 24`: Reserved by `.alt()` (Alternate sample start) — do not bind manually when using `.alt()`
  - `CC 31`: Reserved by patterned `.alg("1 2")` — do not bind manually when patterning `.alg()`

## 5. DigiTech Global FX, Master & Intonation

- **Global FX:** `k2fx({ mode: "master" | "program" | "setup" | "auto", preset: "Sweet Hall", config: "Ultimate Reverb", wet: 45, bypassed: false, params: { ... }, mod: { ... } })`
- **FX automation:** `.wet(pattern)` or `fxcc(ccNum, pattern)` (both global `fxcc()` and per-lane `.fxcc()` apply when the active FX mode resolves to `"master"`; check allowed `realtimeControllers` via `hobbes fx get <preset> --json`).
- **Master & Bus Routing:**
  - `k2master({ tuningCents, transpose, intonation, tonic, keySwitch, velocityMap, pressureMap })`
  - `k2bus({ b: "mix" | "separate", c: "mix" | "separate", d: "mix" | "separate" })` — controls whether dry Bus B/C/D pairs fold down into the stereo Mix output or remain isolated on separate pairs.
  - Intonation is shared at master level across the workstation.

## 6. Closed-Loop CLI Verification Workflow

```bash
# 1. Discover verified assets
hobbes patches list --search "bass" --rom-only --json --fields id,name,algorithm
hobbes fx presets --json --fields id,name,configurationName
hobbes schema get --alg 2 --json

# 2. Validate statically (<100 ms; accepts file, stdin '-', or -e '<code>')
hobbes score validate score.js --mode strict --cycles 4 --json

# 3. Render deterministically via WASM & inspect audio health (zero disk writes without -o)
hobbes score render score.js --cycles 4 --fail-on-health --json --fields metrics,health,warnings
hobbes score render score.js -o score.wav --cycles 4 --json --fields outPath,metrics,health

# 4. Audition locally or generate a shareable Phosphor/REPL link
hobbes score play score.js
hobbes repl score.js --url-only
```
# Testing Plan: Plain Strudel, Strudel + Hobbes (+ Hydra), and Strict Hobbes

This document defines the automated verification matrix for `k2000-hobbes` across four tracks so that:
1. **Plain Strudel (+ Hydra)** scores drop in with 100% upstream conformance.
2. **Strudel + Hobbes (+ Hydra)** hybrid scores mix K2000 VAST, Superdough WebAudio, and Hydra cleanly in one file.
3. **Strict Hobbes** guarantees authentic Kurzweil K2000 VAST / DigiTech hardware accuracy and real audio quality.
4. **Rust `engine-rs/`** maintains bit-exact parity against the reference Swift `VASTEngine` on native and browser WASM.

---

## Quick Run Commands

```bash
cd .

npm run test:strudel-upstream   # Track 1: 494 official upstream Strudel tests with @krz/hobbes loaded
npm run test:hobbes             # Track 1+2+3: @krz/hobbes unit, 1:1 parity, Hydra, and recipe tests
npm run test:server             # Track 2+3: K2000 native bridge + real WAV audio rendering & telemetry
npm run test:browser            # Track 1+2+3: Headless Chromium E2E (StrudelMirror + Hydra WebGL + K2000)
npm run test:all                # Runs all four JS/Browser/K2000 tracks end-to-end

# Track 4: Rust engine workspace (native + browser WASM)
cd engine-rs && cargo test --workspace && cargo check --target wasm32-unknown-unknown -p vast-wasm
```

---

## Track 1: Plain Strudel (+ Hydra) Conformance

**Goal:** Prove that loading `@krz/hobbes` (`Pattern.prototype` extensions + `@strudel/transpiler` plugin) causes **zero** regressions in standard Strudel or Hydra.

| Layer | What Is Verified | Automated Suite |
| :--- | :--- | :--- |
| **Upstream Strudel Core, Pattern, Mini, Tonal, Transpiler** | All 13 official upstream Strudel Vitest suites (**494 tests**: `pattern.test.mjs`, `controls.test.mjs`, `mini.test.mjs`, `util.test.mjs`, `signal.test.mjs`, `tonal.test.mjs`, `tonleiter.test.mjs`, `transpiler.test.mjs`, `euclid.test.js`, `drawLine.test.mjs`, `solmization.test.js`, `value.test.mjs`, `fraction.test.mjs`) executed with `registerHobbesControls()` and `registerHobbesTranspilerPlugin()` active before test load. | `npm run test:strudel-upstream` |
| **1:1 Hap Timing & Value Parity** | Direct `queryArc(0, 2)` comparison between raw `@strudel/core` and `@krz/hobbes` evaluator across `euclid`, `struct`, `scale`, `ply`, `iter`, `palindrome`, `arrange`, `off`, `transpose`, `ribbon`, `swing`, `all()`, `each()`, `slider()`, and arbitrary JS helpers. | `packages/hobbes/test/strudel-parity.test.mjs` |
| **Collision Safety** | Upstream `.layer(fn1, fn2)` (stacked pattern transforms) and `.jux(rev)` produce identical haps to upstream Strudel when not targeting K2000. | `packages/hobbes/test/conformance.test.mjs` |
| **Hydra Drop-In** | `await initHydra()`, `osc(...)`, `shape(H("3 4 5 [6 7]*2"), 0.25, 0.1).kaleid(5).out()`, null-safe `H()` on rests (`~`), and real WebGL `#hydra-canvas` creation inside the browser REPL. | `packages/hobbes/test/conformance.test.mjs`, `apps/phosphor/test-browser.mjs` |
| **Browser REPL UX** | `StrudelMirror` mounts with CodeMirror syntax highlighting, evaluates pure Strudel + Hydra scores (`HYBRID · K2:0 · WEB:2`), and stops cleanly on `HUSH` with zero page errors. | `apps/phosphor/test-browser.mjs` |

---

## Track 2: Hybrid Strudel + Hobbes (+ Hydra) Mix-and-Match

**Goal:** Prove that users can freely combine authentic K2000 VAST tracks, standard Strudel/Superdough tracks, and Hydra visuals in the same score — or opt into `.k2compat()`.

| Layer | What Is Verified | Automated Suite |
| :--- | :--- | :--- |
| **Automatic Lane Partitioning** | In `hybrid` mode, lanes with K2000 markers (`.prog()`, `.hobbes()`, `.k2()`, `.alg()`, `.f1()`..`.f4()`, `.bus()`, `.ch()`, `.k2layer()`, etc.) compile into `vastPlan` + `tier2Ops`, while pure Strudel lanes (`s("bd sd").bank("RolandTR909").lpf(4000)`) compile into `strudelPattern` for `@strudel/webaudio`. | `packages/hobbes/test/conformance.test.mjs`, `server/server.test.mjs` |
| **Shared Combinators & Collisions** | Upstream Strudel combinators (`ply`, `chunk`, `superimpose`, `swing`, `voicing`, `scale`, `layer(fns)`, `jux(rev)`) work seamlessly on K2000 lanes without dropping `.prog(...)` or VAST edits. | `packages/hobbes/test/conformance.test.mjs` |
| **Real Audio + Superdough Coexistence** | Hybrid score containing `$bass` (K2000 ALG 10 acid bass), `$drums` (Superdough 909), and `await initHydra(); osc(H(...)).out()` renders real non-silent K2000 audio via `VASTEngine` while preserving `$drums` and initializing Hydra in Chromium. | `server/server.test.mjs`, `apps/phosphor/test-browser.mjs` |
| **Explicit Compat Adapter (`.k2compat()`)** | Transparently maps `.lpf()` → `.cutoff()`, `.lpq()` → `.res()`, and `.room()` → `k2fx({ wet })`, emits `compatMappings` + warnings, and renders real K2000 audio with DigiTech wet mix. | `packages/hobbes/test/conformance.test.mjs`, `server/server.test.mjs` |

---

## Track 3: Strict Hobbes (Authentic K2000 VAST & DigiTech)

**Goal:** Guarantee that `strict` mode enforces real Kurzweil K2000 hardware semantics (31 algorithms, legal slot spans, 66 DSP blocks, 256 control sources, 27 DigiTech FX configs) and produces clean, verified K2000 audio.

| Layer | What Is Verified | Automated Suite |
| :--- | :--- | :--- |
| **Real K2000 Schema Validation** | All tests run against the full exported K2000 schema (`2,377` patches, `31` algorithms, `66` DSP functions, `256` control sources, `27` DigiTech FX configs). | `packages/hobbes/test/conformance.test.mjs` |
| **Strict Error Enforcement** | WebAudio-only controls (`.lpf()`, `.room()`, `.bank()`, etc.) and un-flagged Hydra calls fail loudly with HTTP 422 + educational K2000 manual guidance (and show in browser `#diagnostics`). Illegal ALG slot assignments (e.g., `AMP` in ALG 10 F4 instead of `+ AMP`) fail loudly. | `packages/hobbes/test/conformance.test.mjs`, `server/server.test.mjs`, `apps/phosphor/test-browser.mjs` |
| **Reference Scores & Real WAV Telemetry** | Reference Hobbes scores (ALG 10 Acid Bass + continuous auto-CC filter sweep, Twin Peaks Just-Intonation Pad, ALG 27 Hard-Sync FUN Lead + `fxv`, Five-Bus Wet/Dry Groove) compile and render real WAVs through `VASTEngine --render-vast-plan`, asserting `nanCount === 0`, `clipCount === 0`, valid `RIFF` WAV output, and audible RMS (`> -55 dB`). | `server/server.test.mjs` |
| **Live Scheduling, `fxv`, & Song Bake** | `POST /api/hobbes/eval`, `POST /api/hobbes/hush`, `queryStrudelWindow`, `visualEvents` (`fxv`), and `POST /api/hobbes/bake-song` (384 PPQ K2000 Song tracks) verified end-to-end against `NativeInstrument`. | `packages/hobbes/test/conformance.test.mjs`, `server/server.test.mjs` |

---

## Track 4: Rust Engine Differential Parity (`engine-rs/`) — Next Phase

As each DSP subsystem is ported from Swift `VASTEngine` into `engine-rs/crates/vast-core` and `krz-format`:
1. **Golden Vector Oracle:** Export deterministic input/output fixtures + SHA-256 PCM hashes from the 44.8k-line Swift `VASTEngineTests` suite into `engine-rs/crates/vast-parity`.
2. **Per-Block Parity:** Verify `HobbesFixedPoint`, oscillators, sample playback, filters (`4POLE LOPASS W/SEP`, `TWIN PEAKS`, `LOPASS`), shapers/dist/wrap/PWM, envelopes (`Envelope`, `NaturalEnvelope`), LFOs/ASRs/FUNs, all 31 algorithms, and all 27 DigiTech configs match Swift bit-for-bit (or within strict float tolerance where applicable).
3. **Host Swap Gate:** Point `server/server.mjs` at `vast-host` (Rust) and assert **7/7 `server.test.mjs`** and **7/7 `test-browser.mjs`** pass identically on both macOS and Linux.
4. **WASM AudioWorklet Gate:** Load `vast-wasm` + `k2000_pcm.bin` + on-demand `.krz` banks in headless Chromium (`apps/phosphor/test-browser.mjs`) with **no native server running** and assert non-silent K2000 AudioWorklet output + Hydra + Superdough coexistence.

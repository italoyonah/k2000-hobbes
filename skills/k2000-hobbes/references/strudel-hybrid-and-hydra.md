# Strudel Hybrid Mode, `.k2compat()`, `.k2layer()`, and Hydra `H()`

Hobbes runs directly on unforked upstream `@strudel/core`, `@strudel/mini`, `@strudel/tonal`, `@strudel/transpiler`, and `@strudel/hydra`.

## 1. Mixing K2000 VAST + Browser Superdough (`hybrid` mode)

In `hybrid` mode:
- Any lane that calls `.prog()` or any Hobbes-exclusive control (`.alg()`, `.f1()-.f4()`, `.cutoff()`, `.res()`, `.k2layer()`, `.bus()`, `.lfo()`, `.asr()`, `.fun()`, `.ampenv()`, `.k2()`) routes to the **K2000 VAST engine**.
- Plain Strudel lanes (`s("bd sd hh*4")`, `note("c4").s("sawtooth").lpf(1200)`) route to **browser Superdough**.
- **Important CLI note:** Offline WASM (`hobbes score render`) renders **K2000 VAST lanes only** and emits warning `W_HYBRID_STRUDEL_LANES_SKIPPED` if browser-only Superdough lanes exist. For 100% offline-rendered tracks, use K2000 drum kits (`10prg099.krz:0x90ee` Stereo Drum Kit or `10prg099.krz:0x90f4` Synth Kit) in `strict` mode.

## 2. Porting Vanilla Strudel Scripts (`.k2compat()` / `compat` mode)

Add `.k2compat()` on an individual lane or set `k2mode("compat")` / `--mode compat` to suppress `E_WEBAUDIO_ONLY` errors and map static numeric values of common Strudel WebAudio controls onto K2000 VAST (with diagnostic entries in `compatMappings`):

| Strudel Control | Mapped K2000 VAST Control (static numeric values) |
| :--- | :--- |
| `.lpf(hz)` / `.lp(hz)` | `.cutoff(hz)` |
| `.lpq(q)` / `.resonance(q)` | `.res(clamped -24..48)` |
| `.room(0..1)` | `k2fx({ mode: "master", wet: round(room * 100) })` (when `k2fx()` is not already set) |

Patterned `.lpf("400 1200")` / `.room(...)` and other WebAudio-only controls (`hpf`, `bpf`, `delay`, `crush`, `distort`, `vowel`, `fm`, `phaser`, etc.) are ignored in `compat` mode rather than translated; rewrite them to native K2000 controls for authentic DSP behavior.

```js
k2mode("compat")
$acid: note("c2 c2 eb2 g2").prog("10prg099.krz:0x90d9").lpf(900).lpq(12).room(0.35)
```

## 3. Collision-Free `.layer()` vs `.k2layer()` & `.jux()`

- **`.k2layer(index, fn)`** (alias `.vlayer(index, fn)`): Explicitly edits 0-based K2000 VAST layer `index` (`0..31`, first layer is `0`). Preferred in all new Hobbes code.
- **`.layer(index, fn)`**: When the 1st argument is a number (`0..31`), delegates to K2000 layer editing; when arguments are functions (`.layer(x => x, x => x.add(note(7)))`), delegates to upstream Strudel `.layer()`.
- **`.jux(fn)`**: Supported on both K2000 lanes (allocates a paired stereo shadow channel from channel 16 downward) and Superdough lanes.

## 4. Live Hydra Visuals (`initHydra()`, `H()`, and `.fxv()`)

Hydra visuals are active in `hybrid` mode (rejected in `strict` mode with `E_HYDRA_STRICT` unless `allowHydraNoop: true`):

- **`H(pattern)`** is null-safe: during rests (`~`), `H()` returns `0` instead of throwing.
- **`.fxv(effect, params)`**: Emits timed K2000 choreography cues (`visualEvents`) synced to the musical grid.

```js
k2mode("hybrid")
await initHydra()

osc(8, 0.08, 1.2).kaleid(H("4 ~ 8 12")).out()
$pulse: note("c2 ~ eb2 g2").prog("10prg099.krz:0x90d9").level(-6)
```

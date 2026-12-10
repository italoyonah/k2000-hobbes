# K2000 & VAST Authenticity Guide

A plain-English summary of what in `k2000-hobbes` closely follows the Kurzweil K2000 manuals and firmware, what is intentionally modeled or modernized, and what remains genuinely unknown.

---

## Authentic (or very close to the K2000)

- **Core VAST architecture & all 31 algorithms:** Every algorithm's signal flow, slot legality, multi-block DSP spans, double-wire outputs (`PANNER`, `AMP U/L`, `BAL/AMP`), and hard-sync algorithms (26–31) match the K2000 manuals.
- **Voice, mono, & bus rules:** Default 24-voice polyphony in the CLI/runtime, mono/legato/portamento behavior (including pitch-glide refresh of DSP blocks), 16 MIDI channels, and the K2000 output bus layout (Mix + 4 stereo pairs A–D, with FX on Bus A and dry bypass on B/C/D).
- **The modulation engine:** The 50 Hz control-rate cadence (with half-old/half-new publication), all **51 FUN equations** (including recursive/stateful ones), LFO shapes and rate tables (including global even-numbered `LFO2`/`ASR2`/`FUN2`/`FUN4`), ASRs (Normal/Hold/Repeat), User envelopes (multi-segment, looping, `ENVCTL`), Natural envelopes (for almost all factory layers), VTRIGs, velocity/pressure curves, and K2000 control sources (`Chan St`, `Key St`, `PB Rate`, 24-PPQN clock, etc.).
- **Gain, pan & pitch staging:** CC7/CC11 volume taper (capped at 0 dB), note-on latched CC10 pan + key-pan slope, `FineHz` cents correction, and the 0.5 dB-step wet/dry mix curve.
- **Sample playback & `.KRZ` files:** Factory 8 MB ROM PCM decoding, root keys, forward/reverse/bidirectional looping, `AltSwitch` and key-up Alt tails, pitch-ceiling clamps, and `.KRZ` bank reading (`krz-format`).
- **Effects structure & factory presets:** All **27 DigiTech DSP256XL configurations**, all **47 factory presets** (plus documented hidden DigiTech presets such as *Slap Chorus*), exact parameter ranges and display units, realtime CC modulation, and the single shared global FX processor rule.
- **Master tuning & intonation:** All **17 K2000 intonation tables** (Just, Werkmeister, Arabic, Bali/Java, Indian Raga, Carlos Alpha, etc.) with tonic key-switching.

---

## Not authentic (intentional departures, software models, & modern extras)

- **The actual sound of the DigiTech effects:** The 27 routing topologies, decoded preset parameters, wet/dry taper, 33.33 kHz effects clock, and ±8 V analog rail clipping are modeled—but the reverb, chorus, flange, delay, and EQ audio algorithms themselves are our own software DSP models, not the DigiTech DSP256XL's microcode.
- **44.1 kHz voice rate instead of 48 kHz:** `vast-core` runs at 44.1 kHz rather than the K2000's native 48 kHz. In practice this is negligible on almost every patch and only drifts slightly at extreme high-frequency EQ boosts or cuts.
- **Relaxed layer & voice ceilings:** Any program can be edited up to **32 layers** (on a K2000, regular programs cap at **3 layers** and 32 layers are restricted to a Drum channel), and polyphony can be scaled up to **64 voices** via `--voices` (the CLI defaults to the K2000's 24; the bare Rust `VoicePool` defaults to 32).
- **Workstation modes replaced by Hobbes & Strudel:** Rather than half-emulate front-panel workstation modes, `k2000-hobbes` intentionally leaves out **Setup Mode** (3-zone splits), **Song Mode** (768-PPQ sequencer and Arrangements), **Sample DSP editing**, **Quick Access Mode**, and **K2000 SysEx dumps / remote panel**. Sequencing, multi-part layering, automation, and live performance live in **Hobbes** (Strudel 1.3 + Phosphor CRT REPL + CLI) instead, while obeying K2000 synthesis and FX laws underneath.
- **Optional hybrid/compat modes & ergonomics:** `--mode hybrid` (Superdough + Hydra visuals), `--mode compat` (mapping generic Strudel controls like `lpf`/`room` to VAST/DigiTech), multi-layer batch edits, and `fxv` visual cues are modern additions. The CLI defaults to `--mode strict`, which keeps scores strictly inside K2000 VAST + DigiTech.
- **Minor MIDI edge cases:** A handful of subtle pedal and channel-mode edge cases differ slightly (for example, CC120 All Sound Off hard-kills voices rather than releasing them, and a few CC123 / sustain-pedal corner cases differ).

---

## The unknowns (unspecified by the manuals and firmware)

- **Silicon-internal audio math (Hobbes ASIC):** We match the exact control words sent to the chip, but not its internal fixed-point bit widths, rounding/clipping quirks, or exact internal filter topologies. In particular, the exact transfer curves for the nonlinear and specialty DSP blocks (**`SHAPER`**, **`2PARAM SHAPER`**, **`SHAPE MOD OSC`**, **`DIST`**, **`WRAP`**, **`SW+SHP`**, **`AMPMOD`**, **`NOISE+`**) are best fits to the manual's text and graphs rather than proven chip equations.
- **Sample interpolation & loop edge cases:** The engine uses linear interpolation and one consistent rule for tricky boundary cases (bidirectional turnarounds, reverse wrap, overshoot, one-shot final word), because the ASIC's exact interpolation kernel and boundary counters are not documented.
- **DigiTech DSP256XL internals:** Its microcode/instruction set, exact reverb tap lengths, damping filter curves, composite mixer headroom, preset-switching transients, and the exact chorus/flange LFO update period (currently a provisional 1 ms tick) are unrecovered.
- **Exact output headroom & analog path:** The voice-bus-to-DAC saturation ceiling (`× 2⁻⁵`) is an explicit design choice, and the analog input/return/DAC coupling filters are nominal textbook curves from schematic values rather than exact circuit behavior.
- **A few small firmware corners:** What an unassigned `None` LFO compiles to (defaults to Sine here), a few untraced mono-legato / stereo-second-voice pan interactions, and whether duplicate filter wrappers (modes 10/11 vs. 8/9 for `PARA BASS`/`TREBLE`) differ subtly inside the chip.

---

## Short version

The **VAST control brain**—algorithms, routing, 51 FUNs, envelopes, LFOs, modulation, sample playback, `.KRZ` banks, and DigiTech preset/parameter architecture—is genuinely K2000. The **audio math inside the custom DSP and effects chips** (especially nonlinear shapers and the DigiTech reverbs/chorus) is a careful, graph-fitted software model, and the **workstation layer around it** (Setup, Song, Sample DSP, Quick Access, SysEx) is intentionally replaced by Hobbes/Strudel rather than half-emulated.

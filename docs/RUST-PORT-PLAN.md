# Rust K2000 VAST Port & Parity Plan (6-Wave Architecture)

Target workspace: ``engine-rs/``
Reference oracle: `reference Swift `VASTEngine` (`$KRZ_SRC_ROOT/engine/`)` (Swift `VASTEngine`, 36.9k LOC source + 44.8k LOC tests)

## Scope Discipline

- **Dropped (~14.5k–15.5k LOC Swift + ~20k+ LOC non-behavioral tests):**
  - macOS CoreAudio/CoreMIDI/AppKit host files (`main.swift`, `AudioOutput.swift`, `AudioHardware.swift`, `HardwareMIDI.swift`, `MIDIInput.swift` except pure ~30-line CC/pitchbend scaling).
  - Studio DAW editors & stores (`SongSequencer`, `StandardMIDIFile`, `SetupEditor`, `SampleEditor`, `AudioFileCodec`, `User*Store`, `PerformanceRig`, ~70% of `InstrumentBridge` DAW RPCs).
  - Research/atlas harnesses (`AtlasRenderer`, `RenderTest`, `ScoreRenderer`, `ScoreRenderOutput`, `ReconstructionDiagnostics`, `VASTWaveformMetrics`).
  - Retired legacy float DSP (`LFO.swift`, `Filter.swift` except `BiquadSection` for `GlobalEffect` EQ, retired `Oscillator.swift` slots, `StagePeaks` & `float*SampleCount` counters in `Voice.swift`).
  - 34 env-gated `XCTSkip` measurement/census dumpers, 19 zero-test target/snapshot files, Swift float→Hobbes migration self-tests, and 8 Studio DAW tests.
- **Kept (~14k–17k LOC clean Rust target):**
  - Fixed-point core (`HobbesFixedPoint`, Q1.23 `VASTSample`, `OriginalOwnerCommandTables.bin` + `HobbesFourPoleProjection`).
  - Phased 20 ms / 1 kHz local control schedule (`OriginalLocalControlSchedule`), 2-tick command smoothing (`HobbesFrame` retaining unsmoothed history), `FUNCallbackScratch` / `GlobalCallbackRegisters` / `ProgramGlobals`.
  - All 57 Hobbes DSP blocks + `OriginalOwnerCommand` (19 families) + `Algorithm` (31 topologies) + terminal AMP/Pan/DAC output coupling.
  - Handle-based `i16` `SampleArena` + `SamplePlayer` + `NaturalEnvelope` + `Envelope` + `LFOControlWords` + `ASR` + `FUNFunctions` + `Intonation` + `ReceiveMaps`.
  - `VoicePool` + `ScheduledEventQueue` + `PatchLoader` + `ProgramEditor` (`reconcileDSPChain`, `encodeDSPBlockRaw`, live edits) + `EffectEditor`.
  - All 27 DigiTech `GlobalEffect` configurations (`GlobalEffect*`, `BiquadSection`, `ReverbDiffuser`, `FractionalDelayRead`, `OriginalEffect*`, `OriginalWetGain*`).

## Parity Thresholds

- **Tier A (Fixed-point / integer CPU & ASIC laws):** Bit-exact (`assert_eq!`, 0 LSB) across macOS, Linux, Windows, and WASM.
- **Tier B (~40–50 golden `vast-plan-v1` renders via Swift `VASTEngine`):**
  - Dry voice renders: `SNR >= 100 dB`, `max_abs <= 1e-4`, 0 NaNs/Infs.
  - Wet DigiTech renders: `SNR >= 85 dB`, `RMS delta <= 0.05 dB`, 0 NaNs/Infs.
- **Tier C (Corpus sweep across all 2,377 canonical patches):** 0 panics, 0 NaNs, dry `SNR >= 95 dB` on every playable program.

## The 6 Waves

- **Wave 0:** Complete `vast-plan-v1` in `vast-core::plan`; upgrade `vast-parity` (bit-exact + SNR/max-abs/RMS/WAV); build `krz-bundle-v1` asset bundle (2,377 compiled patches + 8 MB `k2000_pcm.bin` + lazy RAM sample index); generate Tier B golden Swift renders; rewrite `vast-wasm` to zero-copy fixed `[f32; 128]` AudioWorklet FFI and verify a test tone in headless Chromium `AudioWorkletGlobalScope`.
- **Wave 1:** Fixed-point core, ROM tables, phased control schedule, `HobbesFrame`, `LFOControlWords`, `ASR`, `FUN*`, `ProgramGlobals`, `Intonation`, `ReceiveMaps`, `GlobalClock`. (Gate: 100% bit-exact Tier A.)
- **Wave 2:** Handle-based `i16` `SampleArena`, `SamplePlayer`, `NaturalEnvelope`, `Envelope`, `EnvelopeControl`. (Gate: bit-exact Tier A + dry Tier B `SNR >= 100 dB`.)
- **Wave 3:** `OriginalOwnerCommand` (19 families), all 57 Hobbes DSP blocks, `Algorithm` (31 topologies), terminal AMP/Pan/DAC. (Gate: bit-exact Tier A + Tier B all families/31 ALGs `SNR >= 100 dB`.)
- **Wave 4:** Pre-allocated `VoicePool`, `ScheduledEventQueue`, `PatchLoader`, `ProgramEditor`, `EffectEditor`, `vast-host` CLI + 13-op JSON-RPC bridge. (Gate: dry Tier B `SNR >= 100 dB`, Tier C 2,377-patch sweep `SNR >= 95 dB`.)
- **Wave 5:** DigiTech `GlobalEffect` (all 27 configs) + `BiquadSection` + wet smoothing. (Gate: Tier B 27 configs `SNR >= 85 dB`; swap `server.mjs` onto Rust `vast-host` → 7/7 `server.test.mjs` + 7/7 `test-browser.mjs`.)
- **Wave 6:** Wire `vast-wasm` AudioWorklet + IndexedDB ROM/bank cache + 44.1/48 kHz fallback into `apps/phosphor/`. (Gate: `test-browser.mjs` passes with zero native server running.)

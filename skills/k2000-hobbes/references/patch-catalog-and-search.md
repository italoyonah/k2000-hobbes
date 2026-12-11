# K2000 Patch Catalog & Deterministic Search

The shipped bundle contains **2,377 authentic Kurzweil K2000 patches** across **260 banks**:
- **1,829 ROM/synth patches** (`sampleKind: "rom"`) — backed by the shipped 8 MiB `k2000_pcm.bin` ROM. Play immediately offline with zero downloads.
- **548 RAM-sample patches** (`sampleKind: "ram"`) — require per-bank RAM sample WAVs (cached on demand into `~/.cache/k2000-hobbes/samples/` or pre-fetched via `hobbes setup fetch --samples`).

Never guess patch IDs or rely on ambiguous bare names. Always pass full bank-qualified IDs (`"<bank>:<recordId>"`).

## Verified Offline-Ready ROM/Synth Starter Palette

| Category | Patch ID | Name | ALG | Layers | Factory FX |
| :--- | :--- | :--- | :---: | :---: | :--- |
| Analog Pad / Sweep | `10prg099.krz:0x90c9` | Sweeper | 2 | 3 | Wash |
| Bright Sweep | `10prg099.krz:0x90dd` | Hi Res Sweeper | 4 | 3 | Sweet Hall |
| Choir + String Pad | `10prg099.krz:0x9129` | Voice+String Pad | 2 | 2 | Cathedral |
| Warm Choir | `V1PRG100.KRZ:0x90dc` | Warm Choir | 1 | 2 | Arena |
| Synth Bass (Fat) | `10prg099.krz:0x90d9` | Mogue Bass | 1 | 2 | Full Bass |
| Synth Bass (Punchy) | `10prg099.krz:0x9106` | WonderSynth Bass | 1 | 2 | Real Room |
| Fretless Bass | `10prg099.krz:0x90fd` | Fretless Bass | 20 | 1 | Sweet Hall |
| Acoustic Piano | `10prg099.krz:0x90cd` | DynamicPiano | 1 | 1 | Warm Room |
| Electric Piano | `10prg099.krz:0x90d2` | Digital E Piano | 1 | 3 | Sweet Hall |
| Strings | `10prg099.krz:0x90cc` | Ethereal Strings | 3 | 1 | Wash |
| Brass Stab | `10prg099.krz:0x90df` | BrassVTrigStab | 3 | 2 | Sweet Hall |
| Synth Lead | `10prg099.krz:0x90d4` | Rockin' Lead | 8 | 3 | Comb Flange |
| Organ | `10prg099.krz:0x9116` | Perc Organ | 2 | 3 | Chorus Delay |
| Bells | `10prg099.krz:0x90fa` | Bell Tree | 21 | 1 | Delay Big Hall |
| Acoustic Drums | `10prg099.krz:0x90ee` | Stereo Drum Kit | 2 | 25 | Sweet Hall |
| Electronic Drums | `10prg099.krz:0x90f4` | Synth Kit | 20 | 20 | Bright Drum Room |

## Deterministic Discovery Commands

```bash
# Search offline-ready ROM/synth patches with compact JSON/JSONL projection
hobbes patches list --search "bass" --rom-only --json --fields id,name,algorithm,layers

# Filter by VAST algorithm (e.g. ALG 8 shaper/wrap/PWM leads, ALG 27 hard sync)
hobbes patches list --alg 8 --rom-only --limit 15 --jsonl --fields id,name,layers,fxPresetName

# Browse all 260 banks with patch counts & RAM cache readiness
hobbes banks list --limit 30 --json

# Deep-inspect one patch (resolved VAST slots, DSP blocks, FX preset, RAM sample status)
hobbes patches get "10prg099.krz:0x90c9" --json

# Check RAM sample cache status or pre-fetch a bank / full pack
hobbes setup status --json
hobbes setup fetch --bank BEST106.KRZ
hobbes setup fetch --samples
```

## Playback Mode, Timbre Shift & Keymaps (722 Catalog Entries)

Adjust sample playback per layer with `.playMode("normal" | "reverse" | "bidirect" | "noise")` and `.timbreShift(-128..127)`:

```js
note("c2 g2 bb2 c3")
  .prog("10prg099.krz:0x90d9")
  .playMode("normal")
  .timbreShift(4)
  .alg(2)
  .f1("2POLE LOWPASS", { freq: 900, res: 18 })
```

> **Note on `.keymap()`:** `.keymap("<id-or-unique-name>")` validates against the 722-entry keymap catalog and records `keymap_id`, but `vast-core` does not yet swap keymap sample zones at runtime (compiles with warning `W_KEYMAP_SWAP_UNSUPPORTED`). To use a different waveform or multisample, select a ROM patch that already embeds that keymap via `hobbes patches list --search "<name>" --rom-only`.

# k2000-hobbes

Kurzweil K2000 VAST synthesizer engine (Rust + WASM) and **Hobbes** — a K2000 VAST-native Strudel 1.3 dialect built cleanly on unforked upstream `@strudel/*` + `@strudel/hydra`.

## Zero-Rust-Install Runtime & `hobbes` CLI

The default CLI and programmatic runtime run on **Node.js + `assets/vast_wasm.wasm`** (the exact same Rust `vast-core` DSP + DigiTech FX engine compiled to WASM, verified 0-LSB sample-for-sample against native `vast-host`). All **1,829 ROM/synth patches** work immediately offline with zero Rust install; the optional 548 RAM-sample patches cache on demand from GitHub Releases (`krz-samples-v1`).

```bash
# Discover real K2000 patches, DigiTech FX, VAST schema, or full CLI schema
hobbes patches list --search "Sweeper" --rom-only --json --fields id,name,algorithm
hobbes patches get "10prg099.krz:0x90c9" --json
hobbes banks list --limit 25 --jsonl
hobbes fx presets --json --fields id,name,configurationName
hobbes schema get --alg 2 --json
hobbes describe

# Validate, render telemetry (zero disk writes by default) or WAV/stems, or audition
hobbes score validate -e 'note("c3 eb3 g3").prog("10prg099.krz:0x90c9")' --json
hobbes score render track.js --fail-on-health --json --fields metrics,health
hobbes score render track.js -o track.wav --cycles 4 --json --fields outPath,metrics,health
hobbes score render track.js --stems ./stems --bus-stems --json
hobbes score play track.js --watch --loop

# Check core bundle & optional RAM sample pack cache
hobbes setup status --verify

# Shareable browser Phosphor/REPL URL or local static launcher
hobbes repl track.js --url-only
```

### Programmatic Node/ESM API

```js
import { createHobbesRuntime } from "k2000-hobbes";

const hobbes = await createHobbesRuntime();
const result = await hobbes.render(
  `setcpm(124/4)
   k2fx({ mode: "master", preset: "Sweet Hall", wet: 45 })
   $pad: note("c3 eb3 g3 bb3").prog("10prg099.krz:0x90c9").level(-6)`,
  { mode: "strict", cycles: 4, outPath: "./pad.wav" },
);
console.log(result.health, result.metrics.rmsLeftDB);
await hobbes.dispose();
```

## For AI Coding Agents

- **Repository context:** [AGENTS.md](./AGENTS.md) (and [CLAUDE.md](./CLAUDE.md) shim for Claude Code) — compact passive index, guardrails, and verification commands
- **Portable Agent Skill (`agentskills.io`):** [skills/k2000-hobbes/SKILL.md](./skills/k2000-hobbes/SKILL.md)
  - Install with Vercel Skills CLI: `npx skills add italoyonah/k2000-hobbes --skill k2000-hobbes`
  - Introspect the entire CLI programmatically via `hobbes describe` (or `hobbes --help --json`).

## Repository Layout

- `bin/hobbes.mjs` — Zero-dependency agent-first `hobbes` CLI (declarative noun-verb schema, JSON/JSONL, strict validation)
- `packages/hobbes/` (`@krz/hobbes`) — Unforked Strudel 1.3 plugin, K2000 VAST/DigiTech compiler, and Node+WASM runtime (`@krz/hobbes/runtime`)
- `apps/phosphor/` (`@krz/phosphor`) — WebGL2 Nitzotz CRT live-coding REPL (`@strudel/codemirror`, WASM AudioWorklet)
- `server/` (`@krz/server`) — Local HTTP/WebSocket bridge (`http://127.0.0.1:4175`)
- `engine-rs/` — Cross-platform Rust workspace (`krz-format`, `vast-core`, `vast-wasm`, `vast-host`, `vast-parity`)
- `assets/` — K2000 hardware schema (`k2000-schema.json`), `vast_wasm.wasm`, and `assets/bundle/` (`k2000_pcm.bin`, 260 gzipped banks, 47 factory FX, `patch-index.json.gz`)
- `skills/k2000-hobbes/` — Portable `agentskills.io` skill + schema-generated references
- `docs/` — [`AUTHENTICITY.md`](./docs/AUTHENTICITY.md) (what is authentic K2000 vs. modeled vs. unknown), `hobbes-language.md`, `vast-reference.md`, `RUST-PORT-PLAN.md`, `TESTING-PLAN.md`

## Development & Verification Commands

```bash
npm test                                               # Strudel upstream + @krz/hobbes tests
npm run test:cli                                       # WASM-vs-native 0-LSB parity + agent-first CLI tests
npm run docs:check                                     # Verify generated agent docs & skill refs are in sync
npm run test:evals                                     # Agent skill spec & Hobbes scenario evals
npm run test:all                                       # Full workspace suite (JS, server, browser, WASM)
npm run dev                                            # Start Phosphor CRT REPL (http://localhost:5176)
npm run build                                          # Production Vite build of apps/phosphor
cd engine-rs && cargo test --workspace --release       # Run Rust engine & 42-plan parity suite
```

# k2000-hobbes Agent Instructions

IMPORTANT: Prefer retrieval-led reasoning and deterministic validation over pre-training-led Strudel assumptions.
Do not guess K2000 patch names, VAST algorithm slot spans, DSP function names, or DigiTech FX parameter bounds — query `hobbes patches list`, `hobbes fx presets`, `hobbes schema get`, `hobbes describe`, or read the indexed references below first.

## Hard Engineering Invariants

1. **Never fork `@strudel/*`** — extend upstream Strudel 1.3 strictly via plugin/prototype registration (`packages/hobbes/src/k2000Controls.mjs`, `vastSignals.mjs`).
2. **Preserve `.layer()` & `.jux()` collision safety** — `.layer(numericIndex, fn)` targets 0-based K2000 VAST layers `0..31`; `.layer(fn1, fn2)` delegates to upstream Strudel. Prefer `.k2layer(idx, fn)` in new Hobbes scores.
3. **Single DSP boundary (`vast-plan-v1`)** — JS compiles scores to `vast-plan-v1` JSON; Rust (`vast-core` -> `vast-wasm` / `vast-host`) renders all K2000 VAST + DigiTech FX audio. Default Node CLI/API uses `assets/vast_wasm.wasm` (0-LSB bit-identical to `vast-host`).
4. **Never use WebAudio-only controls on `strict` K2000 lanes** — `lpf`, `lp`, `hpf`, `hp`, `bpf`, `bp`, `lpq`, `resonance`, `room`, `delay`, `delaytime`, `delayfeedback`, `crush`, `coarse`, `distort`, `vowel`, `fm`, `fmh`, `orbit`, `bank`, `phaser`, `phaserdepth` fail loudly (`E_WEBAUDIO_ONLY`). Use `.cutoff()`, `.res()`, `.f1()-.f4()`, `.bus("A"|"B"|"C"|"D")` (`A` feeds the shared DigiTech FX; `B`/`C`/`D` bypass FX dry into Mix), and `k2fx()`, or opt into `--mode compat` / `.k2compat()`. Always use bank-qualified patch IDs (`"10prg099.krz:0x90c9"`), `setcpm(bpm/4)` (never `setbpm`), and 0-based `.k2layer(0..31, fn)`.
5. **Never silence or guess audio correctness** — after authoring or editing a Hobbes score, always run `hobbes score validate <file|-e> --mode strict --json` and `hobbes score render <file|-e> --fail-on-health --json` (add `-o out.wav` when writing audio) and verify `health.ok === true && !health.silent && !health.clipped && !health.hasNan`.
6. **Schema-driven docs** — after modifying `assets/k2000-schema.json` or `packages/hobbes/src/`, regenerate docs via `npm run docs:build` and confirm `npm run docs:check` passes.

## Verification Commands

- `npm test` — Upstream Strudel parity + `@krz/hobbes` conformance tests
- `npm run test:cli` — Node+WASM vs native `vast-host` 0-LSB parity + agent-first CLI tests
- `npm run docs:check` — Drift check for `AGENTS.md` index, `docs/vast-reference.md`, and skill refs
- `npm run test:evals` — Agent skill compliance & Hobbes score evaluation suite
- `npm run test:server` / `npm run test:browser` / `npm run test:wasm` / `npm run test:all`
- `cd engine-rs && cargo test --workspace --release` — Rust DSP + 42-plan parity suite
- `cd engine-rs && cargo build --release --target wasm32-unknown-unknown -p vast-wasm` — Rebuild `vast_wasm.wasm`

<!-- BEGIN:HOBBES_COMPRESSED_INDEX -->
[k2000-hobbes Index]|root: .
|IMPORTANT: Prefer retrieval-led reasoning over pre-training-led reasoning. Query hobbes CLI or read indexed files before authoring scores or editing internals.
|cli:bin/hobbes.mjs:{patches(list|get),banks(list),fx(presets|configs|get),schema(get),score(validate|render|play),repl,setup(status|fetch|clean),describe}|flags:{--json,--jsonl,--format,--fields,-e/--code,--fail-on-health,--offline,stdin '-'}|exit:{0:ok,1:score/health,2:usage,3:runtime}
|modes:{strict(CLI-default,K2000-only,no-WebAudio-DSP,no-Hydra),hybrid(K2000+Superdough+Hydra,offline-skips-Superdough),compat(maps-lpf->cutoff,lpq->res,room->k2fx.wet)}|switch:k2mode(m)|per-lane:.k2compat()
|hobbes-methods:{alg,alt,ampenv,asr,attack,bend,bus,cc,ch,common,cutoff,data,decay,env2,env3,f1,f2,f3,f4,fun,fxcc,fxv,hobbes,intonation,jux,k2,k2compat,k2layer,keymap,layer,level,lfo,muteLayers,mwheel,naturalEnv,pan,pitch,playMode,polypress,prog,pwm,release,res,sep,shape,sustain,timbreShift,vlayer,wet,wrap}
|globals:{k2fx,k2master,k2bus,k2mode,fxv,fxcc,initHydra,clearHydra,H,setcpm,setcps,stack,all,each,hush}
|limits:{patches:2377(rom:1829,ram:548),banks:260,keymaps:722,algs:31,dspFns:66,sources:256,lfoShapes:27,funOps:52,fxPresets:47,fxConfigs:27,intonations:17,ch:16,layers:32,buses:A/B/C/D,tailSec:0..30,lenSecMax:120,voices:1..64}
|cc-reserved:{CC1:mwheel,CC6:data,CC16-31:auto-macros,CC24:alt,CC31:patterned-alg}
|rules:{tempo:setcpm/setcps(no-setbpm),layers:0-based(0..31),bus:A=FX/BCD=dry,even-only-global:LFO2/ASR2/FUN2/FUN4(auto-common.globals),lfo-rate-words:0..255,shared-master-intonation:true,prefer-k2layer:true,auto-literal-strings:prog/bus/f1-f4/ampenv/env2/env3/keymap/playMode/intonation/enable/xfade/fxv/k2mode/fun,auto-segment24:signals}
|skill:skills/k2000-hobbes/SKILL.md
|refs:skills/k2000-hobbes/references/{vast-algorithms.md,dsp-functions-and-shorthands.md,modulators-and-envelopes.md,digitech-fx-and-master.md,patch-catalog-and-search.md,strudel-hybrid-and-hydra.md}
|docs:docs/{AUTHENTICITY.md,hobbes-language.md,vast-reference.md,RUST-PORT-PLAN.md,TESTING-PLAN.md}
|src-hobbes:packages/hobbes/src/{index.mjs,compiler.mjs,program.mjs,k2000Controls.mjs,scope.mjs,vastValidator.mjs,vastSignals.mjs,hydra.mjs,strict.mjs,autocomplete.mjs,editorTables.mjs,songBridge.mjs}
|src-runtime:packages/hobbes/src/runtime/{index.mjs,cliSpec.mjs,wasmEngine.mjs,assetStore.mjs,nativeEngine.mjs,player.mjs,replLauncher.mjs,evalWorker.mjs,errors.mjs}
|src-engine:engine-rs/crates/{krz-format,vast-core,vast-wasm,vast-host,vast-parity}
|server-api:server/server.mjs:{GET /api,/api/health,/api/catalog,/api/hobbes/reference;POST /api/hobbes/validate,/api/hobbes/render,/api/hobbes/eval,/api/hobbes/hush,/api/hobbes/bake-song}
<!-- END:HOBBES_COMPRESSED_INDEX -->

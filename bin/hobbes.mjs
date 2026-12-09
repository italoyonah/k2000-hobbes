#!/usr/bin/env node
import { existsSync, watch } from "node:fs";
import { readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, extname, join, resolve } from "node:path";
import { createHobbesRuntime } from "../packages/hobbes/src/runtime/index.mjs";
import { normalizeError, usageError } from "../packages/hobbes/src/runtime/errors.mjs";
import { runMcpServer } from "../packages/hobbes/src/runtime/mcpServer.mjs";

const VERSION = "0.1.0";

const VALUE_FLAGS = new Set([
  "--cache-dir",
  "--bundle-dir",
  "--search",
  "--bank",
  "--alg",
  "--min-layers",
  "--limit",
  "--offset",
  "--inspect",
  "--section",
  "--fn",
  "--mode",
  "--cycles",
  "--start-cycle",
  "--bpm",
  "--beats-per-cycle",
  "--solo",
  "--mute",
  "--plan-out",
  "--song-out",
  "-o",
  "--out",
  "--stems",
  "--tail",
  "--voices",
  "--engine",
  "--volume",
  "--keep-wav",
  "--port",
  "--host",
  "--base-url",
  "--renders-dir",
  "--timeout-ms",
  "--samples-url",
]);

function parseCliArgs(argv) {
  const positionals = [];
  const flags = {};
  let jsonMode = false;
  let jsonFields = null;

  for (let i = 0; i < argv.length; i++) {
    const tok = argv[i];
    if (tok === "--") {
      positionals.push(...argv.slice(i + 1));
      break;
    }
    if (tok === "--json") {
      jsonMode = true;
      const next = argv[i + 1];
      if (next && !next.startsWith("-") && /^[a-zA-Z0-9_.,]+$/.test(next) && !existsSync(next)) {
        const subcommands = new Set([
          "patches", "fx", "schema", "validate", "render", "play", "repl", "setup", "mcp",
        ]);
        if (!subcommands.has(next)) {
          jsonFields = next.split(",").map((s) => s.trim()).filter(Boolean);
          i++;
        }
      }
      continue;
    }
    if (tok.startsWith("--json=")) {
      jsonMode = true;
      const val = tok.slice("--json=".length).trim();
      if (val) jsonFields = val.split(",").map((s) => s.trim()).filter(Boolean);
      continue;
    }
    if (tok.startsWith("--") && tok.includes("=")) {
      const eq = tok.indexOf("=");
      const k = tok.slice(0, eq);
      const v = tok.slice(eq + 1);
      flags[k] = v;
      continue;
    }
    if (VALUE_FLAGS.has(tok)) {
      const next = argv[i + 1];
      if (next === undefined) {
        throw usageError("E_INVALID_FLAG", `Flag ${tok} requires a value.`);
      }
      flags[tok] = next;
      i++;
      continue;
    }
    if (tok.startsWith("-") && tok !== "-") {
      flags[tok] = true;
      continue;
    }
    positionals.push(tok);
  }
  return { positionals, flags, jsonMode, jsonFields };
}

function getDotPath(obj, path) {
  const parts = path.split(".");
  let cur = obj;
  for (const p of parts) {
    if (cur == null || typeof cur !== "object" || !(p in cur)) {
      return { found: false, value: undefined };
    }
    cur = cur[p];
  }
  return { found: true, value: cur };
}

function setDotPath(target, path, val) {
  const parts = path.split(".");
  let cur = target;
  for (let i = 0; i < parts.length - 1; i++) {
    if (!cur[parts[i]] || typeof cur[parts[i]] !== "object") cur[parts[i]] = {};
    cur = cur[parts[i]];
  }
  cur[parts[parts.length - 1]] = val;
}

function projectJson(data, fields) {
  if (!fields || fields.length === 0) return data;

  const listKey = ["patches", "banks", "presets", "configs"].find(
    (k) => Array.isArray(data?.[k]) && data[k].length > 0,
  );
  if (listKey) {
    const sampleRow = data[listKey][0];
    const allInRow = fields.every((f) => getDotPath(sampleRow, f).found);
    if (allInRow) {
      return data[listKey].map((row) => {
        const out = {};
        for (const f of fields) setDotPath(out, f, getDotPath(row, f).value);
        return out;
      });
    }
  }

  const out = {};
  const available = Object.keys(data || {});
  const rowKeys = listKey && data[listKey][0] ? Object.keys(data[listKey][0]) : [];
  for (const f of fields) {
    const res = getDotPath(data, f);
    if (!res.found) {
      throw usageError("E_INVALID_JSON_FIELD", `Unknown JSON field "${f}".`, {
        details: {
          availableFields: available,
          ...(rowKeys.length ? { availableRowFields: rowKeys } : {}),
        },
      });
    }
    setDotPath(out, f, res.value);
  }
  return out;
}

async function readSourceInput(fileArg) {
  if (!fileArg) {
    throw usageError("E_USAGE", "Missing score file argument (pass a file path or '-' for stdin).");
  }
  if (fileArg === "-") {
    const chunks = [];
    for await (const chunk of process.stdin) chunks.push(chunk);
    const text = Buffer.concat(chunks).toString("utf8");
    if (!text.trim()) {
      throw usageError("E_STDIN_EMPTY", "Standard input was empty.");
    }
    return { code: text, sourceName: "stdin" };
  }
  const abs = resolve(fileArg);
  if (!existsSync(abs)) {
    throw usageError("E_FILE_NOT_FOUND", `File not found: ${abs}`);
  }
  return { code: await readFile(abs, "utf8"), sourceName: abs };
}

function numFlag(flags, key, fallback = undefined) {
  if (flags[key] === undefined) return fallback;
  const n = Number(flags[key]);
  if (!Number.isFinite(n)) {
    throw usageError("E_INVALID_FLAG", `Flag ${key} must be a finite number (got "${flags[key]}").`);
  }
  return n;
}

function formatTable(rows, columns) {
  if (rows.length === 0) return "(no results)";
  const widths = columns.map((c) =>
    Math.max(c.label.length, ...rows.map((r) => String(r[c.key] ?? "").length)),
  );
  const header = columns.map((c, i) => c.label.padEnd(widths[i])).join("  ");
  const sep = widths.map((w) => "-".repeat(w)).join("  ");
  const body = rows.map((r) =>
    columns.map((c, i) => String(r[c.key] ?? "").padEnd(widths[i])).join("  "),
  );
  return [header, sep, ...body].join("\n");
}

function printHelp(cmd) {
  const rootHelp = `hobbes v${VERSION} — Kurzweil K2000 VAST + Hobbes CLI (Node + WASM single-engine runtime)

Usage:
  hobbes <command> [options]

Commands:
  patches [options]           List, search, or inspect the 2,377 K2000 patches and 260 banks
  fx [options]                List or inspect 47 DigiTech FX presets and 27 configurations
  schema [options]            Introspect K2000 VAST algorithms, DSP functions, sources, and DSL controls
  validate <file|-> [opts]    Fast static + K2000 VAST compilation check (<100 ms, no WASM)
  render <file|-> [opts]      Deterministic offline WASM render to WAV, stems, and telemetry JSON
  play <file|-> [opts]        Render via WASM and audition through local speakers (--loop, --watch)
  repl [file] [opts]          Serve browser REPL locally or print a shareable #code=... URL (--url-only)
  setup [opts]                Check core bundle + RAM sample cache or download krz-samples-v1
  mcp [opts]                  Start stdio JSON-RPC 2.0 MCP server for coding agents

Global flags:
  --json [fields]             Structured JSON output (optional comma-separated field projection)
  --quiet, -q                 Suppress non-essential stderr status lines
  --offline                   Never hit network (fail with exit 3 if RAM sample missing)
  --cache-dir <dir>           Override RAM sample cache directory (env: HOBBES_CACHE_DIR)
  --bundle-dir <dir>          Override core bundle directory (env: KRZ_BUNDLE_DIR)
  --help, -h                  Show help for any command
  --version, -V               Print version

Examples:
  hobbes patches --search "acid" --rom-only --json id,name,algorithm
  hobbes fx --list --json id,name,configurationName
  hobbes schema --alg 2 --json
  echo 'note("c3 eb3 g3").prog("Sweeper")' | hobbes validate - --json
  echo 'note("c3 eb3 g3").prog("Sweeper")' | hobbes render - -o out.wav --json metrics,health
`;

  const subHelps = {
    patches: `hobbes patches [options]

Options:
  --list                List patches (default)
  --banks               List all 260 banks with patch counts and RAM sample status
  --search <query>      Case-insensitive search across name, id, bank, fx, keymaps
  --bank <name>         Filter by bank filename (with or without .krz)
  --alg <1..31>         Filter by VAST algorithm number
  --rom-only            Only ROM/synth patches playable offline (1,829 patches)
  --ram-only            Only RAM-sample patches (548 patches)
  --cached-only         Only patches whose samples are present locally
  --min-layers <n>      Minimum layer count
  --limit <n>           Max results (default: 25; max: 500)
  --offset <n>          Pagination offset (default: 0)
  --inspect <selector>  Full inspection of one patch (id or name)
  --json [fields]       JSON output`,
    fx: `hobbes fx [options]

Options:
  --list                List all 47 DigiTech factory FX presets (default)
  --configs             List all 27 DigiTech FX configurations with realtime CCs
  --search <query>      Filter by name/kind
  --inspect <id|name>   Inspect a preset or configuration with editable parameter bounds
  --json [fields]       JSON output`,
    schema: `hobbes schema [options]

Options:
  --section <name>      summary | algorithms | functions | sources | fx | intonations | maps | controls | all
  --alg <1..31>         Inspect one VAST algorithm (routing, wires, slots, allowed functions)
  --fn <id|name>        Inspect one DSP function (span, blockTypes, compatible slots)
  --search <query>      Filter entries inside the selected section
  --writable-only       When --section sources, only writable control sources
  --json [fields]       JSON output`,
    validate: `hobbes validate <file|-> [options]

Options:
  --mode <mode>         strict | hybrid | compat (default: strict)
  --cycles <n>          Cycles to evaluate (default: 2)
  --start-cycle <n>     Start cycle (default: 0)
  --bpm <20..300>       Override BPM
  --beats-per-cycle <n> Beats per cycle (default: 4)
  --solo <tracks>       Comma-separated track names ($bass) or channel indices
  --mute <tracks>       Comma-separated track names or channel indices
  --plan-out <path>     Write compiled vast-plan-v1 JSON to disk
  --song-out <path>     Write baked K2000 song tracks JSON to disk
  --json [fields]       JSON output`,
    render: `hobbes render <file|-> [options]

Options:
  -o, --out <path.wav>  Output stereo 16-bit 44.1 kHz WAV (defaults to <basename>.wav)
  --metrics-only        Render audio in memory and emit telemetry without writing a WAV
  --stems <dir>         Write mix.wav + per-channel stem WAVs into <dir>
  --stems-dry           Bypass global DigiTech FX on per-channel stems
  --bus-stems           Also write single-pass dry bus WAVs (bus-A..D.wav) into --stems <dir>
  --mode <mode>         strict | hybrid | compat (default: strict)
  --cycles <n>          Cycles to render (default: 2)
  --start-cycle <n>     Start cycle (default: 0)
  --tail <sec>          Reverb/release tail 0..30s (default: 0.75)
  --solo <tracks>       Solo track(s)
  --mute <tracks>       Mute track(s)
  --bpm <20..300>       Override BPM
  --beats-per-cycle <n> Beats per cycle (default: 4)
  --voices <1..64>      Voice polyphony capacity (default: 24)
  --plan-out <path>     Also dump compiled vast-plan-v1 JSON
  --engine <kind>       wasm | native | auto (default: wasm)
  --native              Shorthand for --engine native
  --json [fields]       JSON output`,
    play: `hobbes play <file|-> [options]

Options:
  --mode <mode>         strict | hybrid | compat (default: strict)
  --cycles <n>          Cycles to render & play (default: 4)
  --tail <sec>          Tail seconds (default: 1.0)
  --solo <tracks>       Solo track(s)
  --mute <tracks>       Mute track(s)
  --bpm <20..300>       Override BPM
  --loop                Loop playback until Ctrl+C
  --watch, -w           Watch <file> for edits and hot-swap playback
  --volume <0..2>       Playback volume scalar (default: 1.0)
  --keep-wav <path>     Keep rendered WAV at <path> instead of deleting temp file
  --json                Emit render + playback metadata JSON`,
    repl: `hobbes repl [file] [options]

Options:
  --port <port>         Local HTTP server port (default: 5175; 0 = ephemeral)
  --host <host>         Bind host (default: 127.0.0.1)
  --open                Open the REPL URL in the default browser
  --url-only            Print shareable #code=... URL and exit 0
  --base-url <url>      Base URL for --url-only
  --json [fields]       JSON output`,
    setup: `hobbes setup [options]

Options:
  --status              Inspect core bundle + RAM sample cache health (default)
  --samples             Download & verify full RAM sample pack (krz-samples-v1)
  --bank <name>         Download RAM samples for one specific bank
  --verify              Verify SHA-256 of PCM ROM
  --clean               Remove cached RAM samples from cache directory
  --json [fields]       JSON output`,
    mcp: `hobbes mcp [options]

Options:
  --offline             Disable on-demand RAM sample downloads
  --renders-dir <dir>   Default directory for rendered WAV outputs (default: ./renders)
  --restrict-paths      Confine rendered WAV outputs inside --renders-dir
  --allow-play          Expose optional hobbes_play speaker audition tool
  --timeout-ms <ms>     Per-score evaluation timeout (default: 6000)`,
  };

  process.stdout.write((subHelps[cmd] || rootHelp) + "\n");
}

function emitJson(data, fields) {
  const projected = projectJson(data, fields);
  process.stdout.write(JSON.stringify(projected, null, 2) + "\n");
}

async function main() {
  const { positionals, flags, jsonMode, jsonFields } = parseCliArgs(process.argv.slice(2));
  const cmd = positionals[0];
  const quiet = Boolean(flags["--quiet"] || flags["-q"]);

  if (flags["--version"] || flags["-V"]) {
    if (jsonMode) {
      emitJson({ ok: true, name: "k2000-hobbes", version: VERSION, node: process.version }, jsonFields);
    } else {
      process.stdout.write(`k2000-hobbes ${VERSION}\n`);
    }
    return 0;
  }

  if (!cmd || flags["--help"] || flags["-h"] || cmd === "help") {
    printHelp(cmd === "help" ? positionals[1] : cmd);
    return 0;
  }

  const runtimeOpts = {
    bundleDir: flags["--bundle-dir"],
    cacheDir: flags["--cache-dir"],
    samplesBaseUrl: flags["--samples-url"],
    offline: Boolean(flags["--offline"]),
    engine: flags["--native"] ? "native" : flags["--engine"] || "wasm",
    isolateEval: Boolean(flags["--sandbox"]),
    evalTimeoutMs: numFlag(flags, "--timeout-ms", 6000),
  };

  if (cmd === "mcp") {
    await runMcpServer({
      bundleDir: flags["--bundle-dir"],
      cacheDir: flags["--cache-dir"],
      offline: Boolean(flags["--offline"]),
      rendersDir: flags["--renders-dir"],
      restrictPaths: Boolean(flags["--restrict-paths"]),
      allowPlay: Boolean(flags["--allow-play"]),
      timeoutMs: numFlag(flags, "--timeout-ms", 6000),
    });
    return 0;
  }

  const runtime = await createHobbesRuntime(runtimeOpts);
  try {
    if (cmd === "patches") {
      if (flags["--inspect"]) {
        const res = await runtime.inspectPatch(flags["--inspect"]);
        if (jsonMode) {
          emitJson(res, jsonFields);
        } else {
          const p = res.patch;
          process.stdout.write(
            `${p.name} (${p.id})\n` +
              `  Bank: ${p.bank} | ALG: ${p.algorithm} | Layers: ${p.layers} | Samples: ${p.sampleKind} (${p.samplesReady ? "ready" : "missing"})\n` +
              `  FX: ${p.fxPresetName || "None"} (wet ${p.fxWetPercent}%) | Mono: ${p.mono} | Portamento: ${p.portamento}\n` +
              `  Example: ${p.example}\n`,
          );
        }
        return 0;
      }

      if (flags["--banks"]) {
        const res = await runtime.listBanks({
          search: flags["--search"],
          limit: numFlag(flags, "--limit", 50),
          offset: numFlag(flags, "--offset", 0),
        });
        if (jsonMode) {
          emitJson(res, jsonFields);
        } else {
          process.stdout.write(
            formatTable(
              res.banks.map((b) => ({
                bank: b.bankFile,
                patches: b.patchCount,
                ram: `${b.cachedRamSamples}/${b.ramSampleCount}`,
                status: b.ready ? "ready" : "missing",
              })),
              [
                { key: "bank", label: "BANK" },
                { key: "patches", label: "PATCHES" },
                { key: "ram", label: "RAM WAVS" },
                { key: "status", label: "STATUS" },
              ],
            ) + `\n(${res.banks.length} of ${res.total} banks)\n`,
          );
        }
        return 0;
      }

      const sampleKind = flags["--rom-only"] ? "rom" : flags["--ram-only"] ? "ram" : "all";
      const res = await runtime.listPatches({
        search: flags["--search"],
        bank: flags["--bank"],
        alg: flags["--alg"] !== undefined ? numFlag(flags, "--alg") : undefined,
        sampleKind,
        cachedOnly: Boolean(flags["--cached-only"]),
        minLayers: flags["--min-layers"] !== undefined ? numFlag(flags, "--min-layers") : undefined,
        limit: numFlag(flags, "--limit", 25),
        offset: numFlag(flags, "--offset", 0),
      });
      if (jsonMode) {
        emitJson(res, jsonFields);
      } else {
        process.stdout.write(
          formatTable(
            res.patches.map((p) => ({
              id: p.id,
              name: p.name,
              alg: p.algorithm,
              layers: p.layers,
              kind: p.sampleKind,
              fx: p.fxPresetName || "-",
            })),
            [
              { key: "id", label: "ID" },
              { key: "name", label: "NAME" },
              { key: "alg", label: "ALG" },
              { key: "layers", label: "LAYERS" },
              { key: "kind", label: "KIND" },
              { key: "fx", label: "FX" },
            ],
          ) + `\n(${res.patches.length} of ${res.total} matching patches)\n`,
        );
      }
      return 0;
    }

    if (cmd === "fx") {
      if (flags["--inspect"]) {
        const res = await runtime.inspectFx(flags["--inspect"], {
          kind: flags["--configs"] ? "config" : null,
        });
        if (jsonMode) {
          emitJson(res, jsonFields);
        } else if (res.kind === "preset") {
          const p = res.preset;
          process.stdout.write(
            `FX Preset #${p.id}: ${p.name} (Config #${p.configurationId} ${p.configurationName})\n` +
              `  Realtime CCs: [${p.realtimeControllers.join(", ")}]\n` +
              `  Example: ${p.example}\n`,
          );
        } else {
          const c = res.config;
          process.stdout.write(
            `FX Config #${c.id}: ${c.name} (${c.kind})\n` +
              `  Realtime CCs: [${c.realtimeControllers.join(", ")}]\n` +
              `  Example: ${c.example}\n`,
          );
        }
        return 0;
      }

      const kind = flags["--configs"] ? "configs" : "presets";
      const res = await runtime.listFx({ kind, search: flags["--search"] });
      if (jsonMode) {
        emitJson(res, jsonFields);
      } else if (kind === "configs") {
        process.stdout.write(
          formatTable(
            res.configs.map((c) => ({
              id: c.id,
              name: c.name,
              kind: c.kind,
              params: c.parameterCount,
              ccs: c.realtimeControllers.join(","),
            })),
            [
              { key: "id", label: "ID" },
              { key: "name", label: "CONFIG" },
              { key: "kind", label: "KIND" },
              { key: "params", label: "PARAMS" },
              { key: "ccs", label: "REALTIME CCS" },
            ],
          ) + "\n",
        );
      } else {
        process.stdout.write(
          formatTable(
            res.presets.map((p) => ({
              id: p.id,
              name: p.name,
              config: p.configurationName || "-",
              kind: p.configurationKind || "-",
            })),
            [
              { key: "id", label: "ID" },
              { key: "name", label: "PRESET" },
              { key: "config", label: "CONFIGURATION" },
              { key: "kind", label: "KIND" },
            ],
          ) + "\n",
        );
      }
      return 0;
    }

    if (cmd === "schema") {
      const res = await runtime.getSchema({
        section: flags["--section"] || "summary",
        alg: flags["--alg"] !== undefined ? numFlag(flags, "--alg") : undefined,
        fn: flags["--fn"],
        search: flags["--search"],
        writableOnly: Boolean(flags["--writable-only"]),
      });
      if (jsonMode) {
        emitJson(res, jsonFields);
      } else {
        process.stdout.write(JSON.stringify(res, null, 2) + "\n");
      }
      return 0;
    }

    if (cmd === "validate") {
      const { code } = await readSourceInput(positionals[1]);
      const res = await runtime.validate(code, {
        mode: flags["--mode"] || "strict",
        cycles: numFlag(flags, "--cycles", 2),
        startCycle: numFlag(flags, "--start-cycle", 0),
        bpm: numFlag(flags, "--bpm"),
        beatsPerCycle: numFlag(flags, "--beats-per-cycle", 4),
        solo: flags["--solo"],
        mute: flags["--mute"],
        planOut: flags["--plan-out"],
        songOut: flags["--song-out"],
      });
      if (jsonMode) {
        emitJson(res, jsonFields);
      } else if (res.ok) {
        process.stdout.write(
          `OK (${res.mode}) — ${res.bpm} BPM, ${res.cycles} cycles (${res.durationSec.toFixed(2)}s), ` +
            `${res.summary.channelCount} ch, ${res.summary.eventCount} events\n`,
        );
        for (const w of res.warnings) {
          process.stderr.write(`warn [${w.code || "warning"}]: ${w.message}\n`);
        }
      } else {
        for (const e of res.errors) {
          process.stderr.write(`error [${e.code}]: ${e.message}\n`);
          if (e.hint) process.stderr.write(`  hint: ${e.hint}\n`);
        }
      }
      return res.ok ? 0 : 1;
    }

    if (cmd === "render") {
      const fileArg = positionals[1];
      const { code, sourceName } = await readSourceInput(fileArg);
      const metricsOnly = Boolean(flags["--metrics-only"]);
      const stemsDir = flags["--stems"] || null;
      let outPath = flags["-o"] || flags["--out"] || null;
      if (!outPath && !stemsDir && !metricsOnly) {
        const base =
          fileArg === "-"
            ? "hobbes-out"
            : basename(sourceName, extname(sourceName)) || "hobbes-out";
        outPath = `${base}.wav`;
      }
      const res = await runtime.render(code, {
        outPath,
        stemsDir,
        stemsDry: Boolean(flags["--stems-dry"]),
        busStems: Boolean(flags["--bus-stems"]),
        metricsOnly,
        mode: flags["--mode"] || "strict",
        cycles: numFlag(flags, "--cycles", 2),
        startCycle: numFlag(flags, "--start-cycle", 0),
        tailSeconds: numFlag(flags, "--tail", 0.75),
        solo: flags["--solo"],
        mute: flags["--mute"],
        bpm: numFlag(flags, "--bpm"),
        beatsPerCycle: numFlag(flags, "--beats-per-cycle", 4),
        voiceCapacity: numFlag(flags, "--voices", 24),
        planOut: flags["--plan-out"],
        engine: flags["--native"] ? "native" : flags["--engine"] || "wasm",
      });
      if (jsonMode) {
        emitJson(res, jsonFields);
      } else {
        const m = res.metrics;
        process.stdout.write(
          `Rendered (${res.engine}) in ${res.renderTimeMs} ms (${res.realtimeFactor}x realtime)\n` +
            (res.outPath ? `  WAV: ${res.outPath} (${res.outBytes} bytes)\n` : "") +
            `  Duration: ${m.durationSec.toFixed(2)}s | RMS L/R: ${m.rmsLeftDB.toFixed(1)} / ${m.rmsRightDB.toFixed(1)} dBFS | ` +
            `Peak: ${Math.max(m.peakLeft, m.peakRight).toFixed(4)} | Health: ${res.health.ok ? "OK" : res.health.issues.join("; ")}\n`,
        );
        if (res.stems.length > 0) {
          process.stdout.write(`  Stems: ${res.stems.length} files written to ${resolve(stemsDir)}\n`);
        }
      }
      return 0;
    }

    if (cmd === "play") {
      const fileArg = positionals[1];
      const isWatch = Boolean(flags["--watch"] || flags["-w"]);
      const isLoop = Boolean(flags["--loop"]);
      const volume = numFlag(flags, "--volume", 1.0);
      const keepWav = flags["--keep-wav"] ? resolve(flags["--keep-wav"]) : null;
      if (isWatch && fileArg === "-") {
        throw usageError("E_INVALID_FLAG", "--watch requires a file path, not stdin '-'.");
      }

      runtime.detectAudioPlayer(volume);

      const renderOptsBase = {
        mode: flags["--mode"] || "strict",
        cycles: numFlag(flags, "--cycles", 4),
        tailSeconds: numFlag(flags, "--tail", 1.0),
        solo: flags["--solo"],
        mute: flags["--mute"],
        bpm: numFlag(flags, "--bpm"),
        beatsPerCycle: numFlag(flags, "--beats-per-cycle", 4),
        voiceCapacity: numFlag(flags, "--voices", 24),
      };

      const tempFiles = new Set();
      let activePlayback = null;
      let stopping = false;
      let serial = 0;

      const cleanup = async (code = 0) => {
        if (stopping) return;
        stopping = true;
        if (activePlayback) activePlayback.stop();
        for (const f of tempFiles) {
          if (keepWav && resolve(f) === keepWav) continue;
          await rm(f, { force: true }).catch(() => {});
        }
        await runtime.dispose();
        process.exit(code);
      };

      process.on("SIGINT", () => cleanup(130));
      process.on("SIGTERM", () => cleanup(143));

      const renderOnce = async () => {
        const { code } = await readSourceInput(fileArg);
        const wavPath = keepWav || join(tmpdir(), `hobbes-play-${process.pid}-${++serial}.wav`);
        tempFiles.add(wavPath);
        const res = await runtime.render(code, { ...renderOptsBase, outPath: wavPath });
        return { wavPath, res };
      };

      if (isWatch) {
        const absFile = resolve(fileArg);
        let currentWav = null;
        const startLoop = async (wavPath) => {
          currentWav = wavPath;
          while (!stopping && currentWav === wavPath) {
            activePlayback = runtime.spawnWavPlayback(wavPath, { volume });
            await activePlayback.done;
            if (!isLoop) break;
          }
        };

        const first = await renderOnce();
        if (!quiet) {
          process.stderr.write(`Playing ${absFile} (watching for edits, Ctrl+C to stop)...\n`);
        }
        startLoop(first.wavPath);

        let debounceTimer = null;
        watch(absFile, () => {
          clearTimeout(debounceTimer);
          debounceTimer = setTimeout(async () => {
            try {
              const next = await renderOnce();
              if (!quiet) process.stderr.write(`Reloaded ${absFile} (${next.res.renderTimeMs} ms)\n`);
              if (activePlayback) activePlayback.stop();
              startLoop(next.wavPath);
            } catch (err) {
              process.stderr.write(`Reload error: ${err.message}\n`);
            }
          }, 120);
        });

        await new Promise(() => {});
      } else {
        const { wavPath, res } = await renderOnce();
        if (!quiet && !jsonMode) {
          process.stderr.write(
            `Playing (${res.metrics.durationSec.toFixed(2)}s, rendered in ${res.renderTimeMs} ms)...\n`,
          );
        }
        do {
          activePlayback = runtime.spawnWavPlayback(wavPath, { volume });
          await activePlayback.done;
        } while (isLoop && !stopping);

        if (!keepWav) await rm(wavPath, { force: true }).catch(() => {});
        if (jsonMode) {
          emitJson({ ok: true, played: true, player: activePlayback.player, ...res }, jsonFields);
        }
      }
      return 0;
    }

    if (cmd === "repl") {
      const fileArg = positionals[1];
      let code = null;
      if (fileArg) {
        code = (await readSourceInput(fileArg)).code;
      }
      const port = numFlag(flags, "--port", 5175);
      const host = flags["--host"] || "127.0.0.1";
      const baseUrl = flags["--base-url"] || `http://${host}:${port}/`;

      if (flags["--url-only"]) {
        const enc = runtime.encodeReplUrl(code, baseUrl);
        if (jsonMode) {
          emitJson({ ok: true, host, port, ...enc }, jsonFields);
        } else {
          process.stdout.write(enc.url + "\n");
        }
        return 0;
      }

      const srv = await runtime.startReplServer({ host, port, code });
      if (flags["--open"]) runtime.openBrowserUrl(srv.url);
      if (jsonMode) {
        emitJson(
          {
            ok: true,
            url: srv.url,
            host: srv.host,
            port: srv.port,
            codeEncoding: srv.codeEncoding,
            codeBytes: srv.codeBytes,
          },
          jsonFields,
        );
      } else {
        process.stdout.write(`Hobbes REPL listening at ${srv.url}\nPress Ctrl+C to stop.\n`);
      }
      await new Promise((resolvePromise) => {
        const stop = async () => {
          await srv.close();
          resolvePromise();
        };
        process.on("SIGINT", stop);
        process.on("SIGTERM", stop);
      });
      return 0;
    }

    if (cmd === "setup") {
      if (flags["--clean"]) {
        const res = await runtime.cleanCache();
        if (jsonMode) emitJson(res, jsonFields);
        else process.stdout.write(`Cache cleaned (${res.cacheDir})\n`);
        return 0;
      }
      if (flags["--samples"] || flags["--bank"]) {
        const res = await runtime.fetchSamples({ bank: flags["--bank"] || null });
        if (jsonMode) emitJson(res, jsonFields);
        else process.stdout.write(`Downloaded ${res.downloaded.length} sample archive(s) to ${runtime.assetStore.cacheDir}\n`);
        return 0;
      }
      const res = await runtime.setupStatus({ verify: Boolean(flags["--verify"]) });
      if (jsonMode) {
        emitJson(res, jsonFields);
      } else {
        process.stdout.write(
          `Core bundle: ${res.bundleDir}\n` +
            `  WASM: ${res.core.wasmReady ? "ready" : "MISSING"} (${res.core.wasmBytes} bytes)\n` +
            `  PCM ROM: ${res.core.pcmRomReady ? "ready" : "MISSING"}${flags["--verify"] ? (res.core.pcmRomSha256Ok ? " (SHA-256 OK)" : " (SHA-256 MISMATCH)") : ""}\n` +
            `  Banks: ${res.core.bankCount} | Factory FX: ${res.core.factoryEffectsCount} | ROM/Synth patches: ${res.core.romSynthPatchesReady}\n` +
            `RAM samples (${res.samples.source}): ${res.samples.availableWavCount}/${res.samples.totalWavCount} WAVs ready (${res.samples.totalRamPatches} patches)\n` +
            `Native vast-host: ${res.nativeHost.available ? res.nativeHost.path : "not installed (WASM default active)"}\n`,
        );
      }
      return res.ok ? 0 : 3;
    }

    throw usageError("E_USAGE", `Unknown command "${cmd}". Run "hobbes --help" for usage.`);
  } finally {
    await runtime.dispose();
  }
}

main()
  .then((code) => process.exit(code ?? 0))
  .catch((err) => {
    const norm = normalizeError(err);
    const wantsJson = process.argv.includes("--json") || process.argv.some((a) => a.startsWith("--json="));
    if (wantsJson) {
      process.stdout.write(
        JSON.stringify(
          {
            ok: false,
            exitCode: norm.exitCode,
            error: norm.toJSON(),
            ...(norm.details?.errors ? { errors: norm.details.errors } : {}),
          },
          null,
          2,
        ) + "\n",
      );
    } else {
      process.stderr.write(`error [${norm.code}]: ${norm.message}\n`);
      if (norm.hint) process.stderr.write(`  hint: ${norm.hint}\n`);
    }
    process.exit(norm.exitCode || 1);
  });

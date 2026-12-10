import { usageError } from "./errors.mjs";

export const CLI_VERSION = "0.1.0";

export const EXIT_CODES = Object.freeze({
  0: "Success",
  1: "Score validation error, patch/FX resolution error, or audio health check failure (--fail-on-health)",
  2: "CLI usage error (unknown command/flag, conflicting flags, invalid flag value, unknown JSON field)",
  3: "Runtime/environment error (missing bundle/WASM, offline RAM sample miss, audio player unavailable)",
});

const FLAG_SYNONYMS = {
  "--output": "--out",
  "--query": "--search",
  "--filter": "--search",
  "--eval": "--code",
  "--expr": "--code",
  "--ndjson": "--jsonl",
  "--select": "--fields",
  "--columns": "--fields",
  "--silent": "--quiet",
  "--strict": "--mode",
  "--dry": "--stems-dry",
};

export const GLOBAL_FLAGS = [
  {
    name: "--json",
    type: "boolean",
    allowInlineFields: true,
    description: "Emit structured JSON output (shorthand for --format json; optional --json=f1,f2)",
  },
  {
    name: "--jsonl",
    type: "boolean",
    description: "Emit newline-delimited JSON (NDJSON; one JSON object per row for lists)",
  },
  {
    name: "--format",
    type: "string",
    enum: ["text", "json", "jsonl"],
    description: "Output format: text | json | jsonl (env: HOBBES_FORMAT)",
  },
  {
    name: "--fields",
    type: "string",
    description: "Comma-separated dot-path fields to project in JSON/JSONL output",
  },
  {
    name: "--quiet",
    aliases: ["-q"],
    type: "boolean",
    description: "Suppress non-essential stderr status lines",
  },
  {
    name: "--offline",
    type: "boolean",
    description: "Never hit network (fail with exit 3 if a RAM sample is missing)",
  },
  {
    name: "--cache-dir",
    type: "string",
    description: "Override RAM sample cache directory (env: HOBBES_CACHE_DIR)",
  },
  {
    name: "--bundle-dir",
    type: "string",
    description: "Override core bundle directory (env: KRZ_BUNDLE_DIR)",
  },
  {
    name: "--samples-url",
    type: "string",
    description: "Override RAM sample archive base URL (env: HOBBES_SAMPLES_URL)",
  },
  {
    name: "--sandbox",
    type: "boolean",
    description: "Evaluate score inside an isolated Worker thread with timeout enforcement",
  },
  {
    name: "--timeout-ms",
    type: "integer",
    min: 100,
    max: 120000,
    default: 6000,
    description: "Score evaluation timeout in ms when --sandbox is enabled",
  },
  {
    name: "--help",
    aliases: ["-h"],
    type: "boolean",
    description: "Show help (or JSON command schema when combined with --json)",
  },
  {
    name: "--version",
    aliases: ["-V"],
    type: "boolean",
    description: "Print CLI version",
  },
];

const SCORE_COMMON_FLAGS = [
  {
    name: "--code",
    aliases: ["-e"],
    type: "string",
    description: "Inline Hobbes score source code (alternative to <file> or stdin '-')",
  },
  {
    name: "--mode",
    type: "string",
    enum: ["strict", "hybrid", "compat"],
    default: "strict",
    description: "Hobbes compilation mode",
  },
  {
    name: "--cycles",
    type: "number",
    min: 0.01,
    max: 1000,
    default: 2,
    description: "Number of Strudel cycles to evaluate",
  },
  {
    name: "--start-cycle",
    type: "number",
    min: 0,
    default: 0,
    description: "Starting cycle offset",
  },
  {
    name: "--bpm",
    type: "number",
    min: 20,
    max: 300,
    description: "Override tempo in BPM (20..300)",
  },
  {
    name: "--beats-per-cycle",
    type: "number",
    min: 0.25,
    max: 64,
    default: 4,
    description: "Beats per cycle",
  },
  {
    name: "--solo",
    type: "string",
    description: "Comma-separated track names ($bass) or 0-based channel indices to solo",
  },
  {
    name: "--mute",
    type: "string",
    description: "Comma-separated track names or 0-based channel indices to mute",
  },
];

export const COMMANDS = [
  {
    id: "patches.list",
    path: ["patches", "list"],
    aliases: [["patches"]],
    summary: "List or search the 2,377 K2000 patches (1,829 ROM/synth offline-ready, 548 RAM-sample)",
    usage: "hobbes patches list [options]",
    positionals: [],
    listKey: "patches",
    rowFields: [
      "id",
      "name",
      "bank",
      "algorithm",
      "layers",
      "sampleKind",
      "samplesReady",
      "fxPresetId",
      "fxPresetName",
      "fxWetPercent",
      "mono",
      "portamento",
    ],
    topFields: ["ok", "total", "limit", "offset", "hasMore", "patches"],
    flags: [
      { name: "--search", aliases: ["-s"], type: "string", description: "Case-insensitive search across name, id, bank, fx, keymaps" },
      { name: "--bank", type: "string", description: "Filter by bank filename (with or without .krz)" },
      { name: "--alg", type: "integer", min: 1, max: 31, description: "Filter by VAST algorithm 1..31" },
      { name: "--rom-only", type: "boolean", description: "Only ROM/synth patches playable offline (1,829 patches)" },
      { name: "--ram-only", type: "boolean", description: "Only RAM-sample patches (548 patches)" },
      { name: "--cached-only", type: "boolean", description: "Only patches whose samples are present locally" },
      { name: "--min-layers", type: "integer", min: 1, max: 32, description: "Minimum VAST layer count" },
      { name: "--limit", type: "integer", min: 1, max: 500, default: 25, description: "Max results per page" },
      { name: "--offset", type: "integer", min: 0, default: 0, description: "Pagination offset" },
      { name: "--list", type: "boolean", deprecated: true, description: "Deprecated alias for `hobbes patches list`" },
    ],
    examples: [
      'hobbes patches list --search "bass" --rom-only --json --fields id,name,algorithm',
      "hobbes patches list --alg 8 --rom-only --limit 10 --jsonl --fields id,name,layers",
    ],
  },
  {
    id: "patches.get",
    path: ["patches", "get"],
    aliases: [["patches", "inspect"]],
    summary: "Deep-inspect one K2000 patch (resolved VAST slots, blocks, FX preset, and RAM sample status)",
    usage: "hobbes patches get <selector> [options]",
    positionals: [{ name: "selector", required: true, description: "Bank-qualified patch ID (e.g. 10prg099.krz:0x90c9) or unique patch name" }],
    topFields: ["ok", "patch"],
    flags: [],
    examples: [
      'hobbes patches get "10prg099.krz:0x90c9" --json',
    ],
  },
  {
    id: "banks.list",
    path: ["banks", "list"],
    aliases: [["banks"]],
    summary: "List all 260 K2000 banks with patch counts and RAM sample cache readiness",
    usage: "hobbes banks list [options]",
    positionals: [],
    listKey: "banks",
    rowFields: ["bankFile", "patchCount", "ramSampleCount", "cachedRamSamples", "ready"],
    topFields: ["ok", "total", "limit", "offset", "hasMore", "banks"],
    flags: [
      { name: "--search", aliases: ["-s"], type: "string", description: "Case-insensitive filter by bank filename" },
      { name: "--limit", type: "integer", min: 1, max: 500, default: 50, description: "Max results per page" },
      { name: "--offset", type: "integer", min: 0, default: 0, description: "Pagination offset" },
    ],
    examples: [
      "hobbes banks list --limit 25 --json",
      'hobbes banks list --search "10prg" --jsonl',
    ],
  },
  {
    id: "fx.presets",
    path: ["fx", "presets"],
    aliases: [["fx"], ["fx", "list"]],
    summary: "List all 47 DigiTech K2000 factory FX presets",
    usage: "hobbes fx presets [options]",
    positionals: [],
    listKey: "presets",
    rowFields: ["id", "name", "configurationId", "configurationName", "configurationKind", "realtimeControllers"],
    topFields: ["ok", "kind", "total", "presets"],
    flags: [
      { name: "--search", aliases: ["-s"], type: "string", description: "Filter by preset name, config name, or kind" },
      { name: "--list", type: "boolean", deprecated: true, description: "Deprecated alias for `hobbes fx presets`" },
    ],
    examples: [
      "hobbes fx presets --json --fields id,name,configurationName",
      'hobbes fx presets --search "hall" --jsonl',
    ],
  },
  {
    id: "fx.configs",
    path: ["fx", "configs"],
    aliases: [],
    summary: "List all 27 DigiTech K2000 FX configurations with realtime CC bindings",
    usage: "hobbes fx configs [options]",
    positionals: [],
    listKey: "configs",
    rowFields: ["id", "name", "kind", "parameterCount", "realtimeControllers"],
    topFields: ["ok", "kind", "total", "configs"],
    flags: [
      { name: "--search", aliases: ["-s"], type: "string", description: "Filter by configuration name or kind" },
    ],
    examples: [
      "hobbes fx configs --json --fields id,name,kind,realtimeControllers",
    ],
  },
  {
    id: "fx.get",
    path: ["fx", "get"],
    aliases: [["fx", "inspect"]],
    summary: "Inspect a DigiTech FX preset or configuration with editable parameter bounds",
    usage: "hobbes fx get <id|name> [options]",
    positionals: [{ name: "selector", required: true, description: "Preset or configuration ID or name" }],
    topFields: ["ok", "kind", "preset", "config"],
    flags: [
      { name: "--kind", type: "string", enum: ["preset", "config"], description: "Disambiguate between preset and config lookup" },
      { name: "--configs", type: "boolean", deprecated: true, description: "Deprecated alias for --kind config" },
    ],
    examples: [
      'hobbes fx get "Sweet Hall" --json',
      "hobbes fx get 24 --kind config --json",
    ],
  },
  {
    id: "schema.get",
    path: ["schema", "get"],
    aliases: [["schema"]],
    summary: "Introspect K2000 VAST algorithms (1-31), DSP functions (66), control sources (256), FX, and DSL controls",
    usage: "hobbes schema get [options]",
    positionals: [],
    flags: [
      {
        name: "--section",
        type: "string",
        enum: ["summary", "algorithms", "functions", "sources", "fx", "intonations", "maps", "controls", "all"],
        default: "summary",
        description: "Schema section to inspect",
      },
      { name: "--alg", type: "integer", min: 1, max: 31, description: "Inspect one VAST algorithm (routing, wires, slots, allowed functions)" },
      { name: "--fn", type: "string", description: "Inspect one DSP function (span, blockTypes, compatible slots)" },
      { name: "--search", aliases: ["-s"], type: "string", description: "Filter entries inside the selected section" },
      { name: "--writable-only", type: "boolean", description: "When --section sources, only writable control sources" },
    ],
    examples: [
      "hobbes schema get --alg 2 --json",
      'hobbes schema get --fn "2POLE LOWPASS" --json',
      "hobbes schema get --section controls --search cutoff --json",
    ],
  },
  {
    id: "score.validate",
    path: ["score", "validate"],
    aliases: [["validate"]],
    summary: "Fast static + K2000 VAST compilation check (<100 ms, no WASM render)",
    usage: "hobbes score validate [file|-] [options]  (shortcut: hobbes validate)",
    positionals: [{ name: "file", required: false, description: "Score file path or '-' for stdin (omit when passing -e/--code)" }],
    flags: [
      ...SCORE_COMMON_FLAGS,
      { name: "--plan-out", type: "string", description: "Write compiled vast-plan-v1 JSON to disk" },
      { name: "--song-out", type: "string", description: "Write baked K2000 song tracks JSON to disk" },
    ],
    examples: [
      `hobbes score validate -e 'note("c3 eb3 g3").prog("10prg099.krz:0x90c9")' --json`,
      "hobbes validate track.js --mode strict --cycles 4 --json",
    ],
  },
  {
    id: "score.render",
    path: ["score", "render"],
    aliases: [["render"]],
    summary: "Deterministic offline WASM render to metrics/health JSON and optional stereo 44.1 kHz WAV or stems",
    usage: "hobbes score render [file|-] [options]  (shortcut: hobbes render)",
    positionals: [{ name: "file", required: false, description: "Score file path or '-' for stdin (omit when passing -e/--code)" }],
    flags: [
      ...SCORE_COMMON_FLAGS,
      { name: "--out", aliases: ["-o"], type: "string", description: "Write stereo 16-bit 44.1 kHz WAV to <path.wav> (omitting -o/--stems runs in-memory with zero disk writes)" },
      { name: "--metrics-only", type: "boolean", description: "Explicitly render in memory without writing WAV files (default when neither -o nor --stems is passed)" },
      { name: "--stems", type: "string", description: "Write mix.wav + per-channel stem WAVs into <dir>" },
      { name: "--stems-dry", type: "boolean", description: "Bypass global DigiTech FX on per-channel stems" },
      { name: "--bus-stems", type: "boolean", description: "Also write single-pass dry bus WAVs (bus-A..D.wav) into --stems <dir>" },
      { name: "--fail-on-health", type: "boolean", description: "Exit with code 1 if rendered audio fails health checks (silent, clipped, or NaN)" },
      { name: "--tail", type: "number", min: 0, max: 30, default: 0.75, description: "Reverb/release tail in seconds (0..30)" },
      { name: "--voices", type: "integer", min: 1, max: 64, default: 24, description: "Voice polyphony capacity (1..64)" },
      { name: "--plan-out", type: "string", description: "Also dump compiled vast-plan-v1 JSON to disk" },
      { name: "--engine", type: "string", enum: ["wasm", "native", "auto"], default: "wasm", description: "Synthesis engine backend" },
      { name: "--native", type: "boolean", description: "Shorthand for --engine native" },
    ],
    examples: [
      `hobbes score render -e 'note("c3 eb3 g3").prog("10prg099.krz:0x90c9")' --fail-on-health --json --fields metrics,health`,
      "hobbes render track.js -o track.wav --cycles 4 --json --fields outPath,metrics,health",
      "hobbes render track.js --stems ./stems --bus-stems --json",
    ],
  },
  {
    id: "score.play",
    path: ["score", "play"],
    aliases: [["play"]],
    summary: "Render via WASM and audition through local system speakers",
    usage: "hobbes score play [file|-] [options]  (shortcut: hobbes play)",
    positionals: [{ name: "file", required: false, description: "Score file path or '-' for stdin (omit when passing -e/--code)" }],
    flags: [
      ...SCORE_COMMON_FLAGS.map((f) => (f.name === "--cycles" ? { ...f, default: 4 } : f)),
      { name: "--tail", type: "number", min: 0, max: 30, default: 1.0, description: "Tail seconds (0..30)" },
      { name: "--voices", type: "integer", min: 1, max: 64, default: 24, description: "Voice polyphony capacity (1..64)" },
      { name: "--loop", type: "boolean", description: "Loop playback until Ctrl+C" },
      { name: "--watch", aliases: ["-w"], type: "boolean", description: "Watch <file> for edits and hot-swap playback" },
      { name: "--volume", type: "number", min: 0, max: 2, default: 1.0, description: "Playback volume scalar (0..2)" },
      { name: "--keep-wav", type: "string", description: "Keep rendered WAV at <path> instead of deleting temp file" },
    ],
    examples: [
      "hobbes play track.js --watch --loop",
      `hobbes score play -e 'note("c3 e3 g3").prog("10prg099.krz:0x90c9")'`,
    ],
  },
  {
    id: "repl",
    path: ["repl"],
    aliases: [["repl", "open"], ["repl", "serve"], ["repl", "url"]],
    summary: "Serve browser Phosphor/REPL UI locally or print a shareable #code=... URL",
    usage: "hobbes repl [file|-] [options]",
    positionals: [{ name: "file", required: false, description: "Optional score file or '-' for stdin" }],
    flags: [
      { name: "--code", aliases: ["-e"], type: "string", description: "Inline Hobbes score to encode into the REPL URL" },
      { name: "--port", type: "integer", min: 0, max: 65535, default: 5175, description: "Local HTTP server port (0 = ephemeral)" },
      { name: "--host", type: "string", default: "127.0.0.1", description: "Bind host" },
      { name: "--open", type: "boolean", description: "Open the REPL URL in the default browser" },
      { name: "--url-only", type: "boolean", description: "Print shareable #code=... URL and exit 0" },
      { name: "--base-url", type: "string", description: "Base URL for --url-only" },
      { name: "--ui", type: "string", enum: ["phosphor", "repl"], default: "phosphor", description: "Browser UI build to serve" },
    ],
    examples: [
      "hobbes repl track.js --url-only --json",
      `hobbes repl -e 'note("c3 g3").prog("10prg099.krz:0x90c9")' --url-only`,
    ],
  },
  {
    id: "setup.status",
    path: ["setup", "status"],
    aliases: [["setup"]],
    summary: "Inspect core bundle, WASM binary, PCM ROM, and RAM sample cache health",
    usage: "hobbes setup status [options]",
    positionals: [],
    flags: [
      { name: "--verify", type: "boolean", description: "Verify SHA-256 of PCM ROM" },
      { name: "--status", type: "boolean", deprecated: true, description: "Deprecated alias for `hobbes setup status`" },
    ],
    examples: [
      "hobbes setup status --verify --json",
    ],
  },
  {
    id: "setup.fetch",
    path: ["setup", "fetch"],
    aliases: [],
    summary: "Download & verify optional RAM sample pack (krz-samples-v1) or a single bank",
    usage: "hobbes setup fetch [options]",
    positionals: [],
    flags: [
      { name: "--samples", type: "boolean", description: "Download full RAM sample pack" },
      { name: "--bank", type: "string", description: "Download RAM samples for one specific bank" },
      { name: "--dry-run", type: "boolean", description: "Show what would be downloaded without writing to disk" },
    ],
    examples: [
      "hobbes setup fetch --bank BEST106.KRZ --dry-run --json",
      "hobbes setup fetch --samples",
    ],
  },
  {
    id: "setup.clean",
    path: ["setup", "clean"],
    aliases: [],
    summary: "Remove cached RAM samples from the local cache directory",
    usage: "hobbes setup clean [options]",
    positionals: [],
    flags: [
      { name: "--dry-run", type: "boolean", description: "Report cache directory without deleting files" },
    ],
    examples: [
      "hobbes setup clean --dry-run --json",
    ],
  },
  {
    id: "describe",
    path: ["describe"],
    aliases: [],
    summary: "Emit machine-readable JSON schema for the CLI (commands, flags, types, fields, and exit codes)",
    usage: "hobbes describe [command [subcommand]]",
    positionals: [
      { name: "command", required: false, description: "Optional command noun to filter schema" },
      { name: "subcommand", required: false, description: "Optional verb to filter schema" },
    ],
    flags: [],
    examples: [
      "hobbes describe",
      "hobbes describe score render",
    ],
  },
];

const NOUN_GROUPS = {
  patches: {
    summary: "Discover and inspect the 2,377 K2000 patches",
    subcommands: ["list", "get"],
    defaultSubcommand: "list",
    legacyFlags: {
      "--banks": "banks.list",
      "--inspect": "patches.get",
      "--list": "patches.list",
    },
  },
  banks: {
    summary: "Browse the 260 K2000 banks and RAM cache status",
    subcommands: ["list"],
    defaultSubcommand: "list",
  },
  fx: {
    summary: "Discover and inspect 47 DigiTech FX presets and 27 configurations",
    subcommands: ["presets", "configs", "get"],
    defaultSubcommand: "presets",
    legacyFlags: {
      "--configs": "fx.configs",
      "--inspect": "fx.get",
      "--list": "fx.presets",
    },
  },
  schema: {
    summary: "Introspect K2000 VAST hardware algorithms, DSP functions, sources, and DSL controls",
    subcommands: ["get"],
    defaultSubcommand: "get",
  },
  score: {
    summary: "Validate, render, or audition Hobbes scores",
    subcommands: ["validate", "render", "play"],
  },
  setup: {
    summary: "Inspect, download, or clean the K2000 core bundle and RAM sample cache",
    subcommands: ["status", "fetch", "clean"],
    defaultSubcommand: "status",
    legacyFlags: {
      "--status": "setup.status",
      "--samples": "setup.fetch",
      "--bank": "setup.fetch",
      "--clean": "setup.clean",
    },
  },
};

const COMMAND_BY_ID = new Map(COMMANDS.map((c) => [c.id, c]));

function levenshtein(a, b) {
  const m = a.length;
  const n = b.length;
  const dp = Array.from({ length: m + 1 }, () => new Array(n + 1).fill(0));
  for (let i = 0; i <= m; i++) dp[i][0] = i;
  for (let j = 0; j <= n; j++) dp[0][j] = j;
  for (let i = 1; i <= m; i++) {
    for (let j = 1; j <= n; j++) {
      dp[i][j] =
        a[i - 1] === b[j - 1]
          ? dp[i - 1][j - 1]
          : 1 + Math.min(dp[i - 1][j], dp[i][j - 1], dp[i - 1][j - 1]);
    }
  }
  return dp[m][n];
}

function suggestClosest(token, candidates, maxDist = 3) {
  const syn = FLAG_SYNONYMS[token];
  const scored = [];
  if (syn && candidates.includes(syn)) {
    scored.push({ candidate: syn, dist: 0 });
  }
  const lower = token.toLowerCase();
  for (const c of candidates) {
    if (c === syn) continue;
    const d = levenshtein(lower, c.toLowerCase());
    if (d <= maxDist) scored.push({ candidate: c, dist: d });
  }
  scored.sort((x, y) => x.dist - y.dist || x.candidate.localeCompare(y.candidate));
  return scored.slice(0, 3).map((s) => s.candidate);
}

function buildFlagLookup(command) {
  const allSpecs = [...GLOBAL_FLAGS, ...(command?.flags || [])];
  const byToken = new Map();
  const canonicalNames = [];
  for (const spec of allSpecs) {
    byToken.set(spec.name, spec);
    canonicalNames.push(spec.name);
    for (const alias of spec.aliases || []) {
      byToken.set(alias, spec);
    }
  }
  return { byToken, allSpecs, canonicalNames };
}

function allTopLevelNames() {
  const names = new Set(Object.keys(NOUN_GROUPS));
  for (const c of COMMANDS) {
    if (c.path.length === 1) names.add(c.path[0]);
    for (const a of c.aliases || []) {
      if (a.length === 1) names.add(a[0]);
    }
  }
  names.add("help");
  return [...names].sort();
}

function findCommandByTokens(t0, t1) {
  if (!t0) return null;
  if (t1 && !t1.startsWith("-")) {
    for (const c of COMMANDS) {
      if (c.path.length === 2 && c.path[0] === t0 && c.path[1] === t1) return { command: c, consumed: 2 };
      for (const a of c.aliases || []) {
        if (a.length === 2 && a[0] === t0 && a[1] === t1) return { command: c, consumed: 2 };
      }
    }
  }
  for (const c of COMMANDS) {
    if (c.path.length === 1 && c.path[0] === t0) return { command: c, consumed: 1 };
    for (const a of c.aliases || []) {
      if (a.length === 1 && a[0] === t0) return { command: c, consumed: 1 };
    }
  }
  return null;
}

function resolveLegacyDispatch(noun, restTokens) {
  const group = NOUN_GROUPS[noun];
  if (!group?.legacyFlags) return null;

  const hits = [];
  let inspectValue = null;
  for (let i = 0; i < restTokens.length; i++) {
    const tok = restTokens[i];
    if (tok === "--") break;
    const eq = tok.indexOf("=");
    const flagName = eq > 0 ? tok.slice(0, eq) : tok;
    if (flagName in group.legacyFlags) {
      hits.push({ flagName, targetId: group.legacyFlags[flagName], index: i, hasInline: eq > 0 });
      if (flagName === "--inspect") {
        inspectValue = eq > 0 ? tok.slice(eq + 1) : restTokens[i + 1];
      }
    }
  }

  if (hits.length === 0) return null;

  const uniqueTargets = [...new Set(hits.map((h) => h.targetId))];
  const isFxInspectConfig =
    noun === "fx" &&
    uniqueTargets.length === 2 &&
    uniqueTargets.includes("fx.get") &&
    uniqueTargets.includes("fx.configs");

  if (uniqueTargets.length > 1 && !isFxInspectConfig) {
    const flagList = hits.map((h) => h.flagName);
    throw usageError(
      "E_CONFLICTING_FLAGS",
      `Conflicting action flags on "hobbes ${noun}": ${flagList.join(", ")}.`,
      {
        hint: `Use explicit noun-verb subcommands instead, e.g. ${group.subcommands.map((s) => `"hobbes ${noun} ${s}"`).join(" or ")}.`,
        details: { conflictingFlags: flagList },
      },
    );
  }

  const targetId = isFxInspectConfig ? "fx.get" : uniqueTargets[0];
  const command = COMMAND_BY_ID.get(targetId);

  const rewritten = [];
  for (let i = 0; i < restTokens.length; i++) {
    const tok = restTokens[i];
    if (tok === "--") {
      rewritten.push(...restTokens.slice(i));
      break;
    }
    const eq = tok.indexOf("=");
    const flagName = eq > 0 ? tok.slice(0, eq) : tok;
    if (flagName === "--inspect") {
      if (eq < 0) {
        if (restTokens[i + 1] === undefined) {
          throw usageError("E_INVALID_FLAG", "Flag --inspect requires a value.");
        }
        i++;
      }
      continue;
    }
    if (
      (noun === "patches" && flagName === "--banks") ||
      (noun === "fx" && flagName === "--configs" && targetId === "fx.configs") ||
      (noun === "setup" && flagName === "--clean")
    ) {
      continue;
    }
    rewritten.push(tok);
  }
  if (inspectValue !== null && inspectValue !== undefined) {
    rewritten.unshift(inspectValue);
  }
  return { command, tokens: rewritten };
}

function coerceFlagValue(spec, rawVal) {
  if (spec.type === "string") {
    if (spec.enum && !spec.enum.includes(rawVal)) {
      throw usageError(
        "E_INVALID_FLAG",
        `Invalid value "${rawVal}" for ${spec.name}. Expected one of: ${spec.enum.join(", ")}.`,
        { details: { flag: spec.name, value: rawVal, allowed: spec.enum } },
      );
    }
    return rawVal;
  }
  if (spec.type === "number" || spec.type === "integer") {
    const n = Number(rawVal);
    if (!Number.isFinite(n) || (spec.type === "integer" && !Number.isInteger(n))) {
      throw usageError(
        "E_INVALID_FLAG",
        `Flag ${spec.name} requires a valid ${spec.type} (got "${rawVal}").`,
        { details: { flag: spec.name, value: rawVal, expectedType: spec.type } },
      );
    }
    if (spec.min !== undefined && n < spec.min) {
      throw usageError("E_INVALID_FLAG", `Flag ${spec.name} must be >= ${spec.min} (got ${n}).`, {
        details: { flag: spec.name, value: n, min: spec.min, max: spec.max },
      });
    }
    if (spec.max !== undefined && n > spec.max) {
      throw usageError("E_INVALID_FLAG", `Flag ${spec.name} must be <= ${spec.max} (got ${n}).`, {
        details: { flag: spec.name, value: n, min: spec.min, max: spec.max },
      });
    }
    return n;
  }
  return rawVal;
}

function normalizeEnvFormat() {
  const env = (process.env.HOBBES_FORMAT || "").trim().toLowerCase();
  if (env === "json" || env === "jsonl" || env === "text") return env;
  return "text";
}

function parseMetaFlagsOnly(action, argv, targetTokens = []) {
  let format = normalizeEnvFormat();
  let fields = null;
  for (let i = 0; i < argv.length; i++) {
    const tok = argv[i];
    if (tok === "--json") format = "json";
    else if (tok.startsWith("--json=")) {
      format = "json";
      const v = tok.slice("--json=".length).trim();
      if (v) fields = v.split(",").map((s) => s.trim()).filter(Boolean);
    } else if (tok === "--jsonl") format = "jsonl";
    else if (tok === "--format" && argv[i + 1]) {
      format = coerceFlagValue(GLOBAL_FLAGS.find((f) => f.name === "--format"), argv[++i]);
    } else if (tok.startsWith("--format=")) {
      format = coerceFlagValue(GLOBAL_FLAGS.find((f) => f.name === "--format"), tok.slice("--format=".length));
    } else if (tok === "--fields" && argv[i + 1]) {
      fields = argv[++i].split(",").map((s) => s.trim()).filter(Boolean);
    } else if (tok.startsWith("--fields=")) {
      fields = tok.slice("--fields=".length).split(",").map((s) => s.trim()).filter(Boolean);
    }
  }
  return {
    metaAction: action,
    targetTokens,
    command: null,
    flags: {},
    positionals: [],
    format,
    fields,
  };
}

export function parseArgv(argv) {
  const hasHelp = argv.includes("--help") || argv.includes("-h");
  const hasVersion = argv.includes("--version") || argv.includes("-V");

  let firstNonFlagIdx = -1;
  for (let i = 0; i < argv.length; i++) {
    const tok = argv[i];
    if (tok === "--") break;
    if (!tok.startsWith("-")) {
      firstNonFlagIdx = i;
      break;
    }
    const eq = tok.indexOf("=");
    const flagName = eq > 0 ? tok.slice(0, eq) : tok;
    const gSpec = GLOBAL_FLAGS.find((f) => f.name === flagName || (f.aliases || []).includes(flagName));
    if (gSpec && gSpec.type !== "boolean" && eq < 0) {
      i++;
    }
  }

  if (firstNonFlagIdx < 0 && hasVersion) {
    return parseMetaFlagsOnly("version", argv);
  }
  if (firstNonFlagIdx < 0) {
    return parseMetaFlagsOnly("help", argv);
  }

  const t0 = argv[firstNonFlagIdx];
  const t1 = argv[firstNonFlagIdx + 1];

  if (t0 === "help") {
    const rest = [...argv.slice(0, firstNonFlagIdx), ...argv.slice(firstNonFlagIdx + 1)];
    const targets = [
      t1 && !t1.startsWith("-") ? t1 : null,
      argv[firstNonFlagIdx + 2] && !argv[firstNonFlagIdx + 2].startsWith("-") ? argv[firstNonFlagIdx + 2] : null,
    ].filter(Boolean);
    return parseMetaFlagsOnly("help", rest, targets);
  }

  if (hasHelp) {
    const cmdTokens = [t0];
    if (t1 && !t1.startsWith("-")) cmdTokens.push(t1);
    return parseMetaFlagsOnly("help", argv, cmdTokens);
  }

  const preTokens = argv.slice(0, firstNonFlagIdx);
  let resolved = null;
  let remainingTokens = null;

  if (t1 && !t1.startsWith("-")) {
    const two = findCommandByTokens(t0, t1);
    if (two && two.consumed === 2) {
      resolved = two.command;
      remainingTokens = [...preTokens, ...argv.slice(firstNonFlagIdx + 2)];
    }
  }

  if (!resolved && NOUN_GROUPS[t0]) {
    const afterNoun = [...preTokens, ...argv.slice(firstNonFlagIdx + 1)];
    const legacy = resolveLegacyDispatch(t0, afterNoun);
    if (legacy) {
      resolved = legacy.command;
      remainingTokens = legacy.tokens;
    }
  }

  if (!resolved && t0 === "score") {
    const validSubs = NOUN_GROUPS.score.subcommands;
    if (!t1 || t1.startsWith("-")) {
      throw usageError("E_USAGE", `Command "hobbes score" requires a subcommand (${validSubs.join(", ")}).`, {
        hint: "Try: hobbes score validate, hobbes score render, or hobbes score play.",
        details: { validSubcommands: validSubs },
      });
    }
    const suggestions = suggestClosest(t1, validSubs);
    throw usageError("E_UNKNOWN_COMMAND", `Unknown subcommand "hobbes score ${t1}".`, {
      hint: suggestions.length ? `Did you mean "hobbes score ${suggestions[0]}"?` : `Valid subcommands: ${validSubs.join(", ")}.`,
      details: { validSubcommands: validSubs, didYouMean: suggestions },
    });
  }

  if (!resolved) {
    const one = findCommandByTokens(t0, null);
    if (one) {
      if (
        NOUN_GROUPS[t0] &&
        t1 &&
        !t1.startsWith("-") &&
        (one.command.positionals || []).length === 0
      ) {
        const validSubs = NOUN_GROUPS[t0].subcommands;
        const suggestions = suggestClosest(t1, validSubs);
        throw usageError("E_UNKNOWN_COMMAND", `Unknown subcommand "hobbes ${t0} ${t1}".`, {
          hint: suggestions.length
            ? `Did you mean "hobbes ${t0} ${suggestions[0]}"?`
            : `Valid subcommands for "${t0}": ${validSubs.join(", ")}.`,
          details: { validSubcommands: validSubs, didYouMean: suggestions },
        });
      }
      resolved = one.command;
      remainingTokens = [...preTokens, ...argv.slice(firstNonFlagIdx + 1)];
    }
  }

  if (!resolved) {
    const valid = allTopLevelNames();
    const suggestions = suggestClosest(t0, valid);
    throw usageError("E_UNKNOWN_COMMAND", `Unknown command "${t0}".`, {
      hint: suggestions.length
        ? `Did you mean "hobbes ${suggestions[0]}"? Run "hobbes --help" for all commands.`
        : 'Run "hobbes --help" or "hobbes describe" to list all commands.',
      details: { validCommands: valid, didYouMean: suggestions },
    });
  }

  return parseCommandFlags(resolved, remainingTokens, t0 === "repl" && t1 === "url");
}

function parseCommandFlags(command, tokens, forceUrlOnly = false) {
  const { byToken, canonicalNames } = buildFlagLookup(command);
  const flags = {};
  const positionals = [];
  let explicitFormat = null;
  let jsonInlineFields = null;

  for (let i = 0; i < tokens.length; i++) {
    const tok = tokens[i];
    if (tok === "--") {
      positionals.push(...tokens.slice(i + 1));
      break;
    }
    if (!tok.startsWith("-") || tok === "-") {
      positionals.push(tok);
      continue;
    }

    const eq = tok.indexOf("=");
    const rawName = eq > 0 ? tok.slice(0, eq) : tok;
    const inlineVal = eq > 0 ? tok.slice(eq + 1) : null;
    const spec = byToken.get(rawName);

    if (!spec) {
      const suggestions = suggestClosest(rawName, canonicalNames);
      throw usageError("E_UNKNOWN_FLAG", `Unknown flag "${rawName}" for "hobbes ${command.path.join(" ")}".`, {
        hint: suggestions.length
          ? `Did you mean "${suggestions[0]}"? Run "hobbes ${command.path.join(" ")} --help" for valid flags.`
          : `Run "hobbes ${command.path.join(" ")} --help" or "hobbes describe ${command.path.join(" ")}" for valid flags.`,
        details: {
          command: command.path.join(" "),
          flag: rawName,
          didYouMean: suggestions,
          validFlags: canonicalNames.filter((n) => !["--help", "--version"].includes(n)),
        },
      });
    }

    if (spec.name === "--json" && inlineVal !== null) {
      if (explicitFormat && explicitFormat !== "json") {
        throw usageError("E_CONFLICTING_FLAGS", "Cannot combine --json with another --format/--jsonl flag.");
      }
      explicitFormat = "json";
      if (inlineVal.trim()) {
        jsonInlineFields = inlineVal.split(",").map((s) => s.trim()).filter(Boolean);
      }
      flags["--json"] = true;
      continue;
    }

    if (spec.type === "boolean") {
      if (inlineVal !== null) {
        if (inlineVal === "true" || inlineVal === "1") flags[spec.name] = true;
        else if (inlineVal === "false" || inlineVal === "0") flags[spec.name] = false;
        else {
          throw usageError("E_INVALID_FLAG", `Boolean flag ${spec.name} does not accept value "${inlineVal}".`);
        }
      } else {
        flags[spec.name] = true;
      }
      if (spec.name === "--json") {
        if (explicitFormat && explicitFormat !== "json") {
          throw usageError("E_CONFLICTING_FLAGS", "Cannot combine --json with --jsonl or --format.");
        }
        explicitFormat = "json";
      }
      if (spec.name === "--jsonl") {
        if (explicitFormat && explicitFormat !== "jsonl") {
          throw usageError("E_CONFLICTING_FLAGS", "Cannot combine --jsonl with --json or --format.");
        }
        explicitFormat = "jsonl";
      }
      continue;
    }

    let rawVal = inlineVal;
    if (rawVal === null) {
      if (i + 1 >= tokens.length) {
        throw usageError("E_INVALID_FLAG", `Flag ${spec.name} requires a value.`, {
          details: { flag: spec.name, expectedType: spec.type },
        });
      }
      rawVal = tokens[++i];
    }

    const val = coerceFlagValue(spec, rawVal);
    flags[spec.name] = val;
    if (spec.name === "--format") {
      if (explicitFormat && explicitFormat !== val) {
        throw usageError("E_CONFLICTING_FLAGS", `Conflicting format flags: --format ${val} vs --${explicitFormat}.`);
      }
      explicitFormat = val;
    }
  }

  if (forceUrlOnly) flags["--url-only"] = true;

  const maxPos = (command.positionals || []).length;
  if (positionals.length > maxPos) {
    throw usageError(
      "E_UNEXPECTED_ARG",
      `Unexpected extra argument "${positionals[maxPos]}" for "hobbes ${command.path.join(" ")}".`,
      {
        hint: `Usage: ${command.usage}`,
        details: { unexpected: positionals.slice(maxPos), usage: command.usage },
      },
    );
  }
  for (let idx = 0; idx < maxPos; idx++) {
    const pSpec = command.positionals[idx];
    if (pSpec.required && positionals[idx] === undefined) {
      throw usageError("E_USAGE", `Missing required argument <${pSpec.name}> for "hobbes ${command.path.join(" ")}".`, {
        hint: `Usage: ${command.usage}`,
      });
    }
  }

  if (flags["--rom-only"] && flags["--ram-only"]) {
    throw usageError("E_CONFLICTING_FLAGS", "Cannot combine --rom-only and --ram-only.");
  }
  if (flags["--code"] !== undefined && positionals.length > 0) {
    throw usageError(
      "E_CONFLICTING_FLAGS",
      "Cannot pass both inline -e/--code and a positional file argument.",
      { hint: "Use either `-e '<code>'` OR `<file>` / `'-'` (stdin), not both." },
    );
  }
  if (flags["--metrics-only"] && (flags["--out"] || flags["--stems"])) {
    throw usageError("E_CONFLICTING_FLAGS", "Cannot combine --metrics-only with --out/-o or --stems.");
  }
  if (flags["--samples"] && flags["--bank"]) {
    throw usageError("E_CONFLICTING_FLAGS", "Cannot combine --samples (full pack) with --bank <name>.");
  }

  let fields = null;
  if (flags["--fields"]) {
    fields = String(flags["--fields"])
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    if (fields.length === 0) {
      throw usageError("E_INVALID_FLAG", "Flag --fields requires at least one field name.");
    }
  } else if (jsonInlineFields) {
    fields = jsonInlineFields;
  }

  const format =
    explicitFormat ||
    (command.id === "describe" ? "json" : fields ? "json" : normalizeEnvFormat());

  return {
    metaAction: null,
    targetTokens: [],
    command,
    flags,
    positionals,
    format,
    fields,
  };
}

export function describeCli(targetTokens = []) {
  const serializeFlag = (f) => ({
    name: f.name,
    ...(f.aliases?.length ? { aliases: f.aliases } : {}),
    type: f.type,
    ...(f.enum ? { enum: f.enum } : {}),
    ...(f.min !== undefined ? { min: f.min } : {}),
    ...(f.max !== undefined ? { max: f.max } : {}),
    ...(f.default !== undefined ? { default: f.default } : {}),
    ...(f.deprecated ? { deprecated: true } : {}),
    description: f.description,
  });

  const serializeCmd = (c) => ({
    id: c.id,
    command: `hobbes ${c.path.join(" ")}`,
    path: c.path,
    aliases: (c.aliases || []).map((a) => `hobbes ${a.join(" ")}`),
    summary: c.summary,
    usage: c.usage,
    positionals: c.positionals || [],
    flags: (c.flags || []).filter((f) => !f.deprecated).map(serializeFlag),
    ...(c.listKey ? { listKey: c.listKey, rowFields: c.rowFields } : {}),
    ...(c.topFields ? { topFields: c.topFields } : {}),
    examples: c.examples || [],
  });

  if (targetTokens.length > 0) {
    const [t0, t1] = targetTokens;
    const exact = findCommandByTokens(t0, t1);
    if (exact && (exact.consumed === 2 || !NOUN_GROUPS[t0])) {
      return {
        ok: true,
        name: "k2000-hobbes",
        version: CLI_VERSION,
        command: serializeCmd(exact.command),
        globalFlags: GLOBAL_FLAGS.map(serializeFlag),
        exitCodes: EXIT_CODES,
      };
    }
    const matching = COMMANDS.filter((c) => c.path[0] === t0 && (!t1 || c.path[1] === t1));
    if (matching.length === 1) {
      return {
        ok: true,
        name: "k2000-hobbes",
        version: CLI_VERSION,
        command: serializeCmd(matching[0]),
        globalFlags: GLOBAL_FLAGS.map(serializeFlag),
        exitCodes: EXIT_CODES,
      };
    }
    if (matching.length > 1) {
      return {
        ok: true,
        name: "k2000-hobbes",
        version: CLI_VERSION,
        group: t0,
        summary: NOUN_GROUPS[t0]?.summary || "",
        commands: matching.map(serializeCmd),
        globalFlags: GLOBAL_FLAGS.map(serializeFlag),
        exitCodes: EXIT_CODES,
      };
    }
    throw usageError("E_UNKNOWN_COMMAND", `Unknown command "${targetTokens.join(" ")}".`, {
      details: { validCommands: allTopLevelNames() },
    });
  }

  return {
    ok: true,
    name: "k2000-hobbes",
    version: CLI_VERSION,
    description: "Kurzweil K2000 VAST synthesizer + Hobbes CLI (zero-Rust Node + WASM single-engine runtime)",
    commands: COMMANDS.map(serializeCmd),
    globalFlags: GLOBAL_FLAGS.map(serializeFlag),
    exitCodes: EXIT_CODES,
  };
}

export function formatHelpText(targetTokens = []) {
  if (targetTokens.length > 0) {
    const [t0, t1] = targetTokens;
    const exact = findCommandByTokens(t0, t1);
    const matching = COMMANDS.filter((c) => c.path[0] === t0 && (!t1 || c.path[1] === t1));

    if (matching.length > 1 && !t1) {
      const lines = [
        `hobbes ${t0} — ${NOUN_GROUPS[t0]?.summary || ""}`,
        "",
        "Subcommands:",
        ...matching.map((c) => `  ${c.path.join(" ").padEnd(22)} ${c.summary}`),
        "",
        `Run "hobbes ${t0} <subcommand> --help" or "hobbes describe ${t0}" for flags and JSON schema.`,
      ];
      return lines.join("\n");
    }

    const cmd = matching.length === 1 ? matching[0] : exact?.command;
    if (cmd) {
      const visibleFlags = (cmd.flags || []).filter((f) => !f.deprecated);
      const lines = [`${cmd.usage}`, "", cmd.summary];
      if ((cmd.positionals || []).length > 0) {
        lines.push("", "Arguments:");
        for (const p of cmd.positionals) {
          lines.push(`  ${(p.required ? `<${p.name}>` : `[${p.name}]`).padEnd(22)} ${p.description}`);
        }
      }
      if (visibleFlags.length > 0) {
        lines.push("", "Options:");
        for (const f of visibleFlags) {
          const label = [
            ...(f.aliases || []),
            f.name,
            f.type !== "boolean" ? (f.enum ? `<${f.enum.join("|")}>` : `<${f.type}>`) : "",
          ]
            .filter(Boolean)
            .join(", ")
            .replace(", <", " <");
          const def = f.default !== undefined ? ` (default: ${f.default})` : "";
          lines.push(`  ${label.padEnd(28)} ${f.description}${def}`);
        }
      }
      if (cmd.rowFields) {
        lines.push("", `Row fields (--fields): ${cmd.rowFields.join(", ")}`);
      }
      if ((cmd.examples || []).length > 0) {
        lines.push("", "Examples:");
        for (const ex of cmd.examples) lines.push(`  ${ex}`);
      }
      lines.push(
        "",
        "Global flags: --json, --jsonl, --format <text|json|jsonl>, --fields <a,b>, --offline, --quiet, --help",
      );
      return lines.join("\n");
    }
  }

  return [
    `hobbes v${CLI_VERSION} — Kurzweil K2000 VAST + Hobbes CLI (Node + WASM single-engine runtime)`,
    "",
    "Usage:",
    "  hobbes <noun> <verb> [options]",
    "  hobbes validate|render|play [file|-] [-e <code>] [options]",
    "",
    "Commands:",
    "  patches list [opts]         List/search 2,377 K2000 patches (1,829 ROM offline, 548 RAM)",
    "  patches get <selector>      Deep-inspect one patch (resolved VAST slots, blocks, FX)",
    "  banks list [opts]           List all 260 banks with patch counts and RAM cache status",
    "  fx presets [opts]           List 47 DigiTech K2000 factory FX presets",
    "  fx configs [opts]           List 27 DigiTech K2000 FX configurations with realtime CCs",
    "  fx get <id|name>            Inspect a DigiTech FX preset or configuration",
    "  schema get [opts]           Introspect VAST algorithms (1-31), DSP functions, sources, DSL",
    "  score validate [file|-]     Fast static + VAST compilation check (<100 ms, shortcut: validate)",
    "  score render [file|-]       Deterministic WASM render to telemetry + optional WAV (shortcut: render)",
    "  score play [file|-]         Render via WASM and audition through speakers (shortcut: play)",
    "  repl [file|-] [opts]        Serve browser Phosphor/REPL UI or print shareable #code= URL",
    "  setup status|fetch|clean    Inspect, download, or clean core bundle & RAM sample cache",
    "  describe [cmd]              Emit full machine-readable JSON schema for the CLI",
    "",
    "Global flags:",
    "  --json                      Structured JSON output (shorthand for --format json)",
    "  --jsonl                     Newline-delimited JSON (one JSON object per row for lists)",
    "  --format <text|json|jsonl>  Output format (env: HOBBES_FORMAT)",
    "  --fields <a,b,...>          Schema-validated dot-path field projection for JSON/JSONL",
    "  --quiet, -q                 Suppress non-essential stderr status lines",
    "  --offline                   Never hit network (fail with exit 3 if RAM sample missing)",
    "  --cache-dir <dir>           Override RAM sample cache directory (env: HOBBES_CACHE_DIR)",
    "  --bundle-dir <dir>          Override core bundle directory (env: KRZ_BUNDLE_DIR)",
    "  --help, -h                  Show help (add --json for machine-readable schema)",
    "  --version, -V               Print version",
    "",
    "Exit codes:",
    "  0  OK   |  1  Score / patch / health error   |  2  Usage error   |  3  Runtime / offline error",
    "",
    "Examples:",
    '  hobbes patches list --search "bass" --rom-only --json --fields id,name,algorithm',
    "  hobbes fx presets --json --fields id,name,configurationName",
    "  hobbes schema get --alg 2 --json",
    `  hobbes validate -e 'note("c3 eb3 g3").prog("10prg099.krz:0x90c9")' --json`,
    `  hobbes render -e 'note("c3 eb3 g3").prog("10prg099.krz:0x90c9")' --fail-on-health --json --fields metrics,health`,
  ].join("\n");
}

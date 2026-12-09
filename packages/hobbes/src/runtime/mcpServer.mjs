import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { createInterface } from "node:readline";
import { REPO_ROOT } from "./assetStore.mjs";
import { normalizeError } from "./errors.mjs";
import { createHobbesRuntime } from "./index.mjs";

const SERVER_INFO = {
  name: "k2000-hobbes",
  version: "0.1.0",
};

const PROTOCOL_VERSION = "2024-11-05";

function buildTools({ allowPlay = false } = {}) {
  const tools = [
    {
      name: "hobbes_patches",
      description:
        "Discover and inspect authentic Kurzweil K2000 patches (2,377 total; 1,829 ROM/synth ready offline, 548 RAM-sample) and 260 banks.",
      inputSchema: {
        type: "object",
        properties: {
          action: { type: "string", enum: ["list", "banks", "inspect"], default: "list" },
          search: { type: "string", description: "Case-insensitive substring search" },
          bank: { type: "string", description: "Filter by bank name (e.g. 10prg099.krz)" },
          alg: { type: "integer", minimum: 1, maximum: 31, description: "Filter by VAST algorithm 1..31" },
          sampleKind: { type: "string", enum: ["rom", "ram", "all"], default: "all" },
          cachedOnly: { type: "boolean" },
          minLayers: { type: "integer", minimum: 1 },
          selector: { type: "string", description: "Patch ID or name for action=inspect" },
          limit: { type: "integer", minimum: 1, maximum: 100, default: 20 },
          offset: { type: "integer", minimum: 0, default: 0 },
        },
      },
    },
    {
      name: "hobbes_fx",
      description: "List or inspect the 47 DigiTech K2000 factory FX presets and 27 FX configurations with parameter bounds and realtime CCs.",
      inputSchema: {
        type: "object",
        properties: {
          action: { type: "string", enum: ["presets", "configs", "inspect"], default: "presets" },
          search: { type: "string" },
          selector: { type: "string", description: "Preset/config ID or name for action=inspect" },
          kind: { type: "string", enum: ["preset", "config"] },
        },
      },
    },
    {
      name: "hobbes_schema",
      description: "Query K2000 VAST hardware schema: algorithms (1-31), DSP functions (66), control sources (256), FX, intonations, maps, and Hobbes DSL methods.",
      inputSchema: {
        type: "object",
        properties: {
          section: {
            type: "string",
            enum: ["summary", "algorithms", "functions", "sources", "fx", "intonations", "maps", "controls"],
            default: "summary",
          },
          alg: { type: "integer", minimum: 1, maximum: 31 },
          fn: { type: "string" },
          search: { type: "string" },
          writableOnly: { type: "boolean" },
        },
      },
    },
    {
      name: "hobbes_validate",
      description: "Statically compile and validate a Hobbes score against real K2000 VAST hardware rules (<100ms, no audio render).",
      inputSchema: {
        type: "object",
        required: ["code"],
        properties: {
          code: { type: "string" },
          mode: { type: "string", enum: ["strict", "hybrid", "compat"], default: "strict" },
          cycles: { type: "number", default: 2 },
          startCycle: { type: "number", default: 0 },
          bpm: { type: "number", minimum: 20, maximum: 300 },
          beatsPerCycle: { type: "number", default: 4 },
          solo: { type: "string" },
          mute: { type: "string" },
        },
      },
    },
    {
      name: "hobbes_render",
      description:
        "Deterministically render a Hobbes score through the real Rust/WASM K2000 VAST + DigiTech FX engine to stereo 44.1 kHz WAV, optional stems, and full WaveformMetrics + health diagnostics.",
      inputSchema: {
        type: "object",
        required: ["code"],
        properties: {
          code: { type: "string" },
          outPath: { type: "string", description: "Output WAV path (omit when metricsOnly=true)" },
          stemsDir: { type: "string", description: "Optional directory for mix + per-channel stem WAVs" },
          stemsDry: { type: "boolean", default: false },
          busStems: { type: "boolean", default: false },
          metricsOnly: { type: "boolean", default: false },
          mode: { type: "string", enum: ["strict", "hybrid", "compat"], default: "strict" },
          cycles: { type: "number", default: 2 },
          startCycle: { type: "number", default: 0 },
          tailSeconds: { type: "number", minimum: 0, maximum: 30, default: 0.75 },
          bpm: { type: "number", minimum: 20, maximum: 300 },
          beatsPerCycle: { type: "number", default: 4 },
          voiceCapacity: { type: "integer", minimum: 1, maximum: 64, default: 24 },
          solo: { type: "string" },
          mute: { type: "string" },
        },
      },
    },
    {
      name: "hobbes_setup_status",
      description: "Inspect core bundle, WASM binary, PCM ROM, and cached RAM sample pack readiness.",
      inputSchema: {
        type: "object",
        properties: {
          verify: { type: "boolean", default: false },
        },
      },
    },
    {
      name: "hobbes_repl_url",
      description: "Encode a Hobbes score into a shareable browser REPL #code= URL.",
      inputSchema: {
        type: "object",
        required: ["code"],
        properties: {
          code: { type: "string" },
          baseUrl: { type: "string" },
        },
      },
    },
  ];

  if (allowPlay) {
    tools.push({
      name: "hobbes_play",
      description: "Render a Hobbes score and audition it through the local system speakers.",
      inputSchema: {
        type: "object",
        required: ["code"],
        properties: {
          code: { type: "string" },
          mode: { type: "string", enum: ["strict", "hybrid", "compat"], default: "strict" },
          cycles: { type: "number", default: 4 },
          tailSeconds: { type: "number", default: 1.0 },
          bpm: { type: "number" },
          volume: { type: "number", minimum: 0, maximum: 2, default: 1.0 },
        },
      },
    });
  }

  return tools;
}

const RESOURCES = [
  {
    uri: "hobbes://llms.txt",
    name: "k2000-hobbes llms.txt",
    description: "Concise K2000-Hobbes agent quickstart, mandates, and reference map",
    mimeType: "text/markdown",
  },
  {
    uri: "hobbes://schema/summary",
    name: "K2000 VAST Schema Summary",
    description: "Hardware limits, counts, and Hobbes shorthand control mapping",
    mimeType: "application/json",
  },
  {
    uri: "hobbes://catalog/fx",
    name: "DigiTech Factory FX & Configs",
    description: "All 47 K2000 DigiTech factory FX presets and 27 configurations",
    mimeType: "application/json",
  },
];

function sendFrame(msg) {
  process.stdout.write(JSON.stringify(msg) + "\n");
}

function sendResult(id, result) {
  sendFrame({ jsonrpc: "2.0", id, result });
}

function sendError(id, code, message, data) {
  const err = { code, message };
  if (data !== undefined) err.data = data;
  sendFrame({ jsonrpc: "2.0", id, error: err });
}

export async function runMcpServer(opts = {}) {
  const runtime = await createHobbesRuntime({
    bundleDir: opts.bundleDir,
    cacheDir: opts.cacheDir,
    offline: opts.offline,
    evalTimeoutMs: opts.timeoutMs ?? 6000,
    isolateEval: true,
  });

  const allowPlay = Boolean(opts.allowPlay);
  const restrictPaths = Boolean(opts.restrictPaths);
  const rendersDir = resolve(opts.rendersDir || "./renders");
  const tools = buildTools({ allowPlay });

  function checkPathAllowed(p) {
    if (!restrictPaths || !p) return;
    const abs = resolve(p);
    if (!abs.startsWith(rendersDir + "/") && abs !== rendersDir) {
      throw new Error(`Output path "${abs}" is outside --renders-dir "${rendersDir}"`);
    }
  }

  async function callTool(name, args = {}) {
    switch (name) {
      case "hobbes_patches": {
        const action = args.action || "list";
        if (action === "banks") {
          return runtime.listBanks({ search: args.search, limit: args.limit ?? 50, offset: args.offset ?? 0 });
        }
        if (action === "inspect") {
          return runtime.inspectPatch(args.selector);
        }
        return runtime.listPatches({
          search: args.search,
          bank: args.bank,
          alg: args.alg,
          sampleKind: args.sampleKind,
          cachedOnly: args.cachedOnly,
          minLayers: args.minLayers,
          limit: Math.min(100, args.limit ?? 20),
          offset: args.offset ?? 0,
        });
      }
      case "hobbes_fx": {
        const action = args.action || "presets";
        if (action === "inspect") {
          return runtime.inspectFx(args.selector, { kind: args.kind });
        }
        return runtime.listFx({ kind: action === "configs" ? "configs" : "presets", search: args.search });
      }
      case "hobbes_schema":
        return runtime.getSchema({
          section: args.section || "summary",
          alg: args.alg,
          fn: args.fn,
          search: args.search,
          writableOnly: args.writableOnly,
        });
      case "hobbes_validate":
        return runtime.validate(args.code, {
          mode: args.mode ?? "strict",
          cycles: args.cycles ?? 2,
          startCycle: args.startCycle ?? 0,
          bpm: args.bpm,
          beatsPerCycle: args.beatsPerCycle ?? 4,
          solo: args.solo,
          mute: args.mute,
        });
      case "hobbes_render": {
        const outPath = args.metricsOnly
          ? null
          : args.outPath
            ? resolve(args.outPath)
            : args.stemsDir
              ? null
              : resolve(rendersDir, `hobbes-${Date.now()}.wav`);
        checkPathAllowed(outPath);
        checkPathAllowed(args.stemsDir);
        return runtime.render(args.code, {
          outPath,
          stemsDir: args.stemsDir,
          stemsDry: args.stemsDry,
          busStems: args.busStems,
          metricsOnly: Boolean(args.metricsOnly),
          mode: args.mode ?? "strict",
          cycles: args.cycles ?? 2,
          startCycle: args.startCycle ?? 0,
          tailSeconds: args.tailSeconds ?? 0.75,
          bpm: args.bpm,
          beatsPerCycle: args.beatsPerCycle ?? 4,
          voiceCapacity: args.voiceCapacity ?? 24,
          solo: args.solo,
          mute: args.mute,
        });
      }
      case "hobbes_setup_status":
        return runtime.setupStatus({ verify: Boolean(args.verify) });
      case "hobbes_repl_url":
        return runtime.encodeReplUrl(args.code, args.baseUrl);
      case "hobbes_play": {
        if (!allowPlay) throw new Error("hobbes_play is disabled unless --allow-play is passed.");
        const { tmpdir } = await import("node:os");
        const { rm } = await import("node:fs/promises");
        const wavPath = resolve(tmpdir(), `hobbes-mcp-play-${process.pid}-${Date.now()}.wav`);
        const res = await runtime.render(args.code, {
          outPath: wavPath,
          mode: args.mode ?? "strict",
          cycles: args.cycles ?? 4,
          tailSeconds: args.tailSeconds ?? 1.0,
          bpm: args.bpm,
        });
        const pb = runtime.spawnWavPlayback(wavPath, { volume: args.volume ?? 1.0 });
        try {
          await pb.done;
        } finally {
          await rm(wavPath, { force: true });
        }
        return { ok: true, played: true, player: pb.player, metrics: res.metrics, health: res.health };
      }
      default:
        throw new Error(`Unknown MCP tool: ${name}`);
    }
  }

  async function readResource(uri) {
    if (uri === "hobbes://llms.txt") {
      const p = resolve(REPO_ROOT, "docs/llms.txt");
      const text = existsSync(p)
        ? await readFile(p, "utf8")
        : "# k2000-hobbes\n\nRun hobbes schema --json and hobbes patches --list --json to explore.";
      return { contents: [{ uri, mimeType: "text/markdown", text }] };
    }
    if (uri === "hobbes://schema/summary") {
      const summary = await runtime.getSchema({ section: "summary" });
      return { contents: [{ uri, mimeType: "application/json", text: JSON.stringify(summary, null, 2) }] };
    }
    if (uri === "hobbes://catalog/fx") {
      const [presets, configs] = await Promise.all([
        runtime.listFx({ kind: "presets" }),
        runtime.listFx({ kind: "configs" }),
      ]);
      return {
        contents: [
          {
            uri,
            mimeType: "application/json",
            text: JSON.stringify({ presets: presets.presets, configs: configs.configs }, null, 2),
          },
        ],
      };
    }
    throw new Error(`Unknown resource URI: ${uri}`);
  }

  const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });

  const cleanup = async () => {
    await runtime.dispose();
    process.exit(0);
  };
  process.on("SIGINT", cleanup);
  process.on("SIGTERM", cleanup);

  for await (const line of rl) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    let req;
    try {
      req = JSON.parse(trimmed);
    } catch {
      sendError(null, -32700, "Parse error");
      continue;
    }

    const { id, method, params } = req;
    if (method === "notifications/initialized" || id === undefined) {
      continue;
    }

    try {
      if (method === "initialize") {
        sendResult(id, {
          protocolVersion: PROTOCOL_VERSION,
          capabilities: { tools: {}, resources: {} },
          serverInfo: SERVER_INFO,
        });
      } else if (method === "ping") {
        sendResult(id, {});
      } else if (method === "tools/list") {
        sendResult(id, { tools });
      } else if (method === "tools/call") {
        try {
          const data = await callTool(params?.name, params?.arguments || {});
          sendResult(id, {
            content: [{ type: "text", text: JSON.stringify(data) }],
          });
        } catch (err) {
          const norm = normalizeError(err);
          sendResult(id, {
            isError: true,
            content: [
              {
                type: "text",
                text: JSON.stringify({
                  ok: false,
                  error: norm.toJSON(),
                  ...(norm.details?.errors ? { errors: norm.details.errors } : {}),
                }),
              },
            ],
          });
        }
      } else if (method === "resources/list") {
        sendResult(id, { resources: RESOURCES });
      } else if (method === "resources/read") {
        const res = await readResource(params?.uri);
        sendResult(id, res);
      } else {
        sendError(id, -32601, `Method not found: ${method}`);
      }
    } catch (err) {
      sendError(id, -32603, String(err?.message || err));
    }
  }

  await runtime.dispose();
}

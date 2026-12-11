#!/usr/bin/env node
import { existsSync, watch } from "node:fs";
import { readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import {
  CLI_VERSION,
  describeCli,
  formatHelpText,
  parseArgv,
} from "../packages/hobbes/src/runtime/cliSpec.mjs";
import { normalizeError, scoreError, usageError } from "../packages/hobbes/src/runtime/errors.mjs";
import { createHobbesRuntime } from "../packages/hobbes/src/runtime/index.mjs";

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

function projectJson(data, fields, command = null) {
  if (!fields || fields.length === 0) return data;

  const listKey =
    command?.listKey ||
    ["patches", "banks", "presets", "configs"].find((k) => Array.isArray(data?.[k]));
  const schemaRowFields = command?.rowFields || null;

  if (listKey && Array.isArray(data?.[listKey])) {
    const rows = data[listKey];
    if (rows.length > 0) {
      const sampleRow = rows[0];
      const allInRow = fields.every((f) => getDotPath(sampleRow, f).found);
      if (allInRow) {
        return rows.map((row) => {
          const out = {};
          for (const f of fields) setDotPath(out, f, getDotPath(row, f).value);
          return out;
        });
      }
    } else if (schemaRowFields) {
      const allKnownRowFields = fields.every((f) => schemaRowFields.includes(f.split(".")[0]));
      if (allKnownRowFields) {
        return [];
      }
    }
  }

  const out = {};
  const available = Object.keys(data || {});
  const rowKeys =
    schemaRowFields ||
    (listKey && Array.isArray(data?.[listKey]) && data[listKey][0] ? Object.keys(data[listKey][0]) : []);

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

function emitStructured(data, { format, fields, command = null }) {
  if (format === "jsonl") {
    const listKey = command?.listKey;
    if (listKey && Array.isArray(data?.[listKey])) {
      const rows = fields ? projectJson(data, fields, command) : data[listKey];
      const items = Array.isArray(rows) ? rows : [rows];
      for (const item of items) {
        process.stdout.write(JSON.stringify(item) + "\n");
      }
      return;
    }
    const projected = projectJson(data, fields, command);
    if (Array.isArray(projected)) {
      for (const item of projected) {
        process.stdout.write(JSON.stringify(item) + "\n");
      }
    } else {
      process.stdout.write(JSON.stringify(projected) + "\n");
    }
    return;
  }

  const projected = projectJson(data, fields, command);
  process.stdout.write(JSON.stringify(projected, null, 2) + "\n");
}

async function readSourceInput(fileArg, inlineCode) {
  if (inlineCode !== undefined) {
    if (!String(inlineCode).trim()) {
      throw usageError("E_CODE_EMPTY", "Inline -e/--code score was empty.");
    }
    return { code: String(inlineCode), sourceName: "inline" };
  }
  if (!fileArg) {
    throw usageError(
      "E_USAGE",
      "Missing score input (pass a file path, '-' for stdin, or -e/--code '<code>').",
    );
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

function detectWantedFormat(argv) {
  if (argv.includes("--jsonl")) return "jsonl";
  if (argv.includes("--json") || argv.some((a) => a.startsWith("--json="))) return "json";
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--format" && argv[i + 1]) return argv[i + 1];
    if (argv[i].startsWith("--format=")) return argv[i].slice("--format=".length);
  }
  const env = (process.env.HOBBES_FORMAT || "").trim().toLowerCase();
  if (env === "json" || env === "jsonl") return env;
  return "text";
}

async function main() {
  const parsed = parseArgv(process.argv.slice(2));
  const { metaAction, targetTokens, command, flags, positionals, format, fields } = parsed;
  const isStructured = format === "json" || format === "jsonl";
  const quiet = Boolean(flags["--quiet"]);

  if (metaAction === "version") {
    const payload = { ok: true, name: "k2000-hobbes", version: CLI_VERSION, node: process.version };
    if (isStructured) emitStructured(payload, { format, fields });
    else process.stdout.write(`k2000-hobbes ${CLI_VERSION}\n`);
    return 0;
  }

  if (metaAction === "help") {
    if (isStructured) {
      emitStructured(describeCli(targetTokens), { format, fields });
    } else {
      process.stdout.write(formatHelpText(targetTokens) + "\n");
    }
    return 0;
  }

  if (command.id === "describe") {
    const desc = describeCli(positionals);
    if (format === "text") {
      process.stdout.write(formatHelpText(positionals) + "\n");
    } else {
      emitStructured(desc, { format, fields, command });
    }
    return 0;
  }

  const runtime = await createHobbesRuntime({
    bundleDir: flags["--bundle-dir"],
    cacheDir: flags["--cache-dir"],
    samplesBaseUrl: flags["--samples-url"],
    offline: Boolean(flags["--offline"]),
    engine: flags["--native"] ? "native" : flags["--engine"] || "wasm",
    isolateEval: Boolean(flags["--sandbox"]),
    evalTimeoutMs: flags["--timeout-ms"] ?? 6000,
  });

  try {
    if (command.id === "patches.get") {
      const res = await runtime.inspectPatch(positionals[0]);
      if (isStructured) {
        emitStructured(res, { format, fields, command });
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

    if (command.id === "banks.list") {
      const res = await runtime.listBanks({
        search: flags["--search"],
        limit: flags["--limit"] ?? 50,
        offset: flags["--offset"] ?? 0,
      });
      if (isStructured) {
        emitStructured(res, { format, fields, command });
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

    if (command.id === "patches.list") {
      const sampleKind = flags["--rom-only"] ? "rom" : flags["--ram-only"] ? "ram" : "all";
      const res = await runtime.listPatches({
        search: flags["--search"],
        bank: flags["--bank"],
        alg: flags["--alg"],
        sampleKind,
        cachedOnly: Boolean(flags["--cached-only"]),
        minLayers: flags["--min-layers"],
        limit: flags["--limit"] ?? 25,
        offset: flags["--offset"] ?? 0,
      });
      if (isStructured) {
        emitStructured(res, { format, fields, command });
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

    if (command.id === "fx.get") {
      const kind = flags["--kind"] || (flags["--configs"] ? "config" : null);
      const res = await runtime.inspectFx(positionals[0], { kind });
      if (isStructured) {
        emitStructured(res, { format, fields, command });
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

    if (command.id === "fx.configs" || command.id === "fx.presets") {
      const kind = command.id === "fx.configs" ? "configs" : "presets";
      const res = await runtime.listFx({ kind, search: flags["--search"] });
      if (isStructured) {
        emitStructured(res, { format, fields, command });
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

    if (command.id === "schema.get") {
      const res = await runtime.getSchema({
        section: flags["--section"] || "summary",
        alg: flags["--alg"],
        fn: flags["--fn"],
        search: flags["--search"],
        writableOnly: Boolean(flags["--writable-only"]),
      });
      if (isStructured) {
        emitStructured(res, { format, fields, command });
      } else {
        process.stdout.write(JSON.stringify(res, null, 2) + "\n");
      }
      return 0;
    }

    if (command.id === "score.validate") {
      const { code } = await readSourceInput(positionals[0], flags["--code"]);
      const res = await runtime.validate(code, {
        mode: flags["--mode"] || "strict",
        cycles: flags["--cycles"] ?? 2,
        startCycle: flags["--start-cycle"] ?? 0,
        bpm: flags["--bpm"],
        beatsPerCycle: flags["--beats-per-cycle"] ?? 4,
        solo: flags["--solo"],
        mute: flags["--mute"],
        planOut: flags["--plan-out"],
        songOut: flags["--song-out"],
      });
      if (isStructured) {
        if (res.ok) {
          emitStructured(res, { format, fields, command });
        } else {
          const first = res.errors?.[0] || { code: "E_EVAL_RUNTIME", message: "Validation failed." };
          emitStructured(
            {
              ...res,
              exitCode: 1,
              error: first,
            },
            { format, fields, command },
          );
        }
      } else if (res.ok) {
        process.stdout.write(
          `OK (${res.mode}) — ${res.bpm} BPM, ${res.cycles} cycles (${Number(res.durationSec ?? res.summary?.durationSec ?? 0).toFixed(2)}s), ` +
            `${res.summary.channelCount} ch, ${res.summary.eventCount} events\n`,
        );
        for (const w of res.warnings) {
          process.stderr.write(`warn [${w.code || "warning"}]: ${w.message}\n`);
        }
      } else {
        for (const e of res.errors) {
          process.stderr.write(`error [${e.code}]: ${e.message}\n`);
          if (e.hint) process.stderr.write(`  hint: ${e.hint}\n`);
          if (e.details?.candidates?.length) {
            process.stderr.write(
              `  candidates: ${e.details.candidates.slice(0, 6).map((c) => `${c.id} (${c.name})`).join(", ")}\n`,
            );
          }
        }
      }
      return res.ok ? 0 : 1;
    }

    if (command.id === "score.render") {
      const { code } = await readSourceInput(positionals[0], flags["--code"]);
      const stemsDir = flags["--stems"] || null;
      const outPath = flags["--out"] || null;
      // No surprise disk writes: default to in-memory metrics/health unless -o/--out or --stems is provided.
      const metricsOnly = Boolean(flags["--metrics-only"]) || (!outPath && !stemsDir);

      const res = await runtime.render(code, {
        outPath,
        stemsDir,
        stemsDry: Boolean(flags["--stems-dry"]),
        busStems: Boolean(flags["--bus-stems"]),
        metricsOnly,
        mode: flags["--mode"] || "strict",
        cycles: flags["--cycles"] ?? 2,
        startCycle: flags["--start-cycle"] ?? 0,
        tailSeconds: flags["--tail"] ?? 0.75,
        solo: flags["--solo"],
        mute: flags["--mute"],
        bpm: flags["--bpm"],
        beatsPerCycle: flags["--beats-per-cycle"] ?? 4,
        voiceCapacity: flags["--voices"] ?? 24,
        planOut: flags["--plan-out"],
        engine: flags["--native"] ? "native" : flags["--engine"] || "wasm",
      });

      const healthFailed = Boolean(flags["--fail-on-health"]) && !res.health?.ok;
      const payload = healthFailed
        ? {
            ...res,
            ok: false,
            exitCode: 1,
            wroteWav: Boolean(res.outPath || (res.stems && res.stems.length > 0)),
            error: {
              code: "E_AUDIO_HEALTH",
              message: `Rendered audio failed health checks: ${(res.health?.issues || []).join("; ")}`,
              hint: "Adjust .level(), .cutoff(), .alg(), or patch selection and re-render.",
              details: { health: res.health },
            },
          }
        : {
            ...res,
            wroteWav: Boolean(res.outPath || (res.stems && res.stems.length > 0)),
          };

      if (isStructured) {
        emitStructured(payload, { format, fields, command });
      } else {
        const m = res.metrics;
        process.stdout.write(
          `Rendered (${res.engine}) in ${res.renderTimeMs} ms (${res.realtimeFactor}x realtime)\n` +
            (res.outPath
              ? `  WAV: ${res.outPath} (${res.outBytes} bytes)\n`
              : !stemsDir && !flags["--metrics-only"]
                ? "  WAV: (in-memory metrics only; pass -o <path.wav> to write audio)\n"
                : "") +
            `  Duration: ${m.durationSec.toFixed(2)}s | RMS L/R: ${m.rmsLeftDB.toFixed(1)} / ${m.rmsRightDB.toFixed(1)} dBFS | ` +
            `Peak: ${Math.max(m.peakLeft, m.peakRight).toFixed(4)} | Health: ${res.health.ok ? "OK" : res.health.issues.join("; ")}\n`,
        );
        if (res.stems.length > 0) {
          process.stdout.write(`  Stems: ${res.stems.length} files written to ${resolve(stemsDir)}\n`);
        }
      }
      return healthFailed ? 1 : 0;
    }

    if (command.id === "score.play") {
      const fileArg = positionals[0];
      const inlineCode = flags["--code"];
      const isWatch = Boolean(flags["--watch"]);
      const isLoop = Boolean(flags["--loop"]);
      const volume = flags["--volume"] ?? 1.0;
      const keepWav = flags["--keep-wav"] ? resolve(flags["--keep-wav"]) : null;
      if (isWatch && (fileArg === "-" || inlineCode !== undefined || !fileArg)) {
        throw usageError("E_INVALID_FLAG", "--watch requires a file path, not stdin '-' or -e/--code.");
      }

      runtime.detectAudioPlayer(volume);

      const renderOptsBase = {
        mode: flags["--mode"] || "strict",
        cycles: flags["--cycles"] ?? 4,
        tailSeconds: flags["--tail"] ?? 1.0,
        solo: flags["--solo"],
        mute: flags["--mute"],
        bpm: flags["--bpm"],
        beatsPerCycle: flags["--beats-per-cycle"] ?? 4,
        voiceCapacity: flags["--voices"] ?? 24,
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
        const { code } = await readSourceInput(fileArg, inlineCode);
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
        if (!quiet && !isStructured) {
          process.stderr.write(
            `Playing (${res.metrics.durationSec.toFixed(2)}s, rendered in ${res.renderTimeMs} ms)...\n`,
          );
        }
        do {
          activePlayback = runtime.spawnWavPlayback(wavPath, { volume });
          await activePlayback.done;
        } while (isLoop && !stopping);

        if (!keepWav) await rm(wavPath, { force: true }).catch(() => {});
        if (isStructured) {
          emitStructured({ ok: true, played: true, player: activePlayback.player, ...res }, { format, fields, command });
        }
      }
      return 0;
    }

    if (command.id === "repl") {
      let code = null;
      if (positionals[0] || flags["--code"] !== undefined) {
        code = (await readSourceInput(positionals[0], flags["--code"])).code;
      }
      const port = flags["--port"] ?? 5175;
      const host = flags["--host"] || "127.0.0.1";
      const baseUrl = flags["--base-url"] || `http://${host}:${port}/`;

      if (flags["--url-only"]) {
        const enc = runtime.encodeReplUrl(code, baseUrl);
        if (isStructured) {
          emitStructured({ ok: true, host, port, ...enc }, { format, fields, command });
        } else {
          process.stdout.write(enc.url + "\n");
        }
        return 0;
      }

      const srv = await runtime.startReplServer({ host, port, code });
      if (flags["--open"]) runtime.openBrowserUrl(srv.url);
      if (isStructured) {
        emitStructured(
          {
            ok: true,
            url: srv.url,
            host: srv.host,
            port: srv.port,
            codeEncoding: srv.codeEncoding,
            codeBytes: srv.codeBytes,
          },
          { format, fields, command },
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

    if (command.id === "setup.clean") {
      if (flags["--dry-run"]) {
        const res = {
          ok: true,
          dryRun: true,
          cacheDir: runtime.assetStore.cacheDir,
          wouldDelete: existsSync(runtime.assetStore.cacheDir),
        };
        if (isStructured) emitStructured(res, { format, fields, command });
        else process.stdout.write(`[dry-run] Would remove cache directory: ${res.cacheDir}\n`);
        return 0;
      }
      const res = await runtime.cleanCache();
      if (isStructured) emitStructured(res, { format, fields, command });
      else process.stdout.write(`Cache cleaned (${res.cacheDir})\n`);
      return 0;
    }

    if (command.id === "setup.fetch") {
      if (!flags["--samples"] && !flags["--bank"]) {
        throw usageError("E_USAGE", "Specify either --samples (full RAM pack) or --bank <name>.");
      }
      if (flags["--dry-run"]) {
        const status = await runtime.setupStatus();
        const res = {
          ok: true,
          dryRun: true,
          target: flags["--bank"] ? { bank: flags["--bank"] } : { pack: "krz-samples-v1" },
          cacheDir: runtime.assetStore.cacheDir,
          samples: status.samples,
        };
        if (isStructured) emitStructured(res, { format, fields, command });
        else process.stdout.write(`[dry-run] Would fetch ${flags["--bank"] || "krz-samples-v1"} into ${res.cacheDir}\n`);
        return 0;
      }
      const res = await runtime.fetchSamples({ bank: flags["--bank"] || null });
      if (isStructured) emitStructured(res, { format, fields, command });
      else process.stdout.write(`Downloaded ${res.downloaded.length} sample archive(s) to ${runtime.assetStore.cacheDir}\n`);
      return 0;
    }

    if (command.id === "setup.status") {
      const res = await runtime.setupStatus({ verify: Boolean(flags["--verify"]) });
      if (isStructured) {
        emitStructured(res, { format, fields, command });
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

    throw scoreError("E_INTERNAL", `Unhandled command "${command.id}".`);
  } finally {
    await runtime.dispose();
  }
}

main()
  .then((code) => process.exit(code ?? 0))
  .catch((err) => {
    const norm = normalizeError(err);
    const fmt = detectWantedFormat(process.argv.slice(2));
    if (fmt === "json" || fmt === "jsonl") {
      const payload = {
        ok: false,
        exitCode: norm.exitCode || 1,
        error: norm.toJSON(),
        ...(norm.details?.errors ? { errors: norm.details.errors } : {}),
      };
      process.stdout.write(
        (fmt === "jsonl" ? JSON.stringify(payload) : JSON.stringify(payload, null, 2)) + "\n",
      );
    } else {
      process.stderr.write(`error [${norm.code}]: ${norm.message}\n`);
      if (norm.hint) process.stderr.write(`  hint: ${norm.hint}\n`);
      if (norm.details?.candidates?.length) {
        process.stderr.write(
          `  candidates: ${norm.details.candidates.slice(0, 6).map((c) => `${c.id} (${c.name})`).join(", ")}\n`,
        );
      }
    }
    process.exit(norm.exitCode || 1);
  });

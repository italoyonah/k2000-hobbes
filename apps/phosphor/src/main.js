import * as strudelCore from "@strudel/core";
import * as strudelMini from "@strudel/mini";
import * as strudelTonal from "@strudel/tonal";
import * as strudelWebaudio from "@strudel/webaudio";
import { StrudelMirror, highlightExtension } from "@strudel/codemirror";
import { autocompletion } from "@codemirror/autocomplete";
import { Prec, StateEffect } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import {
  compileHobbes,
  createHobbesCompletionSource,
  hobbesTranspiler,
  lanesOf,
  registerHobbesControls,
  registerHobbesTranspilerPlugin,
} from "@krz/hobbes";
import { parseMidiNote } from "../../repl/src/k2000Backend.js";
import { PhosphorBackend } from "./backend.js";
import { createSurface } from "./surface.js";
import { createLight } from "./light.js";
import { createCooling } from "./cooling.js";
import { createBardo, CP1919 } from "./bardo.js";
import { createControlDriver } from "./controls.js";
import { nocturneExtension, scanLanes } from "./theme.js";
import { LANE_SPECTRA, SODIUM, EMBER, WHITE, JEV_LIGHT } from "./palette.js";
import { PRESETS, START_CODE } from "./start.js";

registerHobbesControls();
registerHobbesTranspilerPlugin();

const FONT = 'Menlo, "DejaVu Sans Mono", ui-monospace, monospace';
const FONT_SIZE = 16;
const PARAMS = new URLSearchParams(location.search);
const MANUAL = PARAMS.has("manual"); // tests: frames only advance through __phos.advance()
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches || new URLSearchParams(location.search).has("nobardo");

const elEditor = document.getElementById("editor");
const elCanvas = document.getElementById("phosphor");
const elStatus = document.getElementById("status");
const elPlay = document.getElementById("btn-play");
const elStop = document.getElementById("btn-stop");
const elModes = [...document.querySelectorAll("[data-mode]")];
const elPresets = [...document.querySelectorAll("[data-preset]")];
document.documentElement.style.setProperty("--cp1919", `${CP1919}s`);

// Pre-warm immediately: WASM + PCM ROM bytes, gzipped schema, manifest.
const backend = new PhosphorBackend();
const backendReady = backend.prewarm();

let mode = "strict";
let mirror = null;
let latestCompile = null;
let evalError = "";
let playing = false;
let releasing = false;
let light = null;
let cooling = null;
let controls = null;

let routeByLocation = new Map();
const routing = { sentByChannel: {}, unrouted: 0, web: 0, noteOnLog: [] };

// ---------- status line ----------
function renderStatus() {
  const engine = { native: "NATIVE", wasm: backend.wasmNode ? "WASM K2000 · WARM" : "WASM K2000", preview: "PREVIEW" }[backend.kind] ?? backend.kind;
  const c = latestCompile?.ok ? latestCompile : null;
  const parts = [engine, mode.toUpperCase(), c ? `${Math.round(c.bpm)} BPM` : "— BPM", `K2 ${c ? c.channelMap.length : 0}`, `WEB ${c ? c.strudelLanes.length : 0}`, playing ? "PLAYING" : releasing ? "RELEASING" : "READY"];
  elStatus.textContent = parts.join(" · ");
  elStatus.title = evalError ? `${parts.join(" · ")}\n${evalError}` : "";
  if (evalError) {
    const err = document.createElement("span");
    err.className = "err";
    err.textContent = " · " + evalError.split("\n")[0];
    elStatus.appendChild(err);
  }
  document.body.classList.toggle("playing", playing);
  document.body.classList.toggle("releasing", releasing);
}

function setMode(next) {
  mode = next;
  for (const b of elModes) b.classList.toggle("active", b.dataset.mode === next);
  renderStatus();
}

// ---------- routing ----------
function buildRoutes(compiled) {
  const map = new Map();
  const effective = compiled.mode;
  const lanes = lanesOf(compiled.rootPattern).filter((l) => !l.visualOnly && !(effective === "hybrid" && !l.isHobbes));
  const byName = new Map(compiled.channelMap.map((c) => [c.name, c.channel]));
  lanes.forEach((lane, i) => {
    const channel = byName.get(lane.label) ?? compiled.channelMap[i]?.channel;
    if (channel === undefined) return;
    for (const hap of lane.pattern.queryArc(0, 16)) {
      for (const loc of hap.context?.locations ?? []) {
        const id = `${loc.start}:${loc.end}`;
        if (!map.has(id)) map.set(id, channel);
      }
    }
  });
  return map;
}

function channelOf(hap) {
  for (const loc of hap.context?.locations ?? []) {
    const ch = routeByLocation.get(`${loc.start}:${loc.end}`);
    if (ch !== undefined) return ch;
  }
  return undefined;
}

function onSchedule(hap, time, cps) {
  if (hap.context?.visualOnly) return;
  const val = hap.value;
  if (backend.kind === "native" && latestCompile?.channelMap?.length && !val?.s) return;
  if (val && typeof val === "object" && !val.s && (val.note !== undefined || val.n !== undefined)) {
    if (backend.kind === "wasm" && backend.wasmNode) {
      const midi = parseMidiNote(val.note ?? val.n);
      if (midi !== null) {
        let channel = channelOf(hap);
        if (channel === undefined) {
          routing.unrouted++;
          channel = latestCompile?.channelMap?.[0]?.channel ?? 0;
        }
        routing.sentByChannel[channel] = (routing.sentByChannel[channel] ?? 0) + 1;
        const ctx = strudelWebaudio.getAudioContext();
        const delayMs = Math.max(0, (time - ctx.currentTime) * 1000);
        const durSec = Math.max(0.03, ((hap.duration || 0.25) / Math.max(0.05, cps || 0.5)) * (val.clip ?? 0.9));
        const velocity = Math.max(0.05, Math.min(1, val.velocity ?? val.gain ?? 0.8));
        backend.triggerWasmNote({ channel, midi, velocity, durationSec: durSec, delayMs });
        light?.scheduleHap({ hap, t: time, cps, channel, midi });
        return;
      }
    }
    routing.web++;
    light?.scheduleHap({ hap, t: time, cps, channel: undefined, midi: parseMidiNote(val.note ?? val.n) });
    const previewHap = hap.withValue((v) => ({ s: "sawtooth", gain: 0.25, ...v }));
    return strudelWebaudio.webaudioOutput(previewHap, time, cps);
  }
  routing.web++;
  light?.scheduleHap({ hap, t: time, cps, channel: undefined, midi: null });
  return strudelWebaudio.webaudioOutput(hap, time, cps);
}

// ---------- audio tap (verification metering) ----------
let tapped = false;
let outputAnalyser = null; // the real signal, for transient pressure waves (orb-media.ts listen)
function tapWorklet() {
  const node = backend.wasmNode;
  if (!node || tapped) return;
  const ctx = strudelWebaudio.getAudioContext();
  outputAnalyser = ctx.createAnalyser();
  outputAnalyser.fftSize = 2048;
  outputAnalyser.smoothingTimeConstant = 0.6;
  (backend.outputNode ?? node).connect(outputAnalyser);
  const port = node.port;
  const post = port.postMessage.bind(port);
  port.postMessage = (msg, transfer) => {
    if (msg?.type === "noteOn") {
      light?.noteFired(msg.channel, msg.midi, ctx.currentTime);
      routing.noteOnLog.push({ channel: msg.channel, midi: msg.midi, velocity: msg.velocity, at: performance.now(), ctxTime: ctx.currentTime });
      if (routing.noteOnLog.length > 512) routing.noteOnLog.shift();
    }
    return transfer ? post(msg, transfer) : post(msg);
  };
  tapped = true;
}

async function meter(ms = 1500) {
  const node = backend.outputNode ?? backend.wasmNode;
  if (!node) return null;
  const ctx = strudelWebaudio.getAudioContext();
  const split = ctx.createChannelSplitter(2);
  node.connect(split);
  const sides = [0, 1].map((i) => {
    const a = ctx.createAnalyser();
    a.fftSize = 2048;
    split.connect(a, i);
    return a;
  });
  const buf = new Float32Array(2048);
  const acc = [0, 0];
  let n = 0;
  const end = performance.now() + ms;
  while (performance.now() < end) {
    sides.forEach((a, i) => {
      a.getFloatTimeDomainData(buf);
      let s = 0;
      for (const v of buf) s += v * v;
      acc[i] += s / buf.length;
    });
    n++;
    await new Promise((r) => setTimeout(r, 40));
  }
  node.disconnect(split);
  const db = (p) => (p > 0 ? 10 * Math.log10(p) : -Infinity);
  return { leftDB: db(acc[0] / n), rightDB: db(acc[1] / n), frames: n, contextState: ctx.state, currentTime: ctx.currentTime };
}

/** Resume the (pre-created) AudioContext inside a user gesture. */
function unlockAudio() {
  const ctx = strudelWebaudio.getAudioContext();
  if (ctx.state !== "running") ctx.resume().catch(() => {});
}
for (const type of ["pointerdown", "keydown"]) window.addEventListener(type, unlockAudio, { capture: true, passive: true });

function compileCode(code) {
  return compileHobbes(code, {
    catalog: backend.schema.catalog,
    vastSchema: backend.schema.vastSchema,
    effectSchema: backend.schema.effectSchema,
    mode,
    cycles: 2,
    allowHydraNoop: false,
  });
}


async function decodeHashCode() {
  const hash = location.hash || "";
  const m = /#code=([zu]):([A-Za-z0-9_-]+)/.exec(hash);
  if (!m) return null;
  try {
    const b64 = m[2].replace(/-/g, "+").replace(/_/g, "/");
    const pad = b64.length % 4 ? "=".repeat(4 - (b64.length % 4)) : "";
    const bin = atob(b64 + pad);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    if (m[1] === "u") return new TextDecoder().decode(bytes);
    const ds = new DecompressionStream("deflate-raw");
    const stream = new Blob([bytes]).stream().pipeThrough(ds);
    return await new Response(stream).text();
  } catch (err) {
    console.warn("[phosphor] failed to decode #code hash:", err);
    return null;
  }
}

let superdoughReady = false;
async function ensureSuperdough() {
  if (superdoughReady) return;
  superdoughReady = true;
  await Promise.all([
    (strudelWebaudio.initAudio ?? strudelWebaudio.initAudioOnFirstClick)().catch((e) =>
      console.warn("[phosphor] initAudio:", e),
    ),
    strudelWebaudio.registerSynthSounds(),
  ]);
}

async function boot() {
  const prebake = async () => {
    await strudelCore.evalScope(strudelCore, strudelMini, strudelTonal, strudelWebaudio, {
      k2master: () => strudelCore.silence,
      k2fx: () => strudelCore.silence,
      k2bus: () => strudelCore.silence,
      fxcc: () => strudelCore.silence,
      k2mode: (m) => {
        setMode(m);
        return strudelCore.silence;
      },
      fxv: () => strudelCore.silence,
    });
    // The context already exists (created pre-gesture to warm the K2000
    // worklet), so superdough's first-click init would never resume it (and
    // gating prebake on a mousedown stalls keyboard-only Mod-Enter). Load its
    // worklets now; unlockAudio() resumes on the first gesture.
    if (mode === "hybrid") await ensureSuperdough();
  };

  const hashCode = await decodeHashCode();
  const initialCode = hashCode || START_CODE;
  if (hashCode) for (const b of elPresets) b.classList.remove("active");

  mirror = new StrudelMirror({
    root: elEditor,
    initialCode,
    transpiler: hobbesTranspiler,
    prebake,
    bgFill: false,
    getTime: () => strudelWebaudio.getAudioContext().currentTime,
    onSchedule,
    onToggle: (started) => {
      playing = started;
      if (started) {
        releasing = false;
        backend.restoreGain();
      }
      light?.setPlaying(started);
      cooling?.setPlaying(started);
      if (started) controls?.start();
      else controls?.stop();
      renderStatus();
    },
    afterEval: () => {
      cooling?.evaluated();
      light?.evalWave();
    },
    beforeEval: async ({ code }) => {
      evalError = "";
      await backendReady;
      const compiled = await compileCode(code);
      if (!compiled.ok) {
        evalError = compiled.errors.map((e) => e.message).join("\n");
        renderStatus();
        throw new Error(evalError);
      }
      latestCompile = compiled;
      routeByLocation = buildRoutes(compiled);
      controls?.setCompiled(compiled);
      renderStatus();
      if (backend.kind === "native" && compiled.channelMap.length) {
        await backend.evalNative(code, mode);
      } else if (backend.kind === "wasm" && compiled.channelMap.length) {
        backend.restoreGain();
        await backend.applyCompiledToWasm(compiled, strudelWebaudio.getAudioContext());
        tapWorklet();
      }
    },
    onEvalError: (err) => {
      evalError = String(err?.message ?? err);
      light?.errorPulse(evalError);
      renderStatus();
    },
  });

  const view = mirror.editor;
  mirror.setFontFamily(FONT);
  mirror.setFontSize(FONT_SIZE);
  view.dispatch({
    effects: StateEffect.appendConfig.of([
      Prec.highest(nocturneExtension),
      autocompletion({ override: [createHobbesCompletionSource({ getCatalog: () => backend.schema?.catalog })] }),
      Prec.highest(
        keymap.of([
          { key: "Mod-Enter", run: () => (unlockAudio(), mirror.evaluate(), true) },
          { key: "Mod-.", run: () => (stop(), true) },
        ]),
      ),
    ]),
  });

  // ---------- light ----------
  const surface = createSurface({
    view,
    canvas: elCanvas,
    onFallback: (why) => {
      document.body.classList.add("no-light");
      document.body.classList.remove("bardo", "bardo-land");
      console.warn("[phosphor] fallback:", why);
    },
  });
  if (MANUAL) surface.setManual(true, 0);
  cooling = createCooling({ view, surface, cycleNow: () => light?.cycleNow() ?? null });
  light = createLight({
    view,
    surface,
    miniLocationsField: highlightExtension[0],
    audio: () => strudelWebaudio.getAudioContext(),
    cooling,
    analyser: () => outputAnalyser,
    onReleaseDone: () => {
      if (releasing) {
        releasing = false;
        renderStatus();
      }
    },
  });
  controls = createControlDriver({ backend, audio: () => strudelWebaudio.getAudioContext(), anchor: () => light.clockAnchor });

  // The engine warms during the Bardo: worklet booted on the suspended context,
  // starter score compiled and its patches cached.
  const warm = backendReady
    .then(() => backend.warmScore(strudelWebaudio.getAudioContext(), () => compileCode(view.state.doc.toString())))
    .catch((err) => console.warn("[phosphor] prewarm:", err))
    .finally(renderStatus);

  light.setIdleBreath(false);
  const bardo = createBardo({
    view,
    surface,
    ready: warm,
    reduced: REDUCED || surface.lost || !surface.diagnostics.available,
    onDone: () => {
      light.setIdleBreath(true);
      view.focus();
      surface.invalidate();
    },
  });
  surface.addPrePainter(bardo.prePainter);
  surface.addPainter(bardo.painter);
  surface.addPainter((ctx, geom, now) => (bardo.phase === "done" ? cooling.painter(ctx, geom, now) : {}));
  surface.addPainter((ctx, geom, now) => (bardo.phase === "done" ? light.painter(ctx, geom, now) : {}));
  surface.setMaskPainter(light.maskPainter);
  view.dispatch({
    effects: StateEffect.appendConfig.of([
      cooling.extension,
      EditorView.updateListener.of((u) => {
        if (u.docChanged) {
          light.onDocChanged(u);
          cooling.onDocChanged(u);
        }
        if (u.focusChanged || u.selectionSet || u.geometryChanged || u.viewportChanged || u.docChanged) {
          surface.invalidateEditor();
        }
      }),
    ]),
  });
  cooling.refresh();

  mirror.highlight = () => {};
  mirror.flash = () => {};

  async function stop() {
    if (playing) {
      light?.beginRelease();
      mirror.stop();
      controls.stop();
      playing = false;
      releasing = true;
      renderStatus();
      await backend.hushNative();
      return;
    }
    if (releasing) {
      releasing = false;
      light?.endRelease(true);
      renderStatus();
      await backend.hardMute(60);
      return;
    }
    mirror.stop();
    controls.stop();
    await backend.hushNative();
    renderStatus();
  }

  elPlay.onclick = () => (unlockAudio(), mirror.evaluate());
  elStop.onclick = () => stop();
  for (const b of elModes) b.onclick = () => {
    setMode(b.dataset.mode);
    if (b.dataset.mode === "hybrid") ensureSuperdough();
  };
  for (const b of elPresets) {
    b.onclick = async () => {
      const key = b.dataset.preset;
      const code = PRESETS[key];
      if (!code) return;
      for (const p of elPresets) p.classList.toggle("active", p === b);
      const wasPlaying = playing;
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: code } });
      surface.invalidateEditor();
      if (wasPlaying) {
        unlockAudio();
        // Let the updated editor paint cleanly on this frame before compiling/restarting
        await new Promise((r) => requestAnimationFrame(r));
        light?.endRelease(false);
        backend.hushWasm();
        mirror.stop();
        controls.stop();
        mirror.evaluate();
      } else {
        if (releasing) {
          releasing = false;
          light?.endRelease(true);
          renderStatus();
        }
        backend.warmScore(strudelWebaudio.getAudioContext(), () => compileCode(code)).catch(() => {});
      }
    };
  }
  setMode(mode);
  view.focus();
  renderStatus();

  window.__phos = {
    get diagnostics() {
      return surface.diagnostics;
    },
    inject: (specs, opts) => light.inject(specs, opts),
    release: (ids) => light.release(ids),
    ripple: (spec, opts) => light.ripple(spec, opts),
    manual: (on, startMs) => surface.setManual(on, startMs),
    advance: (ms, stepMs) => surface.advance(ms, stepMs),
    colors: { SODIUM, EMBER, WHITE, JEV_LIGHT, LANE_SPECTRA },
    lanes: () => scanLanes(view.state.doc),
    routing,
    routes: () => Object.fromEntries(routeByLocation),
    meter,
    crt: (options) => surface.setCrtOptions(options),
    get compiled() {
      return latestCompile && { ok: latestCompile.ok, mode: latestCompile.mode, bpm: latestCompile.bpm, channelMap: latestCompile.channelMap, ccBindings: latestCompile.ccBindings };
    },
    get backend() {
      return { kind: backend.kind, wasmReady: !!backend.wasmNode, timeline: backend.timeline, contextState: strudelWebaudio.getAudioContext().state };
    },
    get controls() {
      return controls.stats;
    },
    get bardo() {
      return { phase: bardo.phase, ...bardo.log };
    },
    skipBardo: () => bardo.skip(),
    get worklet() {
      return backend.wasmNode;
    },
    status: () => elStatus.textContent,
    mirror,
    view,
    light,
    surface,
    cooling,
    timing: () => light.timing,
    async record(ms) {
      const node = backend.outputNode ?? backend.wasmNode;
      const ctx = strudelWebaudio.getAudioContext();
      const dest = ctx.createMediaStreamDestination();
      node.connect(dest);
      const rec = new MediaRecorder(dest.stream, { mimeType: "audio/webm;codecs=opus", audioBitsPerSecond: 192000 });
      const chunks = [];
      rec.ondataavailable = (e) => e.data.size && chunks.push(e.data);
      const done = new Promise((r) => (rec.onstop = r));
      const startedEpoch = Date.now();
      rec.start();
      await new Promise((r) => setTimeout(r, ms));
      rec.stop();
      await done;
      node.disconnect(dest);
      const buf = new Uint8Array(await new Blob(chunks, { type: "audio/webm" }).arrayBuffer());
      let bin = "";
      for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
      return { base64: btoa(bin), startedEpoch };
    },
    ready: true,
  };
}

boot().catch((err) => {
  evalError = String(err?.message ?? err);
  renderStatus();
  console.error(err);
});

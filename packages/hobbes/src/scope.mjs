import * as core from "@strudel/core";
import * as tonal from "@strudel/tonal";
import { m, mini } from "@strudel/mini";
import { hobbesTranspiler } from "./vastSignals.mjs";
import {
  fxv,
  lanesOf,
  miniText,
  registerHobbesControls,
  signalBounds,
  stackTracks,
} from "./k2000Controls.mjs";

export { miniText, signalBounds };

const SIGNAL_NAMES =
  "sine cosine saw isaw tri square rand perlin sine2 cosine2 saw2 isaw2 tri2 square2 rand2".split(" ");

// Headless no-op Hydra proxy so Hydra + Strudel + Hobbes scores can render audio offline without WebGL.
function createHeadlessHydraStub(warnings, strictMode) {
  let warned = false;
  const noteHydra = () => {
    if (strictMode) {
      throw new Error(
        "Hydra visuals (initHydra / osc / shape / out) are browser visual calls; use mode: \"hybrid\" or pass allowHydraNoop: true for offline K2000 audio rendering.",
      );
    }
    if (!warned) {
      warned = true;
      warnings?.push({
        code: "hydra_headless_noop",
        message: "Hydra visual statements ignored during headless audio compilation.",
      });
    }
  };
  const chainProxy = new Proxy(function () {}, {
    apply() {
      noteHydra();
      return chainProxy;
    },
    get(_target, prop) {
      if (prop === "then") return undefined;
      return chainProxy;
    },
  });
  return {
    initHydra: async () => {
      noteHydra();
      return chainProxy;
    },
    clearHydra: () => {},
    H: (pat) => {
      const p = core.isPattern(pat) ? pat : typeof pat === "string" ? mini(pat) : core.pure(pat);
      return () => p.queryArc(0, 0)[0]?.value ?? 0;
    },
    osc: (..._a) => { noteHydra(); return chainProxy; },
    noise: (..._a) => { noteHydra(); return chainProxy; },
    voronoi: (..._a) => { noteHydra(); return chainProxy; },
    solid: (..._a) => { noteHydra(); return chainProxy; },
    gradient: (..._a) => { noteHydra(); return chainProxy; },
    src: (..._a) => { noteHydra(); return chainProxy; },
    render: (..._a) => { noteHydra(); return chainProxy; },
    speed: 1,
    o0: chainProxy,
    o1: chainProxy,
    o2: chainProxy,
    o3: chainProxy,
    s0: chainProxy,
    s1: chainProxy,
    s2: chainProxy,
    s3: chainProxy,
    a: { fft: [0, 0, 0, 0], setBins() {}, setSmooth() {}, setScale() {}, setCutoff() {}, show() {}, hide() {} },
  };
}

function buildFullStrudelScope({ state, labels, allTransforms, eachTransforms, hydraBindings, warnings, strictHydra }) {
  registerHobbesControls();
  const scope = {};

  // 1. Full upstream @strudel/core (900+ exports) and @strudel/tonal
  for (const [key, value] of Object.entries(core)) {
    if (key === "default" || key === "__esModule") continue;
    scope[key] = value;
  }
  for (const [key, value] of Object.entries(tonal)) {
    if (key === "default" || key === "__esModule") continue;
    scope[key] = value;
  }

  // 2. Track signal bounds on all continuous signals
  for (const name of SIGNAL_NAMES) {
    if (scope[name] && core.isPattern(scope[name])) {
      signalBounds.set(scope[name], name.endsWith("2") ? [-1, 1] : [0, 1]);
    }
  }

  // 3. Mini notation with miniText tracking (used for exact K2000 numeric scalar/range extraction)
  scope.m = (text, offset) => {
    const pattern = m(text, offset);
    miniText.set(pattern, text);
    return pattern;
  };
  scope.mini = (text) => {
    const pattern = mini(text);
    miniText.set(pattern, text);
    return pattern;
  };

  // 4. Multi-lane stack that preserves Hobbes lane metadata alongside Strudel stack
  scope.stack = stackTracks;

  // 5. Transport & REPL helpers matching upstream Strudel
  scope.setcps = (n) => {
    state.cps = Number(n);
    return core.silence;
  };
  scope.setCps = scope.setcps;
  scope.setcpm = (n) => {
    state.cps = Number(n) / 60;
    return core.silence;
  };
  scope.setCpm = scope.setcpm;
  scope.all = (fn) => {
    allTransforms.push(fn);
    return core.silence;
  };
  scope.each = (fn) => {
    eachTransforms.push(fn);
    return core.silence;
  };
  scope.hush = () => {
    labels.clear();
    allTransforms.length = 0;
    eachTransforms.length = 0;
    return core.silence;
  };
  scope.slider = (value) => Number(value);
  scope.sliderWithID = (_id, value) => Number(value);

  // 6. Hobbes K2000 workstation globals
  scope.fxv = fxv;
  scope.k2master = (o) => {
    Object.assign(state.master, o);
    return core.silence;
  };
  scope.k2fx = (o) => {
    Object.assign(state.fx, o);
    return core.silence;
  };
  scope.k2bus = (o) => {
    Object.assign(state.bus, o);
    return core.silence;
  };
  scope.fxcc = (cc, value) => {
    state.fxControls.push([cc, value]);
    return core.silence;
  };
  scope.k2mode = (mode) => {
    state.requestedMode = mode;
    return core.silence;
  };

  // 7. Hydra bindings (real browser @strudel/hydra or headless no-op stubs)
  const hydra = hydraBindings ?? createHeadlessHydraStub(warnings, strictHydra);
  let hydraActive = Boolean(hydraBindings);
  const origShape = scope.shape;
  const origInitHydra = hydra.initHydra;
  for (const [key, value] of Object.entries(hydra)) {
    if (key === "shape") continue;
    scope[key] = value;
  }
  scope.initHydra = async (...args) => {
    hydraActive = true;
    return origInitHydra?.(...args);
  };
  scope.shape = (...args) => {
    if (hydraActive || typeof args[0] === "function" || args.length >= 2) {
      if (typeof globalThis.shape === "function" && hydraBindings) return globalThis.shape(...args);
      if (typeof hydra.osc === "function") return hydra.osc(...args);
    }
    return origShape?.(...args);
  };

  // Expose strudelScope / samples no-op in headless mode so Strudel scripts using samples() do not crash
  if (!scope.samples) {
    scope.samples = async () => {};
  }
  scope.strudelScope = scope;

  return scope;
}

function withScopedP(labels, fn) {
  const proto = core.Pattern.prototype;
  const origP = proto.p;
  let anon = 0;
  proto.p = function (label) {
    const id = label === "$" ? "$" + anon++ : String(label);
    if (!id.startsWith("_") && !id.endsWith("_")) {
      labels.set(id, this);
    }
    return core.silence;
  };
  try {
    return fn();
  } finally {
    if (origP) proto.p = origP;
    else delete proto.p;
  }
}

function finalizeLanes(result, labels, allTransforms, eachTransforms, state) {
  let tracks;
  if (labels.size) {
    tracks = [...labels.entries()].map(([label, pat]) => {
      let current = pat;
      for (const fn of eachTransforms) current = fn(current);
      return [label, current];
    });
    if (allTransforms.length) {
      let stacked = stackTracks(Object.fromEntries(tracks));
      for (const fn of allTransforms) stacked = fn(stacked);
      state.lanes = lanesOf(stacked).map((lane, i) => ({
        ...lane,
        label: lane.label ?? "track." + (i + 1),
      }));
      state.rootPattern = stacked;
      return state;
    }
  } else if (core.isPattern(result)) {
    let current = result;
    for (const fn of eachTransforms) current = fn(current);
    for (const fn of allTransforms) current = fn(current);
    tracks = [["track", current]];
  } else {
    tracks = [];
  }

  state.lanes = tracks.flatMap(([label, pattern]) =>
    lanesOf(pattern).map((lane, i) => ({
      ...lane,
      label: lane.label ?? (i ? label + "." + (i + 1) : label),
    })),
  );
  state.rootPattern = tracks.length ? stackTracks(Object.fromEntries(tracks)) : core.silence;
  return state;
}

function transpileScore(code, { wrapAsync = false } = {}) {
  if (typeof code !== "string" || !code.trim() || code.length > 65536) {
    throw new Error("Expected 1–65536 characters of score");
  }
  const transpiled = hobbesTranspiler(code, {
    wrapAsync,
    addReturn: true,
    emitMiniLocations: true,
    emitWidgets: true,
  });
  return {
    output: transpiled.output,
    miniLocations: transpiled.miniLocations ?? [],
    widgets: transpiled.widgets ?? [],
  };
}

export function evaluateScore(code, beats = 4, options = {}) {
  const { hydraBindings = null, warnings = null, mode = "strict", allowHydraNoop = mode !== "strict" } = options;
  const state = {
    cps: 120 / (60 * beats),
    master: {},
    bus: {},
    fx: {},
    fxControls: [],
    requestedMode: null,
  };
  const labels = new Map();
  const allTransforms = [];
  const eachTransforms = [];
  const scope = buildFullStrudelScope({
    state,
    labels,
    allTransforms,
    eachTransforms,
    hydraBindings,
    warnings,
    strictHydra: mode === "strict" && !allowHydraNoop,
  });
  const { output, miniLocations, widgets } = transpileScore(code, { wrapAsync: false });
  state.miniLocations = miniLocations;
  state.widgets = widgets;
  state.scopeLocations = [];

  const keys = Object.keys(scope).filter((k) => /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(k));
  const values = keys.map((k) => scope[k]);
  const result = withScopedP(labels, () => new Function(...keys, "\"use strict\";\n" + output)(...values));
  return finalizeLanes(result, labels, allTransforms, eachTransforms, state);
}

export async function evaluateScoreAsync(code, beats = 4, options = {}) {
  const { hydraBindings = null, warnings = null, mode = "hybrid", allowHydraNoop = mode !== "strict" } = options;
  const state = {
    cps: 120 / (60 * beats),
    master: {},
    bus: {},
    fx: {},
    fxControls: [],
    requestedMode: null,
  };
  const labels = new Map();
  const allTransforms = [];
  const eachTransforms = [];
  const scope = buildFullStrudelScope({
    state,
    labels,
    allTransforms,
    eachTransforms,
    hydraBindings,
    warnings,
    strictHydra: mode === "strict" && !allowHydraNoop,
  });
  const { output, miniLocations, widgets } = transpileScore(code, { wrapAsync: true });
  state.miniLocations = miniLocations;
  state.widgets = widgets;
  state.scopeLocations = [];

  const keys = Object.keys(scope).filter((k) => /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(k));
  const values = keys.map((k) => scope[k]);

  const proto = core.Pattern.prototype;
  const origP = proto.p;
  let anon = 0;
  proto.p = function (label) {
    const id = label === "$" ? "$" + anon++ : String(label);
    if (!id.startsWith("_") && !id.endsWith("_")) {
      labels.set(id, this);
    }
    return core.silence;
  };
  let result;
  try {
    result = await new Function(...keys, "\"use strict\";\nreturn " + output)(...values);
  } finally {
    if (origP) proto.p = origP;
    else delete proto.p;
  }
  return finalizeLanes(result, labels, allTransforms, eachTransforms, state);
}

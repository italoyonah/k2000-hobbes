import { isPattern, noteToMidi, silence, stack } from "@strudel/core";
import { evaluateScore, evaluateScoreAsync } from "./scope.mjs";
import { asPattern, lowerProgram, scalar } from "./program.mjs";
import { check, choice, fxvEffects, int, keys, number, selector, visualEffect } from "./vastValidator.mjs";

const sampleRate = 44100;
const buses = ["program", "A", "B", "C", "D"];
const contexts = new WeakMap();
const setting = (lane, name) => lane.commands.findLast((command) => command.name === name)?.args[0];

const WEBAUDIO_ONLY_KEYS = new Map([
  ["lpf", "Use .cutoff(...) or .f3(\"LOPASS\", { freq: ... })"],
  ["lp", "Use .cutoff(...) or .f3(\"LOPASS\", { freq: ... })"],
  ["hpf", "Use .f3(\"HIPASS\", { freq: ... })"],
  ["hp", "Use .f3(\"HIPASS\", { freq: ... })"],
  ["bpf", "Use .alg(2).f1(\"BANDPASS FILT\", { freq: ... }) or .alg(5).f3(\"BAND2\", { freq: ... })"],
  ["bp", "Use .alg(2).f1(\"BANDPASS FILT\", { freq: ... }) or .alg(5).f3(\"BAND2\", { freq: ... })"],
  ["lpq", "Use .res(...) or a resonant Hobbes filter block"],
  ["resonance", "Use .res(...) or a resonant Hobbes filter block"],
  ["room", "Use k2fx({ mode: \"master\", preset: \"Sweet Hall\", wet: ... })"],
  ["delay", "Use k2fx({ config: \"Stereo Delay\", wet: ... })"],
  ["delaytime", "Use k2fx({ config: \"Stereo Delay\", params: { DelayTime: ... } })"],
  ["delayfeedback", "Use k2fx({ config: \"Stereo Delay\", params: { Feedback: ... } })"],
  ["crush", "Use a K2000 VAST shaper/dist/wrap block (.shape() / .wrap())"],
  ["coarse", "Use a K2000 VAST shaper/dist/wrap block (.shape() / .wrap())"],
  ["distort", "Use .f2(\"DIST\") or .f2(\"SHAPER\")"],
  ["vowel", "Use K2000 formant/twin-peaks filters (TWIN PEAKS BANDPASS / BANDPASS FILT)"],
  ["fm", "Use K2000 VAST SYNC/SW+SHP/X-AMP algorithms"],
  ["fmh", "Use K2000 VAST SYNC/SW+SHP/X-AMP algorithms"],
  ["orbit", "Use K2000 output pairs .bus(\"A\"|\"B\"|\"C\"|\"D\")"],
  ["bank", "Use .prog(\"<K2000 program>\") to select a K2000 bank/program"],
  ["phaser", "Use DigiTech K2000 FX configurations via k2fx()"],
  ["phaserdepth", "Use DigiTech K2000 FX parameters via k2fx()"],
]);

function tonic(v) {
  if (typeof v === "string" && /^[a-g][b#]?$/i.test(v)) return noteToMidi(v + "4") % 12;
  return int(v, 0, 11, "intonation tonic");
}

function allocate(lanes) {
  const used = new Set();
  for (const lane of lanes) {
    const explicit = setting(lane, "ch");
    if (explicit === undefined || lane.shadow) continue;
    lane.channel = int(explicit, 1, 16, "channel") - 1;
    used.add(lane.channel);
  }
  for (const lane of lanes) {
    if (lane.channel === undefined) {
      const index = Array.from({ length: 16 }, (_, i) => (lane.shadow ? 15 - i : i)).find(
        (i) => !used.has(i),
      );
      check(index !== undefined, "The K2000 has sixteen channels, including stereo shadow channels");
      lane.channel = index;
      used.add(index);
    }
  }
}

function inspectWebAudioKeys(lane, startCycle, endCycle) {
  const found = new Map();
  for (const call of lane.webAudioCalls ?? []) {
    if (WEBAUDIO_ONLY_KEYS.has(call.name) && !found.has(call.name)) {
      found.set(call.name, call.args?.[0]);
    }
  }
  const haps = lane.pattern.queryArc(startCycle, Math.min(endCycle, startCycle + 2));
  for (const hap of haps) {
    if (!hap.value || typeof hap.value !== "object") continue;
    for (const [k, v] of Object.entries(hap.value)) {
      if (WEBAUDIO_ONLY_KEYS.has(k) && !found.has(k)) {
        found.set(k, v);
      }
    }
  }
  return found;
}

function applyCompatMapping(lane, state, foundKeys, compatMappings, warnings) {
  if (foundKeys.has("lpf") || foundKeys.has("lp")) {
    const key = foundKeys.has("lpf") ? "lpf" : "lp";
    const val = foundKeys.get(key);
    if (typeof val === "number" && !lane.commands.some((c) => c.name === "cutoff")) {
      lane.commands = [...lane.commands, { name: "cutoff", args: [val] }];
      compatMappings.push({ lane: lane.label, from: key, to: "cutoff", value: val });
      warnings.push({
        code: "k2compat_mapping",
        message: `Compat mapped .${key}(${val}) -> .cutoff(${val}) on ${lane.label}`,
      });
    }
  }
  if (foundKeys.has("lpq") || foundKeys.has("resonance")) {
    const key = foundKeys.has("lpq") ? "lpq" : "resonance";
    const val = foundKeys.get(key);
    if (typeof val === "number" && !lane.commands.some((c) => c.name === "res")) {
      const mapped = Math.max(-24, Math.min(48, val));
      lane.commands = [...lane.commands, { name: "res", args: [mapped] }];
      compatMappings.push({ lane: lane.label, from: key, to: "res", value: mapped });
      warnings.push({
        code: "k2compat_mapping",
        message: `Compat mapped .${key}(${val}) -> .res(${mapped}) on ${lane.label}`,
      });
    }
  }
  if (foundKeys.has("room")) {
    const val = foundKeys.get("room");
    if (typeof val === "number" && !("wet" in state.fx)) {
      const wet = Math.max(0, Math.min(100, Math.round(val * 100)));
      state.fx.mode ??= "master";
      state.fx.wet = wet;
      compatMappings.push({ lane: lane.label, from: "room", to: "k2fx.wet", value: wet });
      warnings.push({
        code: "k2compat_mapping",
        message: `Compat mapped .room(${val}) -> k2fx({ wet: ${wet} }) on ${lane.label}`,
      });
    }
  }
}

function workstation(state, catalog, effectSchema, pairs, k2Lanes) {
  const master = {},
    audio = { channelOutputPairs: pairs },
    effect = {};
  const opts = keys(
    state.master,
    ["tuningCents", "transpose", "intonation", "tonic", "keySwitch", "velocityMap", "pressureMap"],
    "k2master",
  );
  if ("tuningCents" in opts) master.tuningCents = number(opts.tuningCents, -32768, 32767, "tuningCents");
  if ("transpose" in opts) master.transpose = int(opts.transpose, -127, 127, "transpose");
  if ("tonic" in opts) master.tonic = tonic(opts.tonic);
  if ("keySwitch" in opts) {
    check(typeof opts.keySwitch === "boolean", "keySwitch must be boolean");
    master.tonicKeySwitching = opts.keySwitch;
  }
  for (const [name, property, rows] of [
    ["intonation", "intonationId", catalog.intonations],
    ["velocityMap", "velocityMapId", catalog.velocityMaps],
    ["pressureMap", "pressureMapId", catalog.pressureMaps],
  ]) {
    if (name in opts) master[property] = selector(rows, opts[name], name).id;
  }
  for (const lane of k2Lanes) {
    for (const cmd of lane.commands.filter((c) => c.name === "intonation")) {
      const [v, t] = cmd.args,
        id = selector(catalog.intonations, v, "intonation").id;
      check(
        master.intonationId === undefined || master.intonationId === id,
        "All channels share one master intonation",
      );
      master.intonationId = id;
      if (t !== undefined) {
        lane.controls.push({ kind: "intonationTonic", pattern: asPattern(t), convert: tonic });
      }
    }
  }
  keys(state.bus, ["b", "c", "d"], "k2bus");
  if (Object.keys(state.bus).length) {
    audio.busFolddown = { b: true, c: true, d: true, ...state.bus };
    check(
      Object.values(audio.busFolddown).every((x) => typeof x === "boolean"),
      "Bus folddown takes boolean switches",
    );
  }
  const fx = keys(
    state.fx,
    ["mode", "preset", "effectId", "config", "wet", "bypassed", "params", "mod"],
    "k2fx",
  );
  const controls = (state.globalControls = []);
  if ("mode" in fx) effect.mode = choice(fx.mode, ["auto", "program", "setup", "master"], "effect mode");
  let config;
  if ("preset" in fx) {
    const preset = selector(catalog.factoryEffects, fx.preset, "effect preset");
    effect.presetId = preset.id;
    config = preset.configurationId;
  }
  if ("effectId" in fx) {
    check(!("preset" in fx), "Use one effect selector");
    const saved = selector(catalog.userEffects, fx.effectId, "user effect");
    effect.effectId = saved.id;
    config = saved.configurationId ?? saved.configurationID;
  }
  if ("config" in fx) {
    config = effect.configId = selector(effectSchema.configurations, fx.config, "effect configuration").id;
  }
  const spec = effectSchema.configurations.find((row) => row.id === config);
  if ("params" in fx) {
    effect.paramEdits = Object.entries(fx.params).map(([key, v]) => {
      const indexed = spec?.parameters.find((p) => String(p.index) === key);
      const matches = spec?.parameters.filter((p) => p.label.toLowerCase() === key.toLowerCase()) ?? [];
      check(indexed || matches.length < 2, "Ambiguous effect parameter " + key + ". Use its index.");
      const param = indexed ?? matches[0];
      check(param, "Unknown DigiTech parameter \"" + key + "\". Select its preset or configuration.");
      return { index: param.index, value: int(v, param.min, param.max, param.label) };
    });
  }
  if ("wet" in fx) {
    const wet = scalar(fx.wet);
    if (isPattern(wet)) {
      controls.push({ kind: "fxWetDry", pattern: wet, convert: (v) => Math.round(number(v, 0, 100, "wet")) });
    } else {
      effect.wetDryPercent = int(wet, 0, 100, "wet percent");
    }
  }
  if ("bypassed" in fx) {
    check(typeof fx.bypassed === "boolean", "bypassed must be boolean");
    effect.bypassed = fx.bypassed;
  }
  for (const [cc, v] of [...Object.entries(fx.mod ?? {}), ...state.fxControls]) {
    const data1 = int(Number(cc), 0, 127, "FX CC");
    if (spec) {
      check(spec.realtimeControllers.includes(data1), "Unavailable realtime CC " + cc + " for " + spec.name);
    }
    controls.push({
      kind: "fxController",
      data1,
      pattern: asPattern(v),
      convert: (x) => number(x, 0, 1, "FX controller"),
    });
  }
  if (spec) {
    for (const lane of k2Lanes) {
      for (const c of lane.controls) {
        if (c.kind === "fxController") {
          check(
            spec.realtimeControllers.includes(c.data1),
            "Unavailable realtime CC " + c.data1 + " for " + spec.name,
          );
        }
      }
    }
  }
  return { master, audio, ...(Object.keys(effect).length ? { effect } : {}) };
}

function tier2(plan) {
  const ops = [];
  const add = (op, payload) => ops.push({ op, ...payload });
  for (const part of plan.channels) {
    add("configure", {
      channel: part.channel,
      patch: part.patch,
      controls: { pan: part.pan, level: part.gainDB },
    });
    add("revertProgram", { channel: part.channel });
    add("setLayerMute", { channel: part.channel, mutedLayers: [] });
    for (const edit of part.programEdits) add("editProgram", { channel: part.channel, edit });
  }
  add("configureAudio", {
    ...plan.audio,
    channelOutputPairs: Object.fromEntries(
      Object.entries(plan.audio.channelOutputPairs).map(([ch, p]) => [ch, buses.indexOf(p) - 1]),
    ),
  });
  const { transpose, ...master } = plan.master;
  if (Object.keys(plan.master).length) {
    add("setMaster", { ...master, ...(transpose !== undefined ? { transposeSemitones: transpose } : {}) });
  }
  if (plan.effect) {
    const { configId, paramEdits, bypassed, ...fx } = plan.effect;
    add("setEffect", { mode: "master", ...fx, ...(bypassed !== undefined ? { bypass: bypassed } : {}) });
    if (configId !== undefined || paramEdits) {
      add("editEffect", {
        mode: fx.mode ?? "master",
        edit: {
          ...(configId !== undefined ? { configurationId: configId } : {}),
          ...(paramEdits ? { params: paramEdits } : {}),
          ...(fx.wetDryPercent !== undefined ? { wetDryPercent: fx.wetDryPercent } : {}),
        },
      });
    }
  }
  add("setTransport", { action: "start", bpm: plan.bpm });
  return ops;
}

function eventValue(control, hap, note) {
  const { kind, data1, convert } = control;
  const val = convert(hap.value);
  if (kind === "layerMute") return { kind, data3: val };
  if (kind === "fxWetDry" || kind === "intonationTonic") return { kind, data1: val };
  return {
    kind,
    ...(kind === "polyPressure" ? { data1: note } : data1 !== undefined ? { data1 } : {}),
    data2: val,
  };
}

function pitchOf(v) {
  const pitch = v.note ?? v.n ?? (v.s !== undefined ? 60 : v);
  return int(typeof pitch === "string" ? noteToMidi(pitch) : pitch, 0, 127, "MIDI note");
}

function eventsIn(state, begin, end, anchor, cps, offline, activeLanes = state.k2Lanes ?? state.lanes) {
  const visualEvents = [];
  const events = [],
    seen = new Set();
  const origin = offline ? begin : 0;
  const frame = (cycle) => anchor + Math.round(((cycle - origin) * sampleRate) / cps);
  const left = frame(begin),
    right = frame(end);
  function push(at, channel, fields, allowEnd = false) {
    if (at < left || (at >= right && !(allowEnd && at === right))) return;
    if (!["noteOn", "noteOff"].includes(fields.kind)) {
      const key = [at, channel, fields.kind, fields.data1, fields.data2, fields.data3].join("/");
      if (seen.has(key)) return;
      seen.add(key);
    }
    check(events.length < 65536, "Score window exceeds 65536 scheduled events");
    events.push({ sampleFrame: at, channel, ...fields });
  }
  function controlsDuring(controls, channel, a, b, note, onset) {
    if (b <= a) return;
    for (const control of controls) {
      for (const h of control.pattern.queryArc(a, b)) {
        if (!h.whole && !onset) continue;
        const start = h.whole ? +h.whole.begin : a;
        if (start < a && !onset) continue;
        push(frame(Math.max(a, start)), channel, eventValue(control, h, note));
      }
    }
  }
  const margin = cps / sampleRate;
  const queryBegin = Math.max(0, begin - margin);
  const queryEnd = offline ? end : end + margin;
  const initialOnset = offline || begin === 0;
  const fxOwnerChannel = activeLanes.find((l) => !l.visualOnly)?.channel ?? 0;
  controlsDuring(state.globalControls ?? [], fxOwnerChannel, queryBegin, queryEnd, undefined, initialOnset);
  for (const lane of activeLanes) {
    const fxControls = lane.controls.filter((c) => c.kind === "fxController");
    const continuous = lane.controls.filter((c) => c.kind !== "polyPressure" && c.kind !== "fxController");
    const pressure = lane.controls.filter((c) => c.kind === "polyPressure");
    controlsDuring(fxControls, fxOwnerChannel, queryBegin, queryEnd, undefined, initialOnset);
    controlsDuring(continuous, lane.channel, queryBegin, queryEnd, undefined, initialOnset);
    const laneNotes = [];
    const seenWholeNotes = new Set();
    for (const h of lane.pattern.queryArc(queryBegin, queryEnd)) {
      if (!h.whole) continue;
      const start = +h.whole.begin;
      const stop = +h.whole.end;
      const v = h.value;
      const on = frame(start);
      const visualOnly = h.context?.visualOnly;
      const note = visualOnly ? null : pitchOf(v);
      const wholeKey = `${start}/${stop}/${note ?? "v"}`;
      if (seenWholeNotes.has(wholeKey)) continue;
      seenWholeNotes.add(wholeKey);
      if (on >= left && on < right) {
        for (const cue of h.context?.cues ?? []) {
          check(visualEvents.length < 65536, "Score window exceeds 65536 visual cues");
          const effect = visualEffect(cue.effect);
          visualEvents.push({ sampleFrame: on, channel: lane.channel, ...cue, effect, note });
          if (!fxvEffects.includes(effect) && !state.customEffects.has(effect)) {
            state.customEffects.add(effect);
            state.warnings.push({ code: "custom_fxv", message: "Custom visual cue: " + effect });
          }
        }
      }
      if (visualOnly) continue;
      const gate = number(v.clip ?? v.legato ?? 1, 0.001, 16, "note gate");
      const duration = (stop - start) * gate;
      if (duration > (state.maxNoteCycles ?? 1)) state.maxNoteCycles = Math.min(16, duration);
      const off = on + Math.max(1, Math.round((duration * sampleRate) / cps));
      laneNotes.push({
        on,
        off,
        note,
        velocity: number(v.velocity ?? v.gain ?? 0.8, 0.00001, 1, "velocity"),
      });
      if (start >= queryBegin) {
        controlsDuring(fxControls, fxOwnerChannel, start, Math.min(queryEnd, start + margin), note, true);
        controlsDuring(continuous, lane.channel, start, Math.min(queryEnd, start + margin), note, true);
      }
      controlsDuring(
        pressure,
        lane.channel,
        Math.max(queryBegin, start),
        Math.min(queryEnd, start + duration),
        note,
        start >= queryBegin,
      );
    }
    laneNotes.sort((a, b) => a.on - b.on || a.note - b.note);
    const prevByPitch = new Map();
    for (const item of laneNotes) {
      const prev = prevByPitch.get(item.note);
      if (prev && prev.off > item.on && item.on > prev.on) prev.off = item.on;
      prevByPitch.set(item.note, item);
    }
    for (const item of laneNotes) {
      push(item.on, lane.channel, { kind: "noteOn", data1: item.note, data2: item.velocity });
      if (item.on >= anchor && (!offline || item.on >= left)) {
        push(
          offline ? Math.min(right, item.off) : item.off,
          lane.channel,
          { kind: "noteOff", data1: item.note, data2: 0 },
          offline,
        );
      }
    }
  }
  const rank = (kind) => (kind === "noteOff" ? 0 : kind === "noteOn" ? 2 : kind === "polyPressure" ? 3 : 1);
  return {
    scheduledEvents: events.sort((a, b) => a.sampleFrame - b.sampleFrame || rank(a.kind) - rank(b.kind)),
    visualEvents: visualEvents.sort((a, b) => a.sampleFrame - b.sampleFrame),
  };
}

export function pendingStrudelReleases(compiled, atFrame, anchorFrame) {
  const state = contexts.get(compiled);
  const at = ((atFrame - anchorFrame) * compiled.cps) / sampleRate;
  if (at < 0) return [];
  const releases = [];
  const lookback = Math.max(compiled.cps / sampleRate, state.maxNoteCycles ?? 1);
  const seenPending = new Set();
  for (const lane of state.k2Lanes ?? state.lanes) {
    for (const hap of lane.pattern.queryArc(Math.max(0, at - lookback), at + compiled.cps / sampleRate)) {
      if (!hap.whole || hap.context?.visualOnly) continue;
      const pKey = `${lane.channel}/${+hap.whole.begin}/${+hap.whole.end}/${pitchOf(hap.value)}`;
      if (seenPending.has(pKey)) continue;
      seenPending.add(pKey);
      const begin = +hap.whole.begin;
      const on = anchorFrame + Math.round((begin * sampleRate) / compiled.cps);
      const duration = (+hap.whole.end - begin) * (hap.value.clip ?? hap.value.legato ?? 1);
      const off = on + Math.max(1, Math.round((duration * sampleRate) / compiled.cps));
      if (on < atFrame && off >= atFrame) {
        releases.push({
          sampleFrame: off,
          channel: lane.channel,
          kind: "noteOff",
          data1: pitchOf(hap.value),
          data2: 0,
        });
      }
    }
  }
  return releases;
}

export function queryStrudelActivity(compiled, begin, end, joining = false) {
  const state = contexts.get(compiled);
  const haps = [];
  const sounding = [];
  const frame = (cycle) => Math.round((cycle * sampleRate) / compiled.cps);
  const left = frame(begin);
  function collectControls(controls, channel) {
    for (const control of controls) {
      for (const hap of control.pattern.queryArc(begin, end)) {
        if (!hap.whole) continue;
        if (hap.context?.locations?.length) haps.push(hap);
        if (
          joining &&
          frame(+hap.whole.begin) < left &&
          +hap.whole.end > begin &&
          (control.kind === "pitchBend" || (control.kind === "controlSource" && control.data1 === 1))
        ) {
          sounding.push({ channel, ...eventValue(control, hap) });
        }
      }
    }
  }
  for (const lane of state.k2Lanes ?? state.lanes) {
    for (const hap of lane.pattern.queryArc(begin, end)) {
      if (!hap.whole) continue;
      if (hap.context?.locations?.length) haps.push(hap);
      if (!joining || hap.context?.visualOnly) continue;
      const start = frame(+hap.whole.begin);
      const duration = +hap.whole.duration * (hap.value.clip ?? hap.value.legato ?? 1);
      if (start < left && start + Math.max(1, frame(duration)) > left) {
        sounding.push({
          kind: "noteOn",
          channel: lane.channel,
          data1: pitchOf(hap.value),
          data2: hap.value.velocity ?? hap.value.gain ?? 0.8,
        });
      }
    }
    collectControls(lane.controls, lane.channel);
  }
  collectControls(state.globalControls ?? [], 0);
  return { haps, sounding };
}

export function queryStrudelWindow(
  compiled,
  beginCycle,
  endCycle,
  { anchorFrame = 0, cps = compiled.cps, streamId = 1, epoch = 0 } = {},
) {
  const state = contexts.get(compiled);
  check(state, "Expected a successful compiler result");
  number(beginCycle, 0, Number.MAX_SAFE_INTEGER, "window start");
  number(endCycle, beginCycle, beginCycle + 128, "window end");
  int(anchorFrame, 0, Number.MAX_SAFE_INTEGER, "anchor frame");
  number(cps, Number.EPSILON, Number.MAX_SAFE_INTEGER, "cycles per second");
  int(streamId, 0, 0xffffffff, "stream ID");
  int(epoch, 0, 0xffffffff, "stream epoch");
  return { streamId, epoch, ...eventsIn(state, beginCycle, endCycle, anchorFrame, cps, false) };
}

function normalizeTrackFilter(spec, name) {
  if (spec === undefined || spec === null) return null;
  const list = Array.isArray(spec) ? spec : [spec];
  check(list.length > 0, name + " must list at least one track name or channel");
  return list.map((item) => {
    if (typeof item === "number") return { channel: int(item, 0, 15, name + " channel") };
    if (typeof item === "string" && item.trim()) {
      const trimmed = item.trim();
      if (/^\d+$/.test(trimmed)) return { channel: int(Number(trimmed), 0, 15, name + " channel") };
      return { label: trimmed.replace(/^\$/, "").toLowerCase() };
    }
    throw new Error("Invalid " + name + " entry");
  });
}

function matchesTrackFilter(filter, lane) {
  const cleanLabel = String(lane.label ?? "").replace(/^\$/, "").toLowerCase();
  return filter.some((f) => (f.channel !== undefined ? f.channel === lane.channel : f.label === cleanLabel));
}

function compileEvaluatedState(state, opts, result) {
  const {
    catalog,
    vastSchema,
    effectSchema,
    startCycle,
    cycles,
    soloFilter,
    muteFilter,
    tailSeconds,
    beatsPerCycle,
    defaultPatch,
    bpm: tempoOverride,
    mode: requestedOptionMode = "strict",
  } = opts;

  const effectiveMode = choice(state.requestedMode ?? requestedOptionMode, ["strict", "hybrid", "compat"], "mode");
  result.mode = effectiveMode;

  const cps =
    tempoOverride === undefined
      ? state.cps
      : number(tempoOverride, 20, 300, "tempo BPM") / (60 * beatsPerCycle);
  const bpm = number(cps * 60 * beatsPerCycle, 20, 300, "tempo BPM");

  state.customEffects = new Set();
  state.warnings = result.warnings;

  // Partition lanes according to mode:
  // - strict / compat: all lanes target K2000 VAST
  // - hybrid: lanes with Hobbes/K2000 markers or visualOnly target K2000; pure Strudel lanes route to Superdough
  const k2Lanes = [];
  const strudelLanes = [];
  for (const lane of state.lanes) {
    if (effectiveMode === "hybrid" && !lane.isHobbes && !lane.visualOnly) {
      strudelLanes.push(lane);
    } else {
      k2Lanes.push(lane);
    }
  }
  state.k2Lanes = k2Lanes;
  state.strudelLanes = strudelLanes;

  const channels = [],
    pairs = {};
  allocate(k2Lanes.filter((lane) => !lane.visualOnly));

  for (const lane of k2Lanes) {
    if (lane.visualOnly) {
      lane.channel = int(setting(lane, "ch") ?? 1, 1, 16, "channel") - 1;
      lane.controls = [];
      continue;
    }

    const foundWebAudio = inspectWebAudioKeys(lane, startCycle, startCycle + cycles);
    if (foundWebAudio.size > 0) {
      if (effectiveMode === "compat" || lane.compat) {
        applyCompatMapping(lane, state, foundWebAudio, result.compatMappings, result.warnings);
      } else {
        const [badKey] = foundWebAudio.keys();
        const hint = WEBAUDIO_ONLY_KEYS.get(badKey);
        throw new Error(
          `WebAudio DSP control "${badKey}" is not an authentic K2000 VAST parameter in strict mode. ${hint}, or use mode: "hybrid" / .k2compat().`,
        );
      }
    }

    const { channel, label } = lane;
    const patch = selector(
      catalog.patches,
      setting(lane, "prog") ?? defaultPatch ?? catalog.patches[0]?.id,
      "program",
    );
    const { edits, controls } = lowerProgram(
      lane,
      patch,
      vastSchema,
      startCycle + cycles,
      result.ccBindings,
      result.warnings,
    );
    lane.controls = controls;
    const part = {
      channel,
      patch: patch.id,
      pan: number(setting(lane, "pan") ?? 0, -1, 1, "pan"),
      gainDB: number(setting(lane, "level") ?? 0, -48, 24, "level dB"),
      programEdits: edits,
    };
    const bus = choice(setting(lane, "bus") ?? "program", buses, "output pair");
    const previous = channels.find((p) => p.channel === channel);
    check(
      !previous ||
        (JSON.stringify(part) === JSON.stringify(previous) &&
          pairs[channel] === bus &&
          !result.ccBindings.some((b) => b.channel === channel)),
      "Tracks sharing an explicit channel require identical program and mix settings and independent macro channels",
    );
    if (!previous) channels.push(part);
    pairs[channel] = bus;
    result.channelMap.push({
      name: label,
      channel,
      patch: patch.id,
      bus,
      pan: part.pan,
      gainDB: part.gainDB,
      shadow: Boolean(lane.shadow),
    });
  }

  let activeK2Lanes = k2Lanes;
  if (soloFilter) {
    activeK2Lanes = activeK2Lanes.filter((lane) => matchesTrackFilter(soloFilter, lane));
    check(
      activeK2Lanes.some((lane) => !lane.visualOnly),
      "solo matched no audio tracks (available: " +
        k2Lanes
          .filter((l) => !l.visualOnly)
          .map((l) => l.label + "[ch" + l.channel + "]")
          .join(", ") +
        ")",
    );
  }
  if (muteFilter) {
    activeK2Lanes = activeK2Lanes.filter((lane) => !matchesTrackFilter(muteFilter, lane));
  }
  const activeChannelSet = new Set(activeK2Lanes.filter((l) => !l.visualOnly).map((l) => l.channel));
  const filteredChannels =
    soloFilter || muteFilter ? channels.filter((c) => activeChannelSet.has(c.channel)) : channels;
  if (soloFilter || muteFilter) {
    result.channelMap = result.channelMap.filter((c) => activeChannelSet.has(c.channel));
    result.ccBindings = result.ccBindings.filter((b) => activeChannelSet.has(b.channel));
  }

  const config = workstation(state, catalog, effectSchema, pairs, k2Lanes);
  const { scheduledEvents: events, visualEvents } = eventsIn(
    state,
    startCycle,
    startCycle + cycles,
    0,
    cps,
    true,
    activeK2Lanes,
  );

  const plan = {
    format: "vast-plan-v1",
    sampleRate,
    bpm,
    lengthSeconds: cycles / cps,
    tailSeconds,
    channels: filteredChannels,
    events,
    ...config,
  };

  Object.assign(result, {
    ok: true,
    cps,
    bpm,
    vastPlan: plan,
    visualEvents,
    tier2Ops: tier2(plan),
    strudelLanes: strudelLanes.map((l) => ({ name: l.label })),
    strudelPattern: strudelLanes.length ? stack(...strudelLanes.map((l) => l.pattern)) : silence,
    rootPattern: state.rootPattern,
    miniLocations: state.miniLocations,
    widgets: state.widgets ?? [],
    scopeLocations: state.scopeLocations,
    summary: {
      eventCount: events.length,
      visualEventCount: visualEvents.length,
      channelCount: filteredChannels.length,
      strudelLaneCount: strudelLanes.length,
      durationSec: plan.lengthSeconds + tailSeconds,
    },
  });
  contexts.set(result, state);
  return result;
}

function createEmptyResult(rawCycles, beatsPerCycle, mode) {
  return {
    ok: false,
    mode,
    errors: [],
    warnings: [],
    compatMappings: [],
    cps: null,
    bpm: null,
    beatsPerCycle,
    startCycle: 0,
    cycles: rawCycles,
    vastPlan: null,
    visualEvents: [],
    tier2Ops: [],
    channelMap: [],
    ccBindings: [],
    strudelLanes: [],
    strudelPattern: silence,
    summary: null,
  };
}


function classifyCompileError(error) {
  const msg = String(error?.message || error || "Unknown Hobbes compilation error");
  let code = error?.code && String(error.code).startsWith("E_") ? error.code : "E_EVAL_RUNTIME";
  let hint = error?.hint || null;
  if (error instanceof SyntaxError || /Unexpected token|Unexpected end|Invalid or unexpected token|Missing/i.test(msg)) {
    code = "E_SYNTAX";
    hint ??= "Check JS/Strudel syntax and quotes; run hobbes score validate <file> --json.";
  } else if (/WebAudio DSP control|WebAudio-only control/i.test(msg)) {
    code = "E_WEBAUDIO_ONLY";
    const m = msg.match(/strict mode\.\s*(.+)$/);
    hint ??= m ? m[1] : "Use K2000 VAST controls (.cutoff, .res, .f1-.f4, k2fx) or pass --mode compat / .k2compat().";
  } else if (/Hydra visuals|Hydra is disabled in strict mode/i.test(msg)) {
    code = "E_HYDRA_STRICT";
    hint ??= "Pass --mode hybrid or call k2mode('hybrid') when using Hydra visual helpers.";
  } else if (/Unknown Hobbes function/i.test(msg)) {
    code = "E_INVALID_DSP_FN";
    hint ??= "Run hobbes schema get --section functions --json to list all 66 valid K2000 DSP functions.";
  } else if (/is a \d-block slot|is a continuation page|has no compatible/i.test(msg)) {
    code = "E_INVALID_SLOT";
    hint ??= "Run hobbes schema get --alg <1..31> --json to inspect slot spans and allowed DSP functions.";
  } else if (/No K2000 (program|patch)|Unknown (program|patch)|Unable to resolve (program|patch)|No matching (program|patch)/i.test(msg)) {
    code = "E_UNKNOWN_PATCH";
    hint ??= "Run hobbes patches list --search <query> --rom-only --json to find valid patch IDs.";
  } else if (/Ambiguous (program|patch)/i.test(msg)) {
    code = "E_AMBIGUOUS_PATCH";
    hint ??= "Pass a full bank-qualified patch ID from error.details.candidates or run hobbes patches list --search <query> --json.";
  } else if (/Unknown FX preset|Unknown DigiTech preset/i.test(msg)) {
    code = "E_INVALID_FX_PRESET";
    hint ??= "Run hobbes fx presets --json to list all 47 DigiTech factory presets.";
  } else if (/Unknown FX config|Unknown DigiTech config/i.test(msg)) {
    code = "E_INVALID_FX_CONFIG";
    hint ??= "Run hobbes fx configs --json to list all 27 DigiTech FX configurations.";
  } else if (/FX parameter|param/i.test(msg) && /k2fx|FX|config/i.test(msg)) {
    code = "E_INVALID_FX_PARAM";
    hint ??= "Run hobbes fx get <preset|config> --json to inspect valid parameter bounds.";
  } else if (/realtime controller|fxcc|CC24|CC31/i.test(msg)) {
    code = "E_INVALID_FX_CC";
    hint ??= "Check reserved CCs (CC1/CC6/CC16-31/CC24/CC31) or run hobbes fx get <preset> --json.";
  } else if (/sixteen channels|16 channels/i.test(msg)) {
    code = "E_CHANNEL_LIMIT";
    hint ??= "The K2000 supports at most 16 MIDI channels (including stereo shadow channels).";
  } else if (/Solo filter matched no/i.test(msg)) {
    code = "E_SOLO_NO_MATCH";
    hint ??= "Pass track names like $bass or 0-based channel indices present in the score.";
  }

  let line = typeof error?.line === "number" ? error.line : typeof error?.loc?.line === "number" ? error.loc.line : null;
  let column = typeof error?.column === "number" ? error.column : typeof error?.loc?.column === "number" ? error.loc.column : null;
  if (line === null && typeof error?.stack === "string") {
    const locMatch = error.stack.match(/<anonymous>:(\d+):(\d+)/);
    if (locMatch) {
      line = Math.max(1, Number(locMatch[1]) - 2);
      column = Number(locMatch[2]);
    }
  }
  const out = { code, message: msg, reference: "skills/k2000-hobbes/SKILL.md" };
  if (hint) out.hint = hint;
  if (line !== null) out.line = line;
  if (column !== null) out.column = column;
  if (error?.details) out.details = error.details;
  return out;
}

export function compileStrudelK2(
  code,
  {
    catalog,
    vastSchema,
    effectSchema,
    cycles: rawCycles = 2,
    startCycle = 0,
    endCycle,
    solo,
    mute,
    tailSeconds = 0.75,
    beatsPerCycle = 4,
    defaultPatch,
    bpm: tempoOverride,
    mode = "strict",
    allowHydraNoop = mode !== "strict",
    hydraBindings = null,
  } = {},
) {
  const result = createEmptyResult(rawCycles, beatsPerCycle, mode);
  try {
    number(startCycle, 0, 1024, "startCycle");
    const cycles =
      endCycle !== undefined
        ? number(endCycle, startCycle + 0.0001, startCycle + 128, "endCycle") - startCycle
        : rawCycles;
    result.startCycle = startCycle;
    result.cycles = cycles;
    number(cycles, 0.0001, 128, "cycles");
    number(beatsPerCycle, 0.0625, 32, "beatsPerCycle");
    number(tailSeconds, 0, 30, "tailSeconds");
    const soloFilter = normalizeTrackFilter(solo, "solo");
    const muteFilter = normalizeTrackFilter(mute, "mute");
    const state = evaluateScore(code, beatsPerCycle, {
      mode,
      allowHydraNoop,
      hydraBindings,
      warnings: result.warnings,
    });
    compileEvaluatedState(
      state,
      {
        catalog,
        vastSchema,
        effectSchema,
        startCycle,
        cycles,
        soloFilter,
        muteFilter,
        tailSeconds,
        beatsPerCycle,
        defaultPatch,
        bpm: tempoOverride,
        mode,
      },
      result,
    );
  } catch (error) {
    result.errors.push(classifyCompileError(error));
  }
  return result;
}

export async function compileHobbes(
  code,
  {
    catalog,
    vastSchema,
    effectSchema,
    cycles: rawCycles = 2,
    startCycle = 0,
    endCycle,
    solo,
    mute,
    tailSeconds = 0.75,
    beatsPerCycle = 4,
    defaultPatch,
    bpm: tempoOverride,
    mode = "hybrid",
    allowHydraNoop = mode !== "strict",
    hydraBindings = null,
  } = {},
) {
  const result = createEmptyResult(rawCycles, beatsPerCycle, mode);
  try {
    number(startCycle, 0, 1024, "startCycle");
    const cycles =
      endCycle !== undefined
        ? number(endCycle, startCycle + 0.0001, startCycle + 128, "endCycle") - startCycle
        : rawCycles;
    result.startCycle = startCycle;
    result.cycles = cycles;
    number(cycles, 0.0001, 128, "cycles");
    number(beatsPerCycle, 0.0625, 32, "beatsPerCycle");
    number(tailSeconds, 0, 30, "tailSeconds");
    const soloFilter = normalizeTrackFilter(solo, "solo");
    const muteFilter = normalizeTrackFilter(mute, "mute");
    const state = await evaluateScoreAsync(code, beatsPerCycle, {
      mode,
      allowHydraNoop,
      hydraBindings,
      warnings: result.warnings,
    });
    compileEvaluatedState(
      state,
      {
        catalog,
        vastSchema,
        effectSchema,
        startCycle,
        cycles,
        soloFilter,
        muteFilter,
        tailSeconds,
        beatsPerCycle,
        defaultPatch,
        bpm: tempoOverride,
        mode,
      },
      result,
    );
  } catch (error) {
    result.errors.push(classifyCompileError(error));
  }
  return result;
}

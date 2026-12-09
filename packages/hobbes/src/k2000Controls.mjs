import * as core from "@strudel/core";
import "@strudel/tonal";
import { m } from "@strudel/mini";
import { check, visualOptions } from "./vastValidator.mjs";

const layouts = new WeakMap();
export const signalBounds = new WeakMap();
export const miniText = new WeakMap();

export const hobbesExclusiveMethods = new Set(
  (
    "prog ch bus level muteLayers alg f1 f2 f3 f4 pitch res sep wrap pwm " +
    "ampenv env2 env3 naturalEnv lfo asr fun common k2layer vlayer keymap alt timbreShift playMode " +
    "mwheel data cc polypress bend fxcc wet intonation k2 hobbes k2compat fxv"
  ).split(" "),
);

export const webAudioOnlyMethods = new Set(
  "lpf lp hpf hp bpf bp lpq resonance room delay delaytime delayfeedback crush coarse distort vowel fm fmh orbit bank phaser phaserdepth".split(" "),
);

export const sharedControlMethods = new Set(
  "pan cutoff shape attack decay sustain release".split(" "),
);

export const methods = new Set([
  ...hobbesExclusiveMethods,
  ...sharedControlMethods,
  "layer",
  "jux",
]);

const layerMethods = new Set(
  (
    "add dup del keymap keyRange velRange transpose output enable xfade alg f1 f2 f3 f4 pitch " +
    "cutoff res sep shape wrap pwm playMode timbreShift ampenv env2 env3 naturalEnv attack decay sustain release lfo asr fun"
  ).split(" "),
);

// Low-level Pattern.prototype internals that must never be wrapped for lane propagation.
const INTERNAL_PATTERN_METHODS = new Set([
  "constructor",
  "query",
  "queryArc",
  "firstCycle",
  "firstCycleValues",
  "showFirstCycle",
  "sortHapsByPart",
  "splitQueries",
  "withQuery",
  "withQueryTime",
  "withQuerySpan",
  "withHaps",
  "withHap",
  "withHapSpan",
  "withHapTime",
  "withValue",
  "withValues",
  "withContext",
  "setContext",
  "combineContext",
  "stripContext",
  "withLocation",
  "fmap",
  "appLeft",
  "appRight",
  "appBoth",
  "bind",
  "innerBind",
  "outerBind",
  "squeezeBind",
  "join",
  "innerJoin",
  "outerJoin",
  "squeezeJoin",
  "filterHaps",
  "filterValues",
  "removeUndefineds",
  "onTrigger",
  "onPaint",
  "getPainters",
  "draw",
  "log",
  "logValues",
  "p",
  "toString",
  "valueOf",
]);

const BOUNDS_PRESERVING = new Set(["segment", "slow", "fast", "early", "late", "rev"]);

export function lanesOf(pattern) {
  if (!core.isPattern(pattern)) throw new Error("Expected a Strudel pattern");
  return layouts.get(pattern) ?? [{ pattern, commands: [], isHobbes: false }];
}

export function hasHobbesLanes(pattern) {
  if (!core.isPattern(pattern)) return false;
  return lanesOf(pattern).some((lane) => lane.isHobbes || lane.visualOnly);
}

function assemble(lanes, combinedPattern) {
  const result = combinedPattern ?? core.stack(...lanes.map((lane) => lane.pattern));
  layouts.set(result, lanes);
  return result;
}

export function stackTracks(...patterns) {
  if (patterns.length === 1 && patterns[0] && Object.getPrototypeOf(patterns[0]) === Object.prototype) {
    return assemble(
      Object.entries(patterns[0]).flatMap(([label, pattern]) =>
        lanesOf(pattern).map((lane) => ({ ...lane, label })),
      ),
    );
  }
  const flat = patterns.flat(Infinity).filter((p) => p !== undefined && p !== null);
  if (!flat.length) return core.silence;
  const normalized = flat.map((p) => (core.isPattern(p) ? p : core.reify(p)));
  return assemble(normalized.flatMap(lanesOf));
}

export function transform(pattern, fn) {
  if (!layouts.has(pattern)) return fn(pattern);
  return assemble(lanesOf(pattern).map((lane) => ({ ...lane, pattern: fn(lane.pattern) })));
}

export class LayerBuilder {
  commands = [];
  invoke(name, args) {
    if (!layerMethods.has(name)) throw new Error("Unknown layer command " + name);
    this.commands.push({ name, args });
    return this;
  }
}
for (const name of layerMethods) {
  LayerBuilder.prototype[name] = function (...args) {
    return this.invoke(name, args);
  };
}

function cuePattern(spec, opts) {
  const options = visualOptions(opts);
  check(typeof spec === "string" || core.isPattern(spec), "fxv requires a cue name or mini pattern");
  let pattern = spec;
  if (typeof spec === "string") {
    pattern = /^[a-z0-9][a-z0-9-]*$/i.test(spec) ? core.pure(spec) : m(spec, -1);
  }
  return pattern.withValue((effect) => ({ effect, ...options }));
}

export function fxv(spec, opts) {
  const pattern = cuePattern(spec, opts).withHap((hap) =>
    hap.setContext({
      ...hap.context,
      visualOnly: true,
      cues: [hap.value],
    }),
  );
  return assemble([{ pattern, commands: [], isHobbes: true, visualOnly: true }]);
}

let installed = false;
let inLaneTransform = false;

export function registerHobbesControls() {
  if (installed) return;
  installed = true;

  const proto = core.Pattern.prototype;
  const origLayer = proto.layer;
  const origJux = proto.jux;
  const origVoicing = proto.voicing;

  const normalizeChord = (value) => {
    if (!value || typeof value !== "object" || typeof value.chord !== "string") return value;
    const chord = value.chord
      .replace(/maj(7|9|11|13)\b/g, "^$1")
      .replace(/7sus4\b/g, "7sus")
      .replace(/sus4\b/g, "sus");
    return chord === value.chord ? value : { ...value, chord };
  };

  // Preserve signalBounds and Hobbes lane metadata across all upstream Strudel Pattern methods.
  const wrapUpstreamMethod = (name) => {
    const desc = Object.getOwnPropertyDescriptor(proto, name);
    if (!desc || typeof desc.value !== "function" || !desc.writable) return;
    const orig = desc.value;
    proto[name] = function (...args) {
      if (inLaneTransform) {
        return orig.apply(this, args);
      }
      const hasLayout = layouts.has(this);
      const isVoicing = name === "voicing";
      const isWebAudioOnly = webAudioOnlyMethods.has(name);
      if (!hasLayout) {
        inLaneTransform = true;
        let out;
        try {
          const target = isVoicing ? this.withValue(normalizeChord) : this;
          out = orig.apply(target, args);
        } finally {
          inLaneTransform = false;
        }
        if (core.isPattern(out)) {
          if (isWebAudioOnly) {
            layouts.set(out, [{ pattern: out, commands: [], isHobbes: false, webAudioCalls: [{ name, args }] }]);
          }
          if ((name === "range" || name === "rangex") && args.length >= 2 && args.every(Number.isFinite)) {
            signalBounds.set(
              out,
              args.slice(0, 2).sort((a, b) => a - b),
            );
          } else if (BOUNDS_PRESERVING.has(name) && signalBounds.has(this)) {
            signalBounds.set(out, signalBounds.get(this));
          }
        }
        return out;
      }

      const currentLanes = lanesOf(this);
      inLaneTransform = true;
      let nextLanes;
      let combined;
      try {
        nextLanes = currentLanes.map((lane) => {
          const target = isVoicing ? lane.pattern.withValue(normalizeChord) : lane.pattern;
          const nextPat = orig.apply(target, args);
          const webAudioCalls = isWebAudioOnly
            ? [...(lane.webAudioCalls ?? []), { name, args }]
            : lane.webAudioCalls;
          return { ...lane, pattern: core.isPattern(nextPat) ? nextPat : lane.pattern, webAudioCalls };
        });
        // Preserve upstream combined pattern behavior (e.g. painters or superdough haps)
        const combinedTarget = isVoicing ? this.withValue(normalizeChord) : this;
        const maybeCombined = orig.apply(combinedTarget, args);
        if (core.isPattern(maybeCombined)) combined = maybeCombined;
      } finally {
        inLaneTransform = false;
      }
      const res = assemble(nextLanes, combined);
      if ((name === "range" || name === "rangex") && args.length >= 2 && args.every(Number.isFinite)) {
        signalBounds.set(
          res,
          args.slice(0, 2).sort((a, b) => a - b),
        );
      } else if (BOUNDS_PRESERVING.has(name) && signalBounds.has(this)) {
        signalBounds.set(res, signalBounds.get(this));
      }
      return res;
    };
  };

  for (const name of Object.getOwnPropertyNames(proto)) {
    if (INTERNAL_PATTERN_METHODS.has(name) || methods.has(name)) continue;
    wrapUpstreamMethod(name);
  }

  // Ensure voicing works even if attached later via @strudel/tonal
  if (typeof origVoicing === "function" && !INTERNAL_PATTERN_METHODS.has("voicing")) {
    // Already wrapped above if present on proto
  }

  // Explicit K2000 target markers (.k2() / .hobbes())
  for (const marker of ["k2", "hobbes"]) {
    proto[marker] = function () {
      return assemble(
        lanesOf(this).map((lane) => ({ ...lane, isHobbes: true })),
        this,
      );
    };
  }

  // Explicit opt-in compatibility adapter (.k2compat())
  proto.k2compat = function () {
    return assemble(
      lanesOf(this).map((lane) => ({ ...lane, isHobbes: true, compat: true })),
      this,
    );
  };

  // Visual choreography cues (.fxv())
  proto.fxv = function (spec, opts) {
    const pattern = cuePattern(spec, opts);
    return transform(this, (voice) =>
      voice.withHap((hap) => {
        if (!hap.whole) return hap;
        const at = hap.whole.begin;
        const cues = pattern.queryArc(at, at).map((cue) => cue.value);
        return hap.setContext({ ...hap.context, cues: [...(hap.context.cues ?? []), ...cues] });
      }),
    );
  };

  // Explicit unambiguous VAST layer editors (.k2layer / .vlayer)
  const applyVastLayer = (receiver, index, builderFn) => {
    const builder = new LayerBuilder();
    builderFn(builder);
    return assemble(
      lanesOf(receiver).map((lane) => ({
        ...lane,
        isHobbes: true,
        commands: [...lane.commands, { name: "layer", args: [index, builder.commands] }],
      })),
    );
  };
  proto.k2layer = function (index, fn) {
    return applyVastLayer(this, index, fn);
  };
  proto.vlayer = function (index, fn) {
    return applyVastLayer(this, index, fn);
  };

  // Collision-free .layer(): numeric first arg -> K2000 VAST layer; functions -> upstream Strudel .layer()
  proto.layer = function (...args) {
    if (typeof args[0] === "number" && typeof args[1] === "function") {
      return applyVastLayer(this, args[0], args[1]);
    }
    if (typeof origLayer === "function") {
      if (!layouts.has(this)) return origLayer.apply(this, args);
      const resultLanes = [];
      for (const fn of args) {
        if (typeof fn === "function") {
          const transformed = fn(this);
          if (core.isPattern(transformed)) resultLanes.push(...lanesOf(transformed));
        }
      }
      const combined = origLayer.apply(this, args);
      return resultLanes.length ? assemble(resultLanes, combined) : combined;
    }
    throw new Error(".layer() requires either (layerIndex, fn) for K2000 VAST or (...transformFns) for Strudel");
  };

  // Collision-free .jux(): preserves upstream Strudel jux on Superdough lanes AND shadow channel on K2000 lanes
  proto.jux = function (fn) {
    const leftLanes = lanesOf(this).map((lane) => ({
      ...lane,
      commands: [...lane.commands, { name: "pan", args: [-1] }],
    }));
    const rightLanes = lanesOf(this).map((lane) => {
      const transformed = fn(lane.pattern);
      return {
        ...lane,
        pattern: core.isPattern(transformed) ? transformed : lane.pattern,
        shadow: true,
        commands: [...lane.commands, { name: "pan", args: [1] }],
      };
    });
    let combined;
    if (typeof origJux === "function") {
      inLaneTransform = true;
      try {
        combined = origJux.call(this, fn);
      } finally {
        inLaneTransform = false;
      }
    }
    return assemble([...leftLanes, ...rightLanes], combined);
  };

  // Shared control methods (pan, cutoff, shape, attack, decay, sustain, release):
  // record K2000 command metadata AND delegate to upstream Strudel control so Superdough lanes work untouched!
  for (const name of sharedControlMethods) {
    const orig = proto[name];
    proto[name] = function (...args) {
      let nextLanes = lanesOf(this).map((lane) => {
        let nextPat = lane.pattern;
        if (typeof orig === "function") {
          inLaneTransform = true;
          try {
            const candidate = orig.apply(lane.pattern, args);
            if (core.isPattern(candidate)) nextPat = candidate;
          } catch {
            // Hobbes-only argument forms (e.g. option objects) stay in lane.commands
          } finally {
            inLaneTransform = false;
          }
        }
        return {
          ...lane,
          pattern: nextPat,
          commands: [...lane.commands, { name, args }],
        };
      });
      let combined;
      if (typeof orig === "function") {
        inLaneTransform = true;
        try {
          const c = orig.apply(this, args);
          if (core.isPattern(c)) combined = c;
        } catch {
          // ignore Hobbes-only arg shapes
        } finally {
          inLaneTransform = false;
        }
      }
      return assemble(nextLanes, combined);
    };
  }

  // Hobbes-exclusive K2000 VAST & performance methods
  for (const name of hobbesExclusiveMethods) {
    if (["k2", "hobbes", "k2compat", "fxv", "k2layer", "vlayer"].includes(name)) continue;
    proto[name] = function (...args) {
      return assemble(
        lanesOf(this).map((lane) => ({
          ...lane,
          isHobbes: true,
          commands: [...lane.commands, { name, args }],
        })),
      );
    };
  }
}

// Install automatically on import (matching Strudel side-effect convention)
registerHobbesControls();

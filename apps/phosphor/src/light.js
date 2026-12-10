/**
 * Unified Nitzotz phosphor light painter (painted directly into the single
 * pre-excitation signal before verbatim CrtRenderer).
 *
 * - Hap ignitions: exact token glyphs re-emitted in 3-stage thermal spectra
 *   (white-hot strike -> vivid lane plasma -> deep cooling tail), synchronized
 *   to the real audible audio clock (`getOutputTimestamp`).
 * - Curved Tzimtzum/Kav eval wavefront: illuminates each `$lane:` in its own
 *   spectrum color on evaluation; EMBER pulse on failing line on error.
 * - CP 1919 pulsar caret: Nitzotz gold/lilac vertical cursor breathing subtly
 *   at 1.3373 s when idle.
 * - Crisp typing flash on inserted characters.
 * - ZERO 2D `ctx.arc()` soap-bubble circles, ZERO floating hush dot, ZERO inkMask.
 */
import { CP1919_MS } from "./bardo.js";
import { ICE, JEV_LIGHT, MOLTEN, SODIUM, WHITE, mix, rgba, spectrumOf } from "./palette.js";
import { laneBlocks } from "./theme.js";

const STRIKE_MS = 45;
const PLASMA_MS = 95;
const COOL_TAU_MS = 280;
const RELEASE_TAU_MS = 260;
const SUSTAIN = 0.72;
const WAVE_MS = 640;
const PULSE_MS = 520;
const TYPE_MS = 100;

const smooth = (a, b, x) => {
  const t = Math.max(0, Math.min(1, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
};

export function createLight({ view, surface, miniLocationsField, audio, cooling, analyser, onReleaseDone }) {
  let font = null;
  const injected = new Map();
  let haps = [];
  let wave = null;
  let pulse = null;
  const typing = [];
  let serial = 0;
  let clockAnchor = null;
  const timing = [];
  let playing = false;
  let idleBreath = true;
  let releaseTail = null;
  const analyserBuf = new Float32Array(2048);

  function sampleAudioRms() {
    const an = analyser?.();
    if (!an) return 0;
    an.getFloatTimeDomainData(analyserBuf);
    let s = 0;
    for (let i = 0; i < analyserBuf.length; i++) s += analyserBuf[i] * analyserBuf[i];
    return Math.sqrt(s / analyserBuf.length);
  }

  function readFont() {
    const style = getComputedStyle(view.contentDOM);
    const size = parseFloat(style.fontSize) || 16;
    const family = style.fontFamily;
    const probe = document.createElement("canvas").getContext("2d");
    probe.font = `${size}px ${family}`;
    const m = probe.measureText("Mg");
    font = { size, family, ascent: m.fontBoundingBoxAscent ?? size * 0.8 };
  }
  readFont();

  function audibleAt(perf) {
    const ctx = audio();
    if (!ctx) return 0;
    const ts = ctx.getOutputTimestamp?.();
    if (ts && ts.performanceTime > 0) return ts.contextTime + (perf - ts.performanceTime) / 1000;
    return ctx.currentTime - (ctx.outputLatency || ctx.baseLatency || 0);
  }

  let cachedLocField = null;
  let cachedLocMap = new Map();
  let cachedLanesDoc = null;
  let cachedLanes = [];
  let cachedAtomsDoc = null;
  let cachedAtomMap = new Map();
  let cachedConstMap = new Map();
  let cachedCoordsDoc = null;
  let cachedCoordsEpoch = -1;
  let cachedCoordsMap = new Map();

  function getCachedLanes(doc) {
    if (doc !== cachedLanesDoc) {
      cachedLanesDoc = doc;
      cachedLanes = laneBlocks(doc);
    }
    return cachedLanes;
  }

  function currentLocations() {
    const set = view.state.field(miniLocationsField, false);
    if (set === cachedLocField) return cachedLocMap;
    cachedLocField = set;
    const map = new Map();
    if (set) {
      const it = set.iter();
      while (it.value) {
        const id = it.value.spec?.id;
        if (id) map.set(id, { from: it.from, to: it.to });
        it.next();
      }
    }
    cachedLocMap = map;
    return map;
  }

  function ensureDocCaches(doc) {
    if (doc !== cachedAtomsDoc) {
      cachedAtomsDoc = doc;
      cachedAtomMap.clear();
      cachedConstMap.clear();
    }
  }

  function isConstantAtom(from, to) {
    const doc = view.state.doc;
    ensureDocCaches(doc);
    const key = (from << 16) ^ to;
    if (cachedConstMap.has(key)) return cachedConstMap.get(key);
    let res = false;
    if (from >= 1 && to < doc.length) {
      const before = doc.sliceString(from - 1, from);
      const after = doc.sliceString(to, to + 1);
      if (/["'`]/.test(before) && after === before) {
        res = !/[\s<>\[\]~*,|]/.test(doc.sliceString(from, to));
      }
    }
    cachedConstMap.set(key, res);
    return res;
  }

  function atomRanges(from, to) {
    const doc = view.state.doc;
    ensureDocCaches(doc);
    const key = (from << 16) ^ to;
    const hit = cachedAtomMap.get(key);
    if (hit) return hit;
    const text = doc.sliceString(from, to);
    const out = [];
    for (const m of text.matchAll(/[^\s\[\]<>~"'`{}(),|]+/g)) {
      out.push([from + m.index, from + m.index + m[0].length]);
    }
    cachedAtomMap.set(key, out);
    return out;
  }

  function cachedSpanRect(doc, layoutEpoch, pos, end) {
    if (doc !== cachedCoordsDoc || layoutEpoch !== cachedCoordsEpoch) {
      cachedCoordsDoc = doc;
      cachedCoordsEpoch = layoutEpoch;
      cachedCoordsMap.clear();
    }
    const key = `${pos}:${end}`;
    if (cachedCoordsMap.has(key)) return cachedCoordsMap.get(key);
    const a = view.coordsAtPos(pos, 1);
    const b = a ? view.coordsAtPos(end, -1) : null;
    const rect = a ? { left: a.left, top: a.top, bottom: a.bottom, right: b && b.right > a.left ? b.right : null } : null;
    cachedCoordsMap.set(key, rect);
    return rect;
  }

  function tokenRange(id, locations) {
    const loc = locations.get(id);
    if (!loc || isConstantAtom(loc.from, loc.to)) return null;
    const atoms = atomRanges(loc.from, loc.to);
    return atoms.length ? [atoms[0][0], atoms[atoms.length - 1][1]] : null;
  }

  function laneOfPos(pos) {
    const doc = view.state.doc;
    const line = doc.lineAt(Math.min(pos, doc.length)).number;
    const found = getCachedLanes(doc).find((L) => line >= L.fromLine && line <= L.toLine);
    return found && found.lane >= 0 ? found.lane : 0;
  }

  function warmLanes(h, locations) {
    if (!cooling) return;
    const doc = view.state.doc;
    const lanes = getCachedLanes(doc);
    const lines = new Set();
    for (const id of h.locIds) {
      const loc = locations.get(id);
      if (!loc) continue;
      const n = doc.lineAt(Math.min(loc.from, doc.length)).number;
      const found = lanes.find((L) => n >= L.fromLine && n <= L.toLine);
      if (found) {
        for (let k = found.fromLine; k <= found.toLine; k++) lines.add(k);
      } else {
        lines.add(n);
      }
    }
    if (lines.size) cooling.warm(lines, h.cycle, h.lane ?? 0);
  }

  function primaryRange(h, locations) {
    let best = null;
    for (const id of h.locIds) {
      const r = tokenRange(id, locations);
      if (r && (!best || r[0] < best[0])) best = r;
    }
    return best;
  }

  function thermal(ageMs, spectrum, level) {
    const [strike, plasma, tail] = spectrum;
    if (ageMs < STRIKE_MS) return [strike, 1.0];
    if (ageMs < STRIKE_MS + PLASMA_MS) {
      const k = smooth(0, 1, (ageMs - STRIKE_MS) / PLASMA_MS);
      return [mix(strike, plasma, k), 1.0 - (1.0 - level) * k];
    }
    const k = 0.82 * (1 - Math.exp(-(ageMs - STRIKE_MS - PLASMA_MS) / COOL_TAU_MS));
    return [mix(plasma, tail, k), level * (1 - (1 - SUSTAIN) * (k / 0.82))];
  }

  /**
   * Paint glowing token glyphs directly into the unified signal canvas:
   * First clean-overdraw the resting bone characters with `#03090f` backdrop on
   * that exact span (when strong) or blend cleanly, then emit crisp luminous
   * thermal glyphs + subtle tight glow so verbatim CrtRenderer's triads and
   * bloom make them burn pure in their lane's plasma color!
   */
  function drawTokenGlow(ctx, geom, from, to, color, alpha) {
    const doc = view.state.doc;
    if (from >= to || from < 0 || to > doc.length || alpha <= 0.02) return false;
    let drawn = false;
    ctx.save();
    ctx.font = `${font.size * geom.scale}px ${font.family}`;
    ctx.textBaseline = "alphabetic";
    ctx.textAlign = "left";
    const asc = font.ascent * geom.scale;
    let pos = from;
    while (pos < to) {
      const line = doc.lineAt(pos);
      const end = Math.min(to, line.to);
      const str = doc.sliceString(pos, end);
      const r = str.trim() ? cachedSpanRect(doc, geom.layoutEpoch ?? 0, pos, end) : null;
      if (r) {
        const x = geom.x(r.left);
        const yTop = geom.y(r.top);
        const w = r.right !== null ? (r.right - r.left) * geom.scale : ctx.measureText(str).width;
        const h = (r.bottom - r.top) * geom.scale;
        const yBase = yTop + asc;

        // Replace resting bone ink proportionally so magenta/cyan/ember stays pure
        ctx.globalCompositeOperation = "source-over";
        ctx.fillStyle = `rgba(3,9,15,${Math.min(1, alpha * 0.95)})`;
        ctx.fillRect(x - 1, yTop, w + 2, h);

        // Zero-shadowBlur additive emission: sub-pixel plasma spread feeds CrtRenderer's
        // real GPU 2-level RGBA16F tent bloom without CPU Gaussian blur stalls.
        ctx.globalCompositeOperation = "lighter";
        const d = 1.15 * geom.scale;
        ctx.fillStyle = rgba(color, Math.min(1, alpha * 0.32));
        ctx.fillText(str, x - d, yBase);
        ctx.fillText(str, x + d, yBase);
        ctx.fillText(str, x, yBase - d * 0.85);
        ctx.fillText(str, x, yBase + d * 0.85);

        // Saturated plasma body + razor-sharp hot core
        ctx.fillStyle = rgba(color, Math.min(1, alpha * 0.92));
        ctx.fillText(str, x, yBase);
        ctx.fillStyle = rgba(mix(color, WHITE, 0.34 * alpha), Math.min(1, alpha));
        ctx.fillText(str, x, yBase);
        drawn = true;
      }
      pos = line.to + 1;
    }
    ctx.restore();
    return drawn;
  }

  let lastFrame = 0;
  let frameMs = 1000 / 60;
  function paintHaps(ctx, geom, perfNow) {
    if (lastFrame && perfNow > lastFrame) frameMs += (Math.min(50, perfNow - lastFrame) - frameMs) * 0.1;
    lastFrame = perfNow;
    let lit = false;
    if (!haps.length) return { lit, animate: false };
    const heard = audibleAt(perfNow);
    const lead = Math.max(0.004, Math.min(0.012, frameMs / 2000));
    const locations = currentLocations();
    const keep = [];
    for (const h of haps) {
      const released = heard + lead >= h.end;
      const rel = released ? Math.exp(-((heard + lead - h.end) * 1000) / RELEASE_TAU_MS) : 1;
      if (released && (!h.firstLit || rel < 0.03)) continue;
      keep.push(h);
      if (heard + lead < h.onset) continue;
      const range = primaryRange(h, locations);
      if (!h.firstLit) {
        h.firstLit = { perf: perfNow, audio: heard };
        if (range) h.lane = laneOfPos(range[0]);
        h.spectrum = spectrumOf(h.lane);
        timing.push({
          channel: h.channel,
          midi: h.midi,
          lane: h.lane,
          onsetScheduled: h.onsetScheduled,
          onsetFired: h.fired,
          litAudio: heard,
          litPerf: perfNow,
        });
        if (timing.length > 2000) timing.shift();
        warmLanes(h, locations);
        if (range) cooling?.pulse(view.state.doc.lineAt(range[0]).number, perfNow, h.lane);
      }
      let [color, alpha] = thermal((heard - h.onset) * 1000, h.spectrum, h.level);
      if (released) {
        color = mix(color, h.spectrum[2], 1 - rel);
        alpha *= rel;
      }
      for (const id of h.locIds) {
        const loc = locations.get(id);
        if (!loc || isConstantAtom(loc.from, loc.to)) continue;
        for (const [a, b] of atomRanges(loc.from, loc.to)) {
          lit = drawTokenGlow(ctx, geom, a, b, color, alpha) || lit;
        }
      }
    }
    haps = keep;
    return { lit, animate: true };
  }

  function paintInjected(ctx, geom, now) {
    let lit = false;
    let animate = false;
    for (const s of injected.values()) {
      animate = true;
      const [col, a] = thermal(now - s.born, s.spectrum ?? spectrumOf(s.lane ?? 0), s.level);
      lit = drawTokenGlow(ctx, geom, s.from, s.to, col, a) || lit;
    }
    return { lit, animate };
  }

  function paintWave(ctx, geom, now) {
    if (!wave) return { lit: false, animate: false };
    const t = (now - wave.born) / WAVE_MS;
    if (t >= 1) {
      wave = null;
      return { lit: false, animate: false };
    }
    const doc = view.state.doc;
    const lanes = getCachedLanes(doc);
    const frontR = t * wave.maxR;
    const band = Math.max(85, wave.maxR * 0.14);
    let lit = false;
    for (let n = 1; n <= doc.lines; n++) {
      const line = doc.line(n);
      if (!line.text.trim()) continue;
      const at = view.coordsAtPos(line.from, 1);
      if (!at) continue;
      const d = Math.hypot(at.left - wave.ox, (at.top + at.bottom) * 0.5 - wave.oy);
      const dist = Math.abs(d - frontR);
      if (dist > band) continue;
      const k = Math.pow(1 - dist / band, 1.8) * (1 - smooth(0.75, 1.0, t));
      const found = lanes.find((L) => n >= L.fromLine && n <= L.toLine && !L.muted);
      const col = found && found.lane >= 0 ? spectrumOf(found.lane)[1] : ICE;
      lit = drawTokenGlow(ctx, geom, line.from, line.to, col, k * 0.72) || lit;
    }
    return { lit, animate: true };
  }

  function paintPulse(ctx, geom, now) {
    if (!pulse) return { lit: false, animate: false };
    const t = (now - pulse.born) / PULSE_MS;
    if (t >= 1) {
      pulse = null;
      return { lit: false, animate: false };
    }
    const a = Math.sin(t * Math.PI) * 0.9;
    const doc = view.state.doc;
    let lit = false;
    for (const n of pulse.lines) {
      if (n < 1 || n > doc.lines) continue;
      const line = doc.line(n);
      lit = drawTokenGlow(ctx, geom, line.from, line.to, MOLTEN, a) || lit;
    }
    return { lit, animate: true };
  }

  function paintTyping(ctx, geom, now) {
    let lit = false;
    const keep = [];
    for (const item of typing) {
      const t = (now - item.born) / TYPE_MS;
      if (t >= 1) continue;
      keep.push(item);
      lit = drawTokenGlow(ctx, geom, item.from, item.to, WHITE, (1 - t) * 0.55) || lit;
    }
    typing.length = 0;
    typing.push(...keep);
    return { lit, animate: typing.length > 0 };
  }

  /** Nitzotz warm golden-lilac cursor breathing at CP 1919's period when idle. */
  function paintCaret(ctx, geom, now) {
    if (!view.hasFocus && !idleBreath) return { lit: false, animate: false };
    const doc = view.state.doc;
    const head = view.state.selection.main.head;
    const at = cachedSpanRect(doc, geom.layoutEpoch ?? 0, head, head);
    if (!at) return { lit: false, animate: false };
    const s = geom.scale;
    const x = geom.x(at.left);
    const y = geom.y(at.top);
    const h = (at.bottom - at.top) * s;
    const breathe = !playing && idleBreath;
    const p = breathe ? 0.5 - 0.5 * Math.cos((now / CP1919_MS) * Math.PI * 2) : 0.7;
    const col = mix(SODIUM, WHITE, 0.35 + 0.45 * p);
    const aura = mix(SODIUM, JEV_LIGHT, 0.25);
    const alpha = breathe ? 0.55 + 0.45 * p : 0.92;
    ctx.save();
    ctx.globalCompositeOperation = "lighter";
    // Zero-shadowBlur phosphor filament: outer aura bar + bright inner core (GPU bloom adds optical halo)
    ctx.fillStyle = rgba(aura, alpha * 0.32);
    ctx.fillRect(x - 1.5 * s, y, 5 * s, h);
    ctx.fillStyle = rgba(col, alpha);
    ctx.fillRect(x, y + 1 * s, 2 * s, h - 2 * s);
    ctx.restore();
    return { lit: true, animate: breathe, idleOnly: breathe };
  }


  /**
   * Reverb-coupled release glow: when Stop is pressed, the last sounding tokens
   * linger and breathe down in lockstep with the live K2000 hall reverb tail.
   */
  function paintReleaseTail(ctx, geom, now) {
    if (!releaseTail) return { lit: false, animate: false };
    const ageMs = now - releaseTail.born;
    const rms = sampleAudioRms();
    const alphaSmooth = rms > releaseTail.env ? 0.35 : 0.08;
    releaseTail.env += (rms - releaseTail.env) * alphaSmooth;
    const norm = releaseTail.peak > 1e-5 ? Math.min(1, releaseTail.env / releaseTail.peak) : 0;
    const audioGlow = Math.pow(norm, 0.58);
    const timeFade = releaseTail.fast
      ? Math.max(0, 1 - ageMs / 140)
      : Math.exp(-ageMs / 1800);
    const g = releaseTail.fast
      ? timeFade * releaseTail.fastFrom
      : Math.max(audioGlow * Math.exp(-ageMs / 3200), timeFade * 0.25);

    const silentAudio = rms < 0.0018 && releaseTail.env < 0.0022;
    const done = releaseTail.fast
      ? ageMs >= 145
      : (ageMs > 420 && silentAudio && g < 0.06) || ageMs > 3100 || g < 0.025;

    if (done) {
      releaseTail = null;
      onReleaseDone?.();
      return { lit: false, animate: false };
    }

    let lit = false;
    for (const tok of releaseTail.tokens) {
      const col = mix(tok.plasma, tok.tail, 1 - Math.min(1, g * 1.15));
      lit = drawTokenGlow(ctx, geom, tok.from, tok.to, col, tok.level * g * 0.88) || lit;
    }
    return { lit, animate: true };
  }

  function painter(ctx, geom, now) {
    const parts = [
      paintWave(ctx, geom, now),
      paintPulse(ctx, geom, now),
      paintTyping(ctx, geom, now),
      paintHaps(ctx, geom, now),
      paintReleaseTail(ctx, geom, now),
      paintInjected(ctx, geom, now),
      paintCaret(ctx, geom, now),
    ];
    const anyAnim = parts.some((p) => p.animate);
    const onlyIdle = anyAnim && parts.every((p) => !p.animate || p.idleOnly);
    return {
      lit: parts.some((p) => p.lit),
      animate: anyAnim,
      idleOnly: onlyIdle,
    };
  }

  return {
    painter,
    maskPainter: () => {},
    onDocChanged(update) {
      update.changes.iterChanges((fromA, toA, fromB, toB) => {
        if (toB > fromB) typing.push({ from: fromB, to: toB, born: surface.now() });
      });
      for (const s of injected.values()) {
        s.from = update.changes.mapPos(s.from, 1);
        s.to = update.changes.mapPos(s.to, -1);
      }
      surface.invalidate();
    },
    setIdleBreath(on) {
      idleBreath = !!on;
      surface.invalidate();
    },
    setPlaying(on) {
      playing = !!on;
      if (playing) {
        releaseTail = null;
      } else {
        const heard = audibleAt(performance.now());
        for (const h of haps) {
          if (h.end > heard) h.end = heard;
        }
      }
      surface.invalidate();
    },
    beginRelease() {
      const now = surface.now();
      const heard = audibleAt(performance.now());
      const locations = currentLocations();
      const seen = new Set();
      const tokens = [];
      for (const h of haps) {
        if (!h.firstLit) continue;
        if (heard - h.end > 0.9) continue;
        const spec = h.spectrum ?? spectrumOf(h.lane ?? 0);
        for (const id of h.locIds) {
          const loc = locations.get(id);
          if (!loc || isConstantAtom(loc.from, loc.to)) continue;
          for (const [a, b] of atomRanges(loc.from, loc.to)) {
            const key = a + ":" + b;
            if (seen.has(key)) continue;
            seen.add(key);
            tokens.push({ from: a, to: b, plasma: spec[1], tail: spec[2], level: h.level ?? 0.85 });
          }
        }
      }
      haps = [];
      const curRms = sampleAudioRms();
      releaseTail = {
        born: now,
        tokens,
        peak: Math.max(0.025, curRms),
        env: Math.max(0.025, curRms),
        fast: false,
        fastFrom: 1,
      };
      surface.invalidate();
    },
    endRelease(fast = false) {
      if (!releaseTail) return;
      if (fast) {
        const prevPeak = releaseTail.peak || 0.025;
        releaseTail.fast = true;
        releaseTail.born = surface.now();
        releaseTail.fastFrom = Math.min(1, Math.max(0.15, releaseTail.env / prevPeak));
      } else {
        releaseTail = null;
      }
      surface.invalidate();
    },
    scheduleHap({ hap, t, cps, channel, midi }) {
      const locs = hap.context?.locations ?? [];
      if (!locs.length || !hap.whole) return;
      const v = hap.value ?? {};
      const vel = Math.max(0, Math.min(1, v.velocity ?? v.gain ?? 0.8));
      const dur = (+hap.whole.end - +hap.whole.begin) / Math.max(0.01, cps);
      const cycle = +hap.whole.begin;
      clockAnchor = { cycle, t, cps };
      haps.push({
        locIds: locs.map((l) => `${l.start}:${l.end}`),
        level: 0.5 + 0.5 * vel,
        onset: t,
        onsetScheduled: t,
        end: t + dur,
        channel,
        midi,
        fired: null,
        firstLit: null,
        cycle,
        vel,
      });
      surface.invalidate();
    },
    noteFired(channel, midi, now) {
      const h = haps.find((x) => x.channel === channel && x.midi === midi && x.fired === null);
      if (!h) return;
      h.fired = now;
      h.onset = Math.max(h.onset, now);
    },
    cycleNow() {
      if (!clockAnchor) return null;
      return clockAnchor.cycle + (audibleAt(performance.now()) - clockAnchor.t) * clockAnchor.cps;
    },
    get clockAnchor() {
      return clockAnchor;
    },
    evalWave() {
      const head = view.state.selection.main.head;
      const at = view.coordsAtPos(head, 1) ?? { left: view.scrollDOM.getBoundingClientRect().left + 40, top: view.scrollDOM.getBoundingClientRect().top + 40 };
      const r = view.scrollDOM.getBoundingClientRect();
      const maxR = Math.hypot(r.width, r.height);
      wave = { born: surface.now(), ox: at.left, oy: at.top, maxR };
      surface.invalidate();
    },
    evalSweep() {
      this.evalWave();
    },
    errorPulse(linesOrMsg) {
      let lines = [1];
      if (Array.isArray(linesOrMsg) && linesOrMsg.length) {
        lines = linesOrMsg;
      } else if (typeof linesOrMsg === "string") {
        const m = /lines+(d+)|:(d+):d+/i.exec(linesOrMsg);
        lines = m ? [Number(m[1] || m[2])] : [view.state.doc.lineAt(view.state.selection.main.head).number];
      }
      pulse = { born: surface.now(), lines };
      surface.invalidate();
    },
    inject(specs, opts = {}) {
      const ids = [];
      const now = surface.now();
      for (const spec of [].concat(specs)) {
        const from = typeof spec === "number" ? spec : spec.from ?? 0;
        const to = typeof spec === "number" ? spec + 2 : spec.to ?? from + 2;
        const id = `inj${++serial}`;
        injected.set(id, {
          from,
          to,
          born: opts.onset === false ? now - STRIKE_MS : now,
          level: opts.level ?? 0.9,
          lane: opts.lane ?? 0,
          spectrum: opts.spectrum,
        });
        ids.push(id);
      }
      surface.invalidate();
      return ids;
    },
    release(ids) {
      for (const id of ids ?? [...injected.keys()]) injected.delete(id);
      surface.invalidate();
    },
    ripple() {}, // Intentionally removed: no 2D ctx.arc soap-bubble circles
    get timing() {
      return timing;
    },
  };
}

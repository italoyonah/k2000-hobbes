/**
 * Selective cooling for Hobbes lanes + clean Nitzotz gutter hairlines.
 *
 * - Inactive/muted lines cool gradually into deep twilight via `--cool` CSS var
 *   (read directly by surface.js when painting editor text into the CRT signal).
 * - Gutter marks: ultra-clean 1.5px hairlines ONLY on:
 *     - the active `$lane:` header line (tinted to that lane's own plasma hue!)
 *     - modified lines not yet evaluated (`EMBER`)
 *     - the focused caret line (`JEV_LIGHT` lilac)
 */
import { StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView } from "@codemirror/view";
import { EMBER, JEV_LIGHT, rgba, spectrumOf } from "./palette.js";
import { laneBlocks } from "./theme.js";

const setCooling = StateEffect.define();
const coolingField = StateField.define({
  create: () => Decoration.none,
  update(set, tr) {
    set = set.map(tr.changes);
    for (const e of tr.effects) if (e.is(setCooling)) set = e.value;
    return set;
  },
  provide: (f) => EditorView.decorations.from(f),
});

export function createCooling({ view, surface, cycleNow, floor = 64, holdCycles = 2, fadeCycles = 2 }) {
  let warmth = new Map();
  let modified = new Map();
  let lanePulses = new Map(); // laneIdx -> { headerLine, at, color }
  let playing = false;
  let startCycle = null;
  let timer = 0;
  let last = "";

  function coolFor(cycles) {
    if (cycles <= holdCycles) return 0;
    return Math.round(floor * Math.min(1, (cycles - holdCycles) / fadeCycles));
  }

  function lineCool() {
    const doc = view.state.doc;
    const out = new Map();
    const lanes = laneBlocks(doc);
    for (const L of lanes) {
      if (!L.muted) continue;
      for (let n = L.fromLine; n <= L.toLine; n++) out.set(n, floor);
    }
    const now = cycleNow();
    if (!playing || now === null) return out;
    if (startCycle === null) startCycle = now;
    const byLine = new Map();
    for (const [pos, info] of warmth) {
      if (pos > doc.length) continue;
      const n = doc.lineAt(pos).number;
      byLine.set(n, Math.max(byLine.get(n) ?? -Infinity, info.cycle));
    }
    const caret = doc.lineAt(view.state.selection.main.head).number;
    for (let n = 1; n <= doc.lines; n++) {
      if (n === caret) continue;
      const lastCycle = byLine.get(n) ?? startCycle;
      const c = coolFor(now - lastCycle);
      if (c > (out.get(n) ?? 0)) out.set(n, c);
    }
    return out;
  }

  function apply() {
    const doc = view.state.doc;
    const cools = lineCool();
    const key = [...cools]
      .sort((a, b) => a[0] - b[0])
      .map(([n, c]) => `${n}:${c}`)
      .join(",");
    if (key === last) return;
    last = key;
    const ranges = [...cools]
      .filter(([, c]) => c > 0)
      .sort((a, b) => a[0] - b[0])
      .map(([n, c]) => Decoration.line({ attributes: { style: `--cool:${c}` } }).range(doc.line(n).from));
    view.dispatch({ effects: setCooling.of(Decoration.set(ranges, true)) });
    surface?.invalidateEditor?.();
  }

  let cachedEpoch = -1;
  let cachedDoc = null;
  let cachedGutterLeft = null;
  let cachedLineY = new Map();
  let cachedLanesDoc = null;
  let cachedLanes = [];

  function ensureLayoutCache(doc, geom) {
    const ep = geom.layoutEpoch ?? 0;
    if (ep === cachedEpoch && doc === cachedDoc) return;
    cachedEpoch = ep;
    cachedDoc = doc;
    const gut = view.dom.querySelector(".cm-gutters");
    cachedGutterLeft = gut ? gut.getBoundingClientRect().left + 3 : geom.box.left + 3;
    cachedLineY.clear();
  }

  function painter(ctx, geom, now) {
    const doc = view.state.doc;
    ensureLayoutCache(doc, geom);
    const x = geom.x(cachedGutterLeft);
    let lit = false;
    let animate = false;

    const tick = (lineNum, color, alpha) => {
      if (lineNum < 1 || lineNum > doc.lines) return;
      let at = cachedLineY.get(lineNum);
      if (at === undefined) {
        const raw = view.coordsAtPos(doc.line(lineNum).from, 1);
        at = raw ? { top: raw.top, bottom: raw.bottom } : null;
        cachedLineY.set(lineNum, at);
      }
      if (!at) return;
      const h = at.bottom - at.top;
      ctx.fillStyle = rgba(color, alpha);
      ctx.fillRect(x, geom.y(at.top + h * 0.2), 1.5 * geom.scale, h * 0.6 * geom.scale);
      lit = true;
    };

    const caretLine = doc.lineAt(view.state.selection.main.head).number;

    // 1. Subtle lane-colored tick on the $lane: header line ONLY (not all 4 lines!)
    for (const [laneIdx, p] of lanePulses) {
      const warm = Math.exp(-(now - p.at) / 550);
      if (warm < 0.04 || !playing) {
        lanePulses.delete(laneIdx);
        continue;
      }
      animate = true;
      if (p.headerLine !== caretLine || !view.hasFocus) {
        tick(p.headerLine, p.color, 0.25 + 0.6 * warm);
      }
    }

    // 2. Modified-but-unevaluated lines get a quiet EMBER tick
    for (const [pos] of modified) {
      if (pos > doc.length) continue;
      const n = doc.lineAt(pos).number;
      if (n !== caretLine || !view.hasFocus) tick(n, EMBER, 0.6);
    }

    // 3. Focused caret line gets a crisp JEV_LIGHT lilac tick
    if (view.hasFocus) tick(caretLine, JEV_LIGHT, 0.72);

    return { lit, animate };
  }

  return {
    extension: [coolingField],
    painter,
    pulse(lineNum, at, laneIdx = 0) {
      const doc = view.state.doc;
      if (doc !== cachedLanesDoc) {
        cachedLanesDoc = doc;
        cachedLanes = laneBlocks(doc);
      }
      const lanes = cachedLanes;
      const found = lanes.find((L) => lineNum >= L.fromLine && lineNum <= L.toLine);
      const headerLine = found ? found.fromLine : lineNum;
      const idx = found && found.lane >= 0 ? found.lane : laneIdx;
      lanePulses.set(idx, { headerLine, at, color: spectrumOf(idx)[1] });
    },
    warm(lines, cycle, lane) {
      const doc = view.state.doc;
      for (const n of lines) if (n >= 1 && n <= doc.lines) warmth.set(doc.line(n).from, { cycle, lane });
    },
    onDocChanged(update) {
      const remap = (m, merge) => {
        const next = new Map();
        for (const [pos, v] of m) {
          const mapped = update.changes.mapPos(pos, -1);
          const start = update.state.doc.lineAt(Math.min(mapped, update.state.doc.length)).from;
          next.set(start, next.has(start) ? merge(next.get(start), v) : v);
        }
        return next;
      };
      warmth = remap(warmth, (a, b) => (a.cycle >= b.cycle ? a : b));
      modified = remap(modified, (a, b) => Math.max(a, b));
      const user = update.transactions.some((tr) => tr.isUserEvent("input") || tr.isUserEvent("delete"));
      if (user) {
        update.changes.iterChanges((fromA, toA, fromB, toB) => {
          const doc = update.state.doc;
          for (let n = doc.lineAt(fromB).number; n <= doc.lineAt(Math.min(toB, doc.length)).number; n++) {
            modified.set(doc.line(n).from, performance.now());
          }
        });
      }
      last = null;
      queueMicrotask(apply);
    },
    evaluated() {
      modified.clear();
    },
    setPlaying(on) {
      playing = on;
      clearInterval(timer);
      if (on) {
        startCycle = null;
        warmth = new Map();
        timer = setInterval(apply, 250);
      } else {
        lanePulses.clear();
      }
      last = null;
      apply();
    },
    refresh() {
      last = null;
      apply();
    },
    get state() {
      return { playing, startCycle, now: cycleNow(), lines: Object.fromEntries(lineCool()), modified: modified.size };
    },
  };
}

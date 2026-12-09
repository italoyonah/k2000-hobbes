/**
 * Live VAST control automation for the WASM worklet.
 *
 * Strudel's scheduler only hands us note haps. Continuous Hobbes controls
 * (`.cutoff(sine.range(300, 2400))`, `.res(...)`, `.wet(...)`, FX CCs) are
 * lowered by the compiler to controlSource / fx events; this asks the compiled
 * score for each window ahead of the audio clock (queryStrudelWindow) and posts
 * them to the worklet at their time, the same way notes are posted.
 */
import { queryStrudelWindow } from "@krz/hobbes";

const TICK_MS = 40;
const LOOKAHEAD_S = 0.16;

export function createControlDriver({ backend, audio, anchor }) {
  let compiled = null;
  let timer = 0;
  let cursor = null; // cycle up to which events have been posted
  const timers = new Set();
  const stats = { posted: 0, byKind: {}, last: [] };

  function post(ev) {
    const node = backend.wasmNode;
    if (!node) return;
    let msg = null;
    if (ev.kind === "controlSource") msg = { type: "cc", channel: ev.channel, source: ev.data1, value: ev.data2 };
    else if (ev.kind === "pitchBend") msg = { type: "pitchBend", channel: ev.channel, value: ev.data2 };
    if (!msg) return;
    node.port.postMessage(msg);
    stats.posted++;
    stats.byKind[ev.kind] = (stats.byKind[ev.kind] ?? 0) + 1;
    stats.last.push({ ...msg, at: audio().currentTime });
    if (stats.last.length > 64) stats.last.shift();
  }

  function tick() {
    const a = anchor();
    if (!compiled?.ok || !a || !backend.wasmNode) return;
    const ctx = audio();
    const cps = a.cps;
    const nowCycle = a.cycle + (ctx.currentTime - a.t) * cps;
    const until = nowCycle + LOOKAHEAD_S * cps;
    if (cursor === null || cursor < nowCycle - 1) cursor = Math.max(0, nowCycle);
    if (until <= cursor) return;
    let win;
    try {
      win = queryStrudelWindow(compiled, cursor, until, { cps });
    } catch {
      cursor = until;
      return;
    }
    const sr = compiled.vastPlan?.sampleRate ?? 44100;
    for (const ev of win.scheduledEvents ?? []) {
      if (ev.kind === "noteOn" || ev.kind === "noteOff") continue;
      const cycle = (ev.sampleFrame / sr) * cps;
      const at = a.t + (cycle - a.cycle) / cps;
      const delay = Math.max(0, (at - ctx.currentTime) * 1000);
      if (delay < 4) post(ev);
      else {
        const id = setTimeout(() => (timers.delete(id), post(ev)), delay);
        timers.add(id);
      }
    }
    cursor = until;
  }

  return {
    setCompiled(next) {
      compiled = next;
    },
    start() {
      clearInterval(timer);
      cursor = null;
      timer = setInterval(tick, TICK_MS);
    },
    stop() {
      clearInterval(timer);
      timer = 0;
      for (const id of timers) clearTimeout(id);
      timers.clear();
      cursor = null;
    },
    get stats() {
      return { ...stats, running: !!timer, cursor };
    },
  };
}

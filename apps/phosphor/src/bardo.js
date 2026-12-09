/**
 * Authentic Nitzotz Bardo -> Tzimtzum -> Kav opening (after orb.ts).
 *
 * All light goes through the single verbatim CrtRenderer:
 * - Bardo: one warm golden-white clear-light point breathing at CP 1919 (1.3373 s)
 *   while WASM + 8 MiB PCM ROM + off-thread gzipped schema pre-warm.
 * - Pre-warmed geometry: character cells (0.3 ms monospace per-node pass) and the
 *   offscreen editorLayer are prepared ONCE during breath, and Tzimtzum waits 2
 *   clean rAF frames after ready so `tzStart` never straddles a cold-load stall.
 * - Tzimtzum + Kav: core withdraws (0..0.28), luminous vertical kav descends
 *   immediately (0.02..0.28), and characters launch smoothly from 0.16..0.72 into
 *   exact CodeMirror cell positions with real 120 ms RGBA16F phosphor trails.
 * - Landing: `beforePaint` updates `editorAlpha` and `persistence` BEFORE
 *   `surface.step()` composites `editorLayer`, so `editorLayer` (0 -> 1) and
 *   `drawChars` (1 -> 0) crossfade in exact same-frame lockstep (0-frame lag),
 *   and persistence begins easing at t = 0.88 alongside preBlend.
 */
import { BASE_PERSISTENCE, FLIGHT_PERSISTENCE } from "./surface.js";
import { CLEAR_LIGHT, JEV_LIGHT, SODIUM, WHITE, mix, rgba } from "./palette.js";

export const CP1919 = 1.3373;
export const CP1919_MS = CP1919 * 1000;
export const BREATH_MS = 420;

const TZ_MS = 960;
const LAND_MS = 280;
const READY_CAP_MS = 3200;
const LAUNCH_FROM = 0.16;
const LAUNCH_SPAN = 0.56;
const FLIGHT = 0.20;
const PREBLEND_FROM = 0.88;
const PREBLEND_MAX = 0.35;

const smooth = (a, b, x) => {
  const t = Math.max(0, Math.min(1, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
};
const easeOut = (p) => 1 - Math.pow(1 - p, 3);

function paintClearCore(ctx, x, y, r, level) {
  if (level <= 0.002) return;
  ctx.save();
  ctx.globalCompositeOperation = "lighter";
  const halo = ctx.createRadialGradient(x, y, 0, x, y, r * 2.4);
  halo.addColorStop(0, rgba([255, 252, 240], level));
  halo.addColorStop(0.28, rgba(CLEAR_LIGHT, 0.9 * level));
  halo.addColorStop(0.55, rgba(JEV_LIGHT, 0.32 * level));
  halo.addColorStop(1, rgba(JEV_LIGHT, 0));
  ctx.fillStyle = halo;
  ctx.fillRect(x - r * 2.5, y - r * 2.5, r * 5, r * 5);
  ctx.restore();
}

function parseColor(str) {
  let m = /rgba?\(([\d.]+)[ ,]+([\d.]+)[ ,]+([\d.]+)/.exec(str);
  if (m) return [+m[1], +m[2], +m[3]].map(Math.round);
  m = /color\(srgb ([\d.e-]+) ([\d.e-]+) ([\d.e-]+)/.exec(str);
  if (m) return [+m[1], +m[2], +m[3]].map((v) => Math.round(Math.max(0, Math.min(1, v)) * 255));
  return [228, 220, 203];
}

export function createBardo({ view, surface, ready, reduced = false, onDone }) {
  const start = surface.now();
  let phase = reduced ? "done" : "breath";
  let isReady = false;
  let readyFrameAt = 0;
  let cleanFrames = 0;
  let lastNow = start;
  let tzStart = 0;
  let landStart = 0;
  let chars = null;
  let font = null;
  let prepared = false;
  let frameAlpha = reduced ? 1 : 0;
  const log = { start, readyAt: null, tzAt: null, landAt: null, doneAt: null, skipped: false };

  Promise.race([ready, new Promise((r) => setTimeout(r, READY_CAP_MS))]).then(() => {
    isReady = true;
    log.readyAt = surface.now() - start;
  });

  const body = document.body;
  if (reduced) {
    body.classList.remove("bardo");
    surface.setEditorAlpha(1);
    surface.setPersistence(BASE_PERSISTENCE);
  } else {
    body.classList.add("bardo");
    surface.setEditorAlpha(0);
    surface.setPersistence(BASE_PERSISTENCE);
  }

  function collectChars() {
    const style = getComputedStyle(view.contentDOM);
    const size = parseFloat(style.fontSize) || 16;
    const probe = document.createElement("canvas").getContext("2d");
    probe.font = `${size}px ${style.fontFamily}`;
    const charW = probe.measureText("M").width || size * 0.6;
    font = {
      size,
      family: style.fontFamily,
      ascent: probe.measureText("Mg").fontBoundingBoxAscent ?? size * 0.8,
    };
    const out = [];
    const range = document.createRange();
    const walker = document.createTreeWalker(view.contentDOM, NodeFilter.SHOW_TEXT);
    const colorCache = new WeakMap();
    let node;
    while ((node = walker.nextNode())) {
      const text = node.nodeValue || "";
      if (!text.trim()) continue;
      const parent = node.parentElement;
      if (!parent) continue;
      let color = colorCache.get(parent);
      if (!color) {
        color = parseColor(getComputedStyle(parent).color);
        colorCache.set(parent, color);
      }
      range.selectNodeContents(node);
      const rects = range.getClientRects();
      if (rects.length === 1) {
        const r = rects[0];
        if (!r.width && !r.height) continue;
        const step = text.length > 0 ? r.width / text.length : charW;
        for (let i = 0; i < text.length; i++) {
          const ch = text[i];
          if (ch === " " || ch === "\t" || ch === "\n") continue;
          out.push({ ch, tx: r.left + i * step, ty: r.top, color });
        }
      } else {
        for (let i = 0; i < text.length; i++) {
          const ch = text[i];
          if (ch === " " || ch === "\t" || ch === "\n") continue;
          range.setStart(node, i);
          range.setEnd(node, i + 1);
          const r = range.getBoundingClientRect();
          if (!r.width && !r.height) continue;
          out.push({ ch, tx: r.left, ty: r.top, color });
        }
      }
    }
    const n = Math.max(1, out.length - 1);
    for (let i = 0; i < out.length; i++) {
      out[i].launch = LAUNCH_FROM + (i / n) * LAUNCH_SPAN;
      out[i].curve = ((i % 7) - 3) * 0.045;
    }
    return out;
  }

  function finish(skipped = false) {
    if (phase === "done") return;
    phase = "done";
    frameAlpha = 1;
    log.skipped = skipped;
    log.doneAt = surface.now() - start;
    body.classList.remove("bardo", "bardo-land");
    if (skipped) body.classList.add("bardo-skip");
    surface.setPersistence(BASE_PERSISTENCE);
    surface.setEditorAlpha(1, !skipped);
    for (const off of skipListeners) off();
    skipListeners.length = 0;
    onDone?.();
  }

  const skipListeners = [];
  if (!reduced) {
    const skip = () => finish(true);
    for (const ev of ["keydown", "pointerdown", "wheel"]) {
      window.addEventListener(ev, skip, { once: true, capture: true });
      skipListeners.push(() => window.removeEventListener(ev, skip, { capture: true }));
    }
  }

  function drawChars(ctx, geom, cx, cy, t, fade = 1) {
    if (!chars || !font || fade <= 0.005) return;
    const s = geom.scale;
    ctx.save();
    ctx.font = `${font.size * s}px ${font.family}`;
    ctx.textBaseline = "alphabetic";
    ctx.textAlign = "left";
    const asc = font.ascent * s;
    for (const c of chars) {
      if (t < c.launch) continue;
      const p = Math.min(1, (t - c.launch) / FLIGHT);
      const e = easeOut(p);
      const tx = geom.x(c.tx);
      const ty = geom.y(c.ty) + asc;
      const dx = tx - cx;
      const dy = ty - cy;
      const arch = Math.sin(p * Math.PI) * c.curve;
      const px = cx + dx * e - dy * arch;
      const py = cy + dy * e + dx * arch;
      const col = p < 0.7 ? mix(WHITE, c.color, p / 0.7) : c.color;
      ctx.fillStyle = rgba(col, 0.95 * fade);
      ctx.fillText(c.ch, px, py);
    }
    ctx.restore();
  }

  /**
   * Runs inside surface.step() BEFORE editorLayer is composited, so phase
   * transitions, editorAlpha, and persistence are always 0-frame-aligned.
   */
  function prePainter(_geom, now) {
    const dt = now - lastNow;
    lastNow = now;
    if (phase === "done") return;

    if (phase === "breath") {
      const elapsed = now - start;
      if (!prepared && elapsed >= 60) {
        prepared = true;
        chars = collectChars();
        surface.prewarmEditor();
      }
      if (isReady && elapsed >= BREATH_MS) {
        if (!readyFrameAt) readyFrameAt = now;
        if (dt <= 26) cleanFrames++;
        else cleanFrames = 0;
        if (cleanFrames >= 2 || now - readyFrameAt >= 80) {
          if (!prepared) {
            prepared = true;
            chars = collectChars();
            surface.prewarmEditor();
          }
          phase = "tzimtzum";
          tzStart = now;
          log.tzAt = now - start;
          surface.setPersistence(FLIGHT_PERSISTENCE);
        }
      }
      frameAlpha = 0;
      surface.setEditorAlpha(0, true);
      return;
    }

    if (phase === "tzimtzum") {
      const t = (now - tzStart) / TZ_MS;
      if (t >= 1.0) {
        phase = "land";
        landStart = now;
        log.landAt = now - start;
        body.classList.remove("bardo");
        body.classList.add("bardo-land");
      } else {
        // Begin blending editorLayer and easing persistence smoothly at t = 0.88
        const pb = smooth(PREBLEND_FROM, 1.0, t);
        frameAlpha = pb * PREBLEND_MAX;
        surface.setEditorAlpha(frameAlpha, true);
        if (pb > 0) {
          const p = FLIGHT_PERSISTENCE + (BASE_PERSISTENCE - FLIGHT_PERSISTENCE) * (pb * PREBLEND_MAX);
          surface.setPersistence(p);
        }
        return;
      }
    }

    if (phase === "land") {
      const k = Math.min(1, (now - landStart) / LAND_MS);
      const ease = smooth(0, 1, k);
      frameAlpha = PREBLEND_MAX + (1 - PREBLEND_MAX) * ease;
      surface.setEditorAlpha(frameAlpha, true);
      const p = FLIGHT_PERSISTENCE + (BASE_PERSISTENCE - FLIGHT_PERSISTENCE) * frameAlpha;
      surface.setPersistence(p);
      if (k >= 1) {
        finish(false);
      }
    }
  }

  function painter(ctx, geom, now) {
    if (phase === "done") return { lit: false, animate: false };

    const cx = geom.width * 0.5;
    const cy = geom.height * 0.46;
    const s = geom.scale;

    if (phase === "breath") {
      const elapsed = now - start;
      const pulse = 0.5 - 0.5 * Math.cos((elapsed / CP1919_MS) * Math.PI * 2);
      const r = (10 + 4.5 * pulse) * s;
      paintClearCore(ctx, cx, cy, r, 0.72 + 0.28 * pulse);
      return { lit: true, animate: true };
    }

    if (phase === "tzimtzum") {
      const t = (now - tzStart) / TZ_MS;
      if (t < 0.30) {
        const w = 1 - smooth(0.0, 0.28, t);
        const r = Math.max(2 * s, 19 * s * w);
        paintClearCore(ctx, cx, cy, r, 0.92 * w);
      }
      const kavGrow = smooth(0.02, 0.28, t);
      const kavFade = 1 - smooth(0.58, 0.90, t);
      const kavA = kavGrow * kavFade;
      if (kavA > 0.01) {
        const yEnd = cy * kavGrow;
        ctx.save();
        ctx.globalCompositeOperation = "lighter";
        const g = ctx.createLinearGradient(cx, 0, cx, yEnd);
        g.addColorStop(0, rgba(WHITE, 0));
        g.addColorStop(0.55, rgba(WHITE, 0.65 * kavA));
        g.addColorStop(1, rgba(SODIUM, 0.95 * kavA));
        ctx.strokeStyle = g;
        ctx.lineWidth = 1.6 * s;
        ctx.beginPath();
        ctx.moveTo(cx, 0);
        ctx.lineTo(cx, yEnd);
        ctx.stroke();
        paintClearCore(ctx, cx, yEnd, 5 * s, 0.85 * kavA);
        ctx.restore();
      }
      drawChars(ctx, geom, cx, cy, t, 1 - frameAlpha);
      return { lit: true, animate: true };
    }

    if (phase === "land") {
      drawChars(ctx, geom, cx, cy, 1.0, 1 - frameAlpha);
      return { lit: true, animate: true };
    }

    return { lit: false, animate: false };
  }

  return {
    prePainter,
    painter,
    skip: () => finish(true),
    get phase() {
      return phase;
    },
    get log() {
      return log;
    },
  };
}

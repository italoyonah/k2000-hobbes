import { CrtRenderer } from "./crt.js";

/**
 * Unified single-signal Nitzotz phosphor display (exact `demo/crt/terminal/surface.ts`
 * architecture).
 *
 * - Real CodeMirror 6 stays live underneath at `opacity: 0` (100% native
 *   typing, selection, caret, copy/paste, IME, scroll, shortcuts).
 * - ONE 2D pre-excitation signal canvas renders the entire display onto `#03090f`:
 *   background -> cached offscreen editorLayer (crossfaded cleanly during Bardo
 *   landing) -> painters (Bardo/Tzimtzum/Kav, active-token thermal light, eval
 *   wavefront, gutter ticks).
 * - That ONE signal canvas uploads straight into verbatim `CrtRenderer`
 *   (`phosphorPitch: 3, mask: 0.52, scanlines: 0.12, bloom: 0.95, exposure: 1.18,
 *   persistence: 45` at rest / `120` during Bardo flight).
 * - Zero `mix-blend-mode`, zero `inkMask`, zero `fieldCanvas`, zero `directCanvas`.
 */

export const BASE_PERSISTENCE = 45;
export const FLIGHT_PERSISTENCE = 120;

const CRT_OPTIONS = {
  geometry: "sphere",
  curvature: 0,
  bloom: 0.95,
  persistence: BASE_PERSISTENCE,
  scanlines: 0.12,
  mask: 0.52,
  phosphorPitch: 3,
  vignette: 0,
  exposure: 1.18,
};

export function createSurface({ view, canvas, onFallback }) {
  const scroller = view.scrollDOM;
  const signal = document.createElement("canvas");
  const context = signal.getContext("2d", { alpha: false });
  const editorLayer = document.createElement("canvas");
  const editorContext = editorLayer.getContext("2d", { alpha: false });
  let editorDirty = true;
  let editorRepaints = 0;

  let gl = null;
  let renderer = null;
  let lost = false;
  let error = null;
  try {
    gl = canvas.getContext("webgl2", {
      alpha: false,
      antialias: false,
      depth: false,
      stencil: false,
      preserveDrawingBuffer: false,
    });
    if (!gl) throw new Error("WebGL2 is unavailable");
    renderer = new CrtRenderer(gl, CRT_OPTIONS);
  } catch (err) {
    error = String(err?.message ?? err);
    console.warn("[phosphor] falling back to plain editor:", error);
    canvas.style.display = "none";
    onFallback?.(error);
  }

  const prePainters = [];
  const painters = [];
  let density = 1;
  let box = { left: 0, top: 0, width: 1, height: 1 };
  let dirty = true;
  let animating = false;
  let idleThrottled = false;
  let frame = 0;
  let idleTimer = 0;
  let manual = false;
  let manualNow = 0;
  let repaints = 0;
  let layoutEpoch = 1;
  let editorAlpha = 0; // 0 during Bardo, eases smoothly 0 -> 1 during land
  const sharedRange = document.createRange();

  const IDLE_FRAME_MS = 42; // ~24 fps for slow 1.337s CP 1919 idle caret breath
  const clock = () => (manual ? manualNow : performance.now());

  function schedule(throttleIdle = false) {
    if (manual || lost || !renderer || document.hidden) return;
    if (!throttleIdle) {
      if (idleTimer) {
        clearTimeout(idleTimer);
        idleTimer = 0;
      }
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        step(clock());
      });
      return;
    }
    if (frame || idleTimer) return;
    idleTimer = setTimeout(() => {
      idleTimer = 0;
      if (frame || manual || lost || !renderer || document.hidden) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        step(clock());
      });
    }, IDLE_FRAME_MS);
  }

  function invalidate() {
    dirty = true;
    idleThrottled = false;
    schedule(false);
  }

  function layout() {
    const parent = canvas.offsetParent ?? document.body;
    const pr = parent.getBoundingClientRect();
    const sr = scroller.getBoundingClientRect();
    const left = sr.left - pr.left + scroller.clientLeft;
    const top = sr.top - pr.top + scroller.clientTop;
    const width = Math.max(1, scroller.clientWidth);
    const height = Math.max(1, scroller.clientHeight);
    Object.assign(canvas.style, {
      left: `${left}px`,
      top: `${top}px`,
      width: `${width}px`,
      height: `${height}px`,
    });
    box = { left: sr.left + scroller.clientLeft, top: sr.top + scroller.clientTop, width, height };
    const nextDensity = Math.min(window.devicePixelRatio || 1, 2, 2560 / Math.max(width, height, 1));
    const w = Math.max(1, Math.round(width * nextDensity));
    const h = Math.max(1, Math.round(height * nextDensity));
    density = nextDensity;
    layoutEpoch++;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = signal.width = editorLayer.width = w;
      canvas.height = signal.height = editorLayer.height = h;
      editorDirty = true;
      if (renderer && !lost) {
        renderer.resize(w, h);
        renderer.clearHistory();
      }
      dirty = true;
    }
    schedule(false);
  }

  function geom() {
    return {
      width: signal.width,
      height: signal.height,
      scale: density,
      box,
      layoutEpoch,
      x: (clientX) => (clientX - box.left) * density,
      y: (clientY) => (clientY - box.top) * density,
    };
  }

  /**
   * Paint the live CodeMirror 6 DOM (gutters, selection, syntax-colored text)
   * directly into the cached offscreen editorLayer at 1:1 coordinates.
   */
  function paintEditor(ctx, g) {
    const doc = view.state.doc;
    const contentStyle = getComputedStyle(view.contentDOM);
    const fontSize = parseFloat(contentStyle.fontSize) || 16;
    const fontFamily = contentStyle.fontFamily;
    const fontStr = `${fontSize * g.scale}px ${fontFamily}`;

    const probe = (paintEditor.probe ??= document.createElement("canvas").getContext("2d"));
    probe.font = fontStr;
    const metrics = probe.measureText("Mg");
    const ascent = metrics.fontBoundingBoxAscent ?? fontSize * g.scale * 0.8;

    // 1. Selection highlights (under text)
    const selRanges = view.state.selection.ranges;
    if (selRanges.some((r) => !r.empty)) {
      ctx.save();
      ctx.fillStyle = "#19384e";
      for (const r of selRanges) {
        if (r.empty) continue;
        let pos = r.from;
        while (pos < r.to) {
          const line = doc.lineAt(pos);
          const segEnd = Math.min(r.to, line.to);
          const a = view.coordsAtPos(pos, 1);
          const b = view.coordsAtPos(segEnd, -1);
          if (a && b && b.right > a.left) {
            ctx.fillRect(
              g.x(a.left),
              g.y(a.top),
              (b.right - a.left) * g.scale,
              (a.bottom - a.top) * g.scale,
            );
          }
          pos = line.to + 1;
        }
      }
      ctx.restore();
    }

    // 2. Line numbers from the gutter DOM (hoist computed styles out of loop)
    const gutterNums = view.dom.querySelectorAll(".cm-lineNumbers .cm-gutterElement");
    if (gutterNums.length) {
      ctx.save();
      const firstVisible =
        Array.from(gutterNums).find((el) => el.style.visibility !== "hidden" && el.textContent?.trim()) ??
        gutterNums[0];
      const gStyle = getComputedStyle(firstVisible);
      const gSize = parseFloat(gStyle.fontSize) || fontSize * 0.8;
      const padRight = parseFloat(gStyle.paddingRight) || 0;
      ctx.font = `${gSize * g.scale}px ${fontFamily}`;
      ctx.textBaseline = "alphabetic";
      ctx.textAlign = "right";
      ctx.fillStyle = "#2b465c";
      const gProbe = probe;
      gProbe.font = ctx.font;
      const gAsc = gProbe.measureText("0").fontBoundingBoxAscent ?? gSize * g.scale * 0.8;
      for (const el of gutterNums) {
        if (el.style.visibility === "hidden") continue;
        const txt = el.textContent?.trim();
        if (!txt) continue;
        const rect = el.getBoundingClientRect();
        if (rect.height === 0 || rect.bottom < box.top || rect.top > box.top + box.height) continue;
        const lineCenterY = rect.top + (rect.height - gSize) * 0.5;
        ctx.fillText(txt, g.x(rect.right - padRight), g.y(lineCenterY) + gAsc);
      }
      ctx.restore();
    }

    // 3. Syntax-highlighted text runs (cached computed colors + shared Range)
    ctx.save();
    ctx.font = fontStr;
    ctx.textBaseline = "alphabetic";
    ctx.textAlign = "left";
    const range = sharedRange;
    const colorCache = new WeakMap();
    const walker = document.createTreeWalker(view.contentDOM, NodeFilter.SHOW_TEXT);
    const clipTop = box.top - 40;
    const clipBot = box.top + box.height + 40;
    let node;
    while ((node = walker.nextNode())) {
      const text = node.nodeValue;
      if (!text) continue;
      const parent = node.parentElement;
      if (!parent) continue;
      const pRect = parent.getBoundingClientRect();
      if (pRect.bottom < clipTop || pRect.top > clipBot) continue;

      range.selectNodeContents(node);
      const rects = range.getClientRects();
      if (!rects.length) continue;

      let fill = colorCache.get(parent);
      if (!fill) {
        fill = getComputedStyle(parent).color;
        colorCache.set(parent, fill);
      }
      ctx.fillStyle = fill;
      if (rects.length === 1) {
        const r = rects[0];
        ctx.fillText(text, g.x(r.left), g.y(r.top) + ascent);
      } else {
        let offset = 0;
        for (const r of rects) {
          let end = offset;
          while (end < text.length) {
            range.setStart(node, end);
            range.setEnd(node, end + 1);
            const cr = range.getBoundingClientRect();
            if (Math.abs(cr.top - r.top) > 4 && end > offset) break;
            end++;
          }
          if (end > offset) {
            ctx.fillText(text.slice(offset, end), g.x(r.left), g.y(r.top) + ascent);
            offset = end;
          }
        }
      }
    }
    ctx.restore();
  }

  function ensureEditorLayer(g) {
    if (!editorDirty) return;
    editorDirty = false;
    editorContext.fillStyle = "#03090f";
    editorContext.fillRect(0, 0, g.width, g.height);
    paintEditor(editorContext, g);
    editorRepaints++;
  }

  function step(now) {
    if (!renderer || lost) return false;
    const rows = Math.max(1, Math.round(box.height / 24));
    let keepGoing = false;

    if (dirty || animating) {
      dirty = false;
      const g = geom();
      for (const pre of prePainters) pre(g, now);
      if (editorAlpha >= 0.999) {
        ensureEditorLayer(g);
        context.drawImage(editorLayer, 0, 0);
      } else if (editorAlpha > 0.001) {
        ensureEditorLayer(g);
        context.fillStyle = "#03090f";
        context.fillRect(0, 0, g.width, g.height);
        context.save();
        context.globalAlpha = editorAlpha;
        context.drawImage(editorLayer, 0, 0);
        context.restore();
      } else {
        context.fillStyle = "#03090f";
        context.fillRect(0, 0, g.width, g.height);
      }

      let wantAnim = false;
      let anyFullRateAnim = false;
      for (const p of painters) {
        const r = p(context, g, now) || {};
        if (r.animate) {
          wantAnim = true;
          if (!r.idleOnly) anyFullRateAnim = true;
        }
      }
      animating = wantAnim;
      idleThrottled = wantAnim && !anyFullRateAnim;
      repaints++;

      renderer.uploadSignal(signal);
      keepGoing = renderer.endFrame(now, rows) || animating;
    } else {
      keepGoing = renderer.render(now, rows);
    }

    if (keepGoing && !manual) schedule(idleThrottled);
    return keepGoing;
  }

  const ro = new ResizeObserver(layout);
  ro.observe(scroller);
  const onScroll = () => {
    layoutEpoch++;
    editorDirty = true;
    invalidate();
  };
  scroller.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("resize", layout);
  const onVis = () => {
    if (!document.hidden) invalidate();
  };
  document.addEventListener("visibilitychange", onVis);

  const onLost = (e) => {
    e.preventDefault();
    lost = true;
  };
  const onRestored = () => {
    lost = false;
    try {
      renderer = new CrtRenderer(gl, CRT_OPTIONS);
      layout();
    } catch (err) {
      error = String(err?.message ?? err);
      onFallback?.(error);
    }
  };
  canvas.addEventListener("webglcontextlost", onLost);
  canvas.addEventListener("webglcontextrestored", onRestored);

  layout();

  return {
    addPrePainter(fn) {
      prePainters.push(fn);
    },
    addPainter(fn) {
      painters.push(fn);
      invalidate();
    },
    prewarmEditor() {
      ensureEditorLayer(geom());
    },
    setEditorAlpha(a, silent = false) {
      const next = Math.max(0, Math.min(1, a));
      if (Math.abs(next - editorAlpha) > 1e-4) {
        editorAlpha = next;
        if (!silent) invalidate();
      }
    },
    setHideEditor(on) {
      editorAlpha = on ? 0 : 1;
      if (!on) editorDirty = true;
      invalidate();
    },
    invalidateEditor() {
      layoutEpoch++;
      editorDirty = true;
      invalidate();
    },
    setMaskPainter() {},
    setMaskOpen() {},
    setCrtOptions(opts) {
      renderer?.setOptions(opts);
      invalidate();
    },
    setPersistence(ms) {
      renderer?.setOptions({ persistence: ms });
    },
    clearHistory() {
      renderer?.clearHistory();
      invalidate();
    },
    invalidate,
    now: clock,
    setManual(on, startMs = 0) {
      manual = !!on;
      if (manual) {
        cancelAnimationFrame(frame);
        frame = 0;
        manualNow = startMs;
        dirty = true;
        step(manualNow);
      } else {
        invalidate();
      }
    },
    advance(ms, stepMs = 16.6667) {
      if (!manual) return;
      const target = manualNow + ms;
      while (manualNow + stepMs < target) {
        manualNow += stepMs;
        step(manualNow);
      }
      manualNow = target;
      step(manualNow);
    },
    get lost() {
      return lost;
    },
    get diagnostics() {
      return {
        available: !!renderer && !lost,
        error,
        density,
        repaints,
        editorRepaints,
        hideEditor: editorAlpha <= 0,
        editorAlpha,
        ...(renderer?.diagnostics ?? {}),
      };
    },
    destroy() {
      cancelAnimationFrame(frame);
      if (idleTimer) clearTimeout(idleTimer);
      if (idleTimer) clearTimeout(idleTimer);
      ro.disconnect();
      scroller.removeEventListener("scroll", onScroll);
      window.removeEventListener("resize", layout);
      document.removeEventListener("visibilitychange", onVis);
      canvas.removeEventListener("webglcontextlost", onLost);
      canvas.removeEventListener("webglcontextrestored", onRestored);
      renderer?.dispose();
    },
  };
}

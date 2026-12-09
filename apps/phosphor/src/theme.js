/**
 * Lunar Nocturne: the resting ink. Restrained so that playing light (lane
 * plasma, white-hot strikes) has all the luminance headroom.
 *
 * Every colour goes through cool(): a line's --cool (set by cooling.js, a
 * registered, transitioned custom property) mixes its ink toward deep slate.
 */
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { RangeSetBuilder } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { INK, cool } from "./palette.js";

const c = (hex) => cool(hex);

export const nocturne = HighlightStyle.define([
  { tag: t.comment, color: c(INK.comment) },
  { tag: [t.string, t.special(t.string), t.regexp], color: c(INK.bone) },
  { tag: [t.number, t.bool, t.atom, t.null], color: c(INK.star) },
  { tag: t.labelName, color: c(INK.cyan) },
  {
    tag: [t.propertyName, t.function(t.propertyName), t.variableName, t.function(t.variableName), t.definition(t.variableName), t.keyword, t.operator, t.self],
    color: c(INK.silver),
  },
  { tag: [t.punctuation, t.paren, t.bracket, t.squareBracket, t.brace, t.separator, t.derefOperator, t.angleBracket], color: c(INK.punct) },
  { tag: t.invalid, color: INK.error },
]);

/** Lane labels: `$name:` / `_$name:` / `$:` at the start of a line. */
const LABEL = /^(\s*)(_?)(\$)([A-Za-z_]\w*)?(:)/;
/** Globals that shape the whole score. */
const GLOBAL = /\b(setcpm|setcps|setcpb|k2fx|k2master|k2bus|k2mode|fxcc|hush|samples)\b(?=\s*\()/g;
/** K2000 literals: patch IDs and VAST DSP block / keymap / FX names. */
const LITERAL = /(\.(?:prog|f[1-4]|keymap|intonation|fxv|fun)\s*\(\s*)("[^"\n]*"|'[^'\n]*')|((?:preset|config)\s*:\s*)("[^"\n]*"|'[^'\n]*')/g;

const mark = (cls) => Decoration.mark({ class: cls });
const M = { lane: mark("pt-lane"), sigil: mark("pt-sigil"), mute: mark("pt-mute"), global: mark("pt-global"), literal: mark("pt-literal") };

function build(view) {
  const b = new RangeSetBuilder();
  const doc = view.state.doc;
  for (const { from, to } of view.visibleRanges) {
    let pos = from;
    while (pos <= to) {
      const line = doc.lineAt(pos);
      const text = line.text;
      const marks = [];
      const lab = LABEL.exec(text);
      if (lab) {
        let at = line.from + lab[1].length;
        if (lab[2]) marks.push([at, at + 1, M.mute]), at++;
        marks.push([at, at + 1, M.sigil]), at++;
        if (lab[4]) marks.push([at, at + lab[4].length, M.lane]), (at += lab[4].length);
        marks.push([at, at + 1, M.sigil]);
      }
      for (const m of text.matchAll(GLOBAL)) marks.push([line.from + m.index, line.from + m.index + m[1].length, M.global]);
      for (const m of text.matchAll(LITERAL)) {
        const lead = m[1] ?? m[3];
        const lit = m[2] ?? m[4];
        const start = line.from + m.index + lead.length;
        marks.push([start, start + lit.length, M.literal]);
      }
      marks.sort((x, y) => x[0] - y[0] || x[1] - y[1]);
      for (const [a, z, d] of marks) b.add(a, z, d);
      pos = line.to + 1;
    }
  }
  return b.finish();
}

export const nocturneMarks = ViewPlugin.fromClass(
  class {
    constructor(view) {
      this.decorations = build(view);
    }
    update(u) {
      if (u.docChanged || u.viewportChanged) this.decorations = build(u.view);
    }
  },
  { decorations: (v) => v.decorations },
);

const imp = (color) => `${c(color)} !important`;

export const nocturneTheme = EditorView.theme(
  {
    "&": { backgroundColor: "transparent", color: c(INK.silver), height: "100%" },
    ".cm-scroller": { lineHeight: "1.5" },
    ".cm-content": { caretColor: "transparent", padding: "18px 0 40vh" },
    ".cm-line": { padding: "0 28px 0 18px" },
    ".cm-cursor, .cm-dropCursor": { borderLeft: "1.5px solid #cec4ff" },
    ".cm-cursorLayer": { animation: "none !important" },
    ".cm-gutters": { backgroundColor: "transparent", color: INK.gutter, border: "none", paddingLeft: "10px" },
    ".cm-lineNumbers .cm-gutterElement": { color: c(INK.gutter), padding: "0 4px 0 6px" },
    ".cm-activeLineGutter": { backgroundColor: "transparent" },
    ".cm-activeLineGutter.cm-gutterElement": { color: "#3c5468 !important" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "#1a3040 !important" },
    ".cm-activeLine": { backgroundColor: "transparent" },
    ".cm-matchingBracket, &.cm-focused .cm-matchingBracket": { backgroundColor: "transparent", outline: "1px solid #2a4050" },
    ".pt-lane, .pt-lane *, .pt-global, .pt-global *": { color: imp(INK.cyan) },
    ".pt-sigil, .pt-sigil *": { color: imp(INK.sigil) },
    ".pt-mute, .pt-mute *": { color: imp(INK.punct) },
    ".pt-literal, .pt-literal *": { color: imp(INK.lilac) },
    ".cm-tooltip": { backgroundColor: "#07131d", border: "1px solid #18303f", color: INK.silver },
    ".cm-tooltip-autocomplete ul li[aria-selected]": { backgroundColor: "#16303f", color: "#e5eceb" },
  },
  { dark: true },
);

export const nocturneExtension = [nocturneTheme, syntaxHighlighting(nocturne), nocturneMarks];

/**
 * Lanes of a document, in order: { name, muted, line, labelFrom, labelTo, lane }.
 * `lane` is the index among sounding (unmuted) lanes; it picks the spectrum.
 */
export function scanLanes(doc) {
  const out = [];
  let lane = 0;
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    const m = LABEL.exec(line.text);
    if (!m) continue;
    const labelFrom = line.from + m[1].length;
    const labelTo = labelFrom + m[0].length - m[1].length;
    const muted = !!m[2];
    out.push({ name: m[4] ?? "", muted, line: n, labelFrom, labelTo, lane: muted ? -1 : lane++ });
  }
  return out;
}

export function laneBlocks(doc) {
  const headers = scanLanes(doc);
  return headers.map((h, idx) => {
    const nextStart = headers[idx + 1]?.line ?? doc.lines + 1;
    let toLine = h.line;
    for (let n = h.line + 1; n < nextStart; n++) {
      if (!doc.line(n).text.trim()) break;
      toLine = n;
    }
    return { ...h, fromLine: h.line, toLine };
  });
}

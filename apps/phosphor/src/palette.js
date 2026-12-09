/**
 * The Nitzotz colour system for phosphor.
 *
 * Rest is a lunar nocturne (restrained, so playing light reads as real heat in
 * the dark). Playing is spectral thermal cooling per lane: each lane strikes
 * white-hot, holds in its own vivid plasma, and cools into its tail colour in
 * the RGBA16F persistence buffer.
 */
const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));

// ---- light (signal) colours, [r, g, b] 0..255 ----
export const VOID = hex("#03090f");
export const WHITE = hex("#fff3dc");
export const SODIUM = hex("#ffbe5c");
export const EMBER = hex("#ff763e"); // Nitzotz cooling.ts EMBER: active / modified landmarks
export const MOLTEN = hex("#ff5e3a"); // errors
export const JEV_LIGHT = hex("#cec4ff"); // Nitzotz cooling.ts JEV_LIGHT: caret / focus
export const ICE = hex("#b9dcff"); // Nitzotz brightBlue: wavefront on non-lane code
export const CLEAR_LIGHT = hex("#fff1cf"); // Bardo core: warm golden-white (hydra-bloom)
export const CLEAR_RING = hex("#d8ceff"); // Bardo ring: crisp lilac-white (hydra-bloom)

/** Per-lane thermal spectra: [strike (white-hot), plasma, tail]. */
export const LANE_SPECTRA = [
  ["#fff3dc", "#ffbe5c", "#ff5830"], // 0: sodium -> molten ember
  ["#fff0fa", "#ff4da6", "#9b5cff"], // 1: neon magenta -> ultraviolet
  ["#eaffff", "#5ceeff", "#3b82ff"], // 2: phosphor cyan -> Cherenkov sky
  ["#fff5d6", "#ff9d3b", "#ff477e"], // 3: solar amber -> rose-coral
  ["#effff6", "#8be6be", "#2fc4a8"], // 4: mint -> teal
  ["#f6f3ff", "#cec4ff", "#6d5cff"], // 5: Jev lilac -> indigo
].map((s) => s.map(hex));

export const spectrumOf = (lane) => LANE_SPECTRA[((lane ?? 0) % LANE_SPECTRA.length + LANE_SPECTRA.length) % LANE_SPECTRA.length];

export const mix = (a, b, t) => a.map((v, i) => Math.round(v + (b[i] - v) * t));
export const rgba = (c, a) => `rgba(${c[0]},${c[1]},${c[2]},${Math.max(0, Math.min(1, a))})`;

// ---- ink (DOM syntax) colours, Lunar Nocturne ----
export const INK = {
  bone: "#a8a093", // calm lunar bone so ignited notes leap forward in pure lane plasma
  cyan: "#44bed6", // Nitzotz prompt cyan at rest
  sigil: "#d19b4a", // Nitzotz gold $ and :
  silver: "#8499a8", // calm lunar silver methods & plain code
  punct: "#455c6e",
  lilac: "#8d82bd", // velvety Jev lilac patch IDs & DSP blocks
  star: "#679cc7", // starlight numbers
  comment: "#384e63",
  error: "#ff5e3a",
  gutter: "#253e52",
};

/** Cooled ink: the colour mixed toward deep slate by the line's --cool (0..100). */
export const COOL_TARGET = "#1f3348";
export const cool = (color) => `color-mix(in srgb, ${color} calc(100% - var(--cool) * 1%), ${COOL_TARGET})`;

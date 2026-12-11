export const HOBBES_METHOD_DOCS = [
  { label: "prog", type: "method", info: "Select K2000 program by bank:id or unique name" },
  { label: "hobbes", type: "method", info: "Mark pattern lane as K2000 VAST target" },
  { label: "k2", type: "method", info: "Alias for .hobbes() (K2000 VAST target)" },
  { label: "k2compat", type: "method", info: "Opt-in compatibility mapping for static Strudel synth controls (lpf/lpq/room)" },
  { label: "ch", type: "method", info: "Assign K2000 MIDI channel 1..16" },
  { label: "bus", type: "method", info: "Route track to K2000 output pair A (FX), B/C/D (dry bypass), or program" },
  { label: "level", type: "method", info: "Set channel output level in dB (-48..24; -48..0 when baking songs)" },
  { label: "pan", type: "method", info: "Set static channel stereo pan (-1..1)" },
  { label: "muteLayers", type: "method", info: "Mute 0-based K2000 VAST layer indices (array 0..31 or bitmask)" },
  { label: "alg", type: "method", info: "Select VAST Algorithm 1..31 (or patterned ALG switching)" },
  { label: "f1", type: "method", info: "Configure VAST DSP block F1" },
  { label: "f2", type: "method", info: "Configure VAST DSP block F2" },
  { label: "f3", type: "method", info: "Configure VAST DSP block F3" },
  { label: "f4", type: "method", info: "Configure VAST DSP block F4 (terminal AMP / + AMP / X-AMP)" },
  { label: "pitch", type: "method", info: "Configure VAST Pitch block (coarse, fine, fine_hz, kscale, vscale, src1, src2)" },
  { label: "k2layer", type: "method", info: "Edit 0-based K2000 VAST layer 0..31 without shadowing Strudel .layer()" },
  { label: "vlayer", type: "method", info: "Alias for .k2layer(0..31, fn)" },
  { label: "layer", type: "method", info: "Numeric 1st arg edits 0-based K2000 layer 0..31; function args delegate to Strudel .layer()" },
  { label: "jux", type: "method", info: "Stereo split via paired K2000 shadow channel (or Strudel jux on Superdough)" },
  { label: "common", type: "method", info: "Edit K2000 program COMMON settings (mono, legato, globals, portamento, attackPortamento, bendRangeCents, portaRate)" },
  { label: "keymap", type: "method", info: "Validate/tag K2000 keymap by ID or name (runtime zone swap not yet wired in vast-core)" },
  { label: "playMode", type: "method", info: "Set sample playback mode: normal, reverse, bidirect, or noise" },
  { label: "timbreShift", type: "method", info: "Shift sample keymap timbre (-128..127 semitones)" },
  { label: "cutoff", type: "method", info: "Shorthand for active Hobbes filter frequency (Hz)" },
  { label: "res", type: "method", info: "Shorthand for active Hobbes filter resonance (dB)" },
  { label: "sep", type: "method", info: "Shorthand for 4-pole filter separation" },
  { label: "shape", type: "method", info: "Shorthand for active Hobbes waveshaper amount" },
  { label: "wrap", type: "method", info: "Shorthand for active Hobbes WRAP distortion amount" },
  { label: "pwm", type: "method", info: "Shorthand for active Hobbes PWM oscillator pulse width" },
  { label: "ampenv", type: "method", info: "Edit K2000 7-segment AMPENV (pipe string or { segments, bipolar, loopType, numLoops })" },
  { label: "env2", type: "method", info: "Edit K2000 ENV2 (pipe string or { segments, bipolar, loopType, numLoops })" },
  { label: "env3", type: "method", info: "Edit K2000 ENV3 (pipe string or { segments, bipolar, loopType, numLoops })" },
  { label: "naturalEnv", type: "method", info: "Switch AMPENV Natural/User mode (true/false) or configure Natural envelope rates" },
  { label: "attack", type: "method", info: "Quick AMPENV attack time in seconds (0..60, switches to User envelope)" },
  { label: "decay", type: "method", info: "Quick AMPENV decay time in seconds (0..60, switches to User envelope)" },
  { label: "sustain", type: "method", info: "Quick AMPENV sustain level (0..1, switches to User envelope)" },
  { label: "release", type: "method", info: "Quick AMPENV release time in seconds (0..60, switches to User envelope)" },
  { label: "lfo", type: "method", info: "Configure K2000 LFO1 / LFO2 ({ shape, minRate, maxRate, phase, rateCtrl, global })" },
  { label: "asr", type: "method", info: "Configure K2000 ASR1 / ASR2 ({ trigger, mode, delay, attack, release, global })" },
  { label: "fun", type: "method", info: "Configure K2000 FUN1..FUN4: .fun(1..4, op, a, b, { global }?) or .fun(1..4, { op, a, b, global })" },
  { label: "intonation", type: "method", info: "Select K2000 master intonation table and optional tonic pattern" },
  { label: "alt", type: "method", info: "Modulate K2000 AltSwitch (CC24)" },
  { label: "cc", type: "method", info: "Modulate any writable K2000 MIDI control source (0..1)" },
  { label: "bend", type: "method", info: "Schedule channel pitch bend (-1..1)" },
  { label: "polypress", type: "method", info: "Schedule per-note polyphonic aftertouch (0..1)" },
  { label: "mwheel", type: "method", info: "Modulate ModWheel (CC1, 0..1)" },
  { label: "data", type: "method", info: "Modulate K2000 Data slider (CC6, 0..1)" },
  { label: "fxcc", type: "method", info: "Automate DigiTech realtime FX CC (0..1, requires master FX mode)" },
  { label: "wet", type: "method", info: "Automate DigiTech wet/dry percentage (0..100)" },
  { label: "fxv", type: "method", info: "Attach sample-accurate visual choreography cue" },
  { label: "k2fx", type: "function", info: "Configure global K2000 DigiTech effect (27 configurations, 47 presets)" },
  { label: "k2bus", type: "function", info: "Configure K2000 output pair dry folddown into Mix ({ b, c, d })" },
  { label: "k2master", type: "function", info: "Configure K2000 master tuning, transpose, intonation, maps" },
  { label: "k2mode", type: "function", info: "Switch score mode: \"strict\", \"hybrid\", or \"compat\"" },
  { label: "initHydra", type: "function", info: "Initialize Hydra video synth canvas (@strudel/hydra)" },
  { label: "H", type: "function", info: "Bind a Strudel/Hobbes pattern to a Hydra visual parameter" },
];

export function createHobbesCompletionSource({ getCatalog } = {}) {
  return (context) => {
    const word = context.matchBefore(/[\w.$]+/);
    if (!word && !context.explicit) return null;
    const text = context.state.sliceDoc(Math.max(0, context.pos - 32), context.pos);
    const progMatch = /\.prog\(\s*["\x27]([^"\x27]*)$/.exec(text);
    if (progMatch && getCatalog) {
      const patches = getCatalog()?.patches ?? [];
      const from = context.pos - progMatch[1].length;
      return {
        from,
        options: patches.slice(0, 200).map((p) => ({
          label: p.name,
          detail: p.id,
          type: "constant",
        })),
      };
    }
    const start = word ? word.from : context.pos;
    const raw = word ? word.text.replace(/^\./, "") : "";
    return {
      from: word && word.text.startsWith(".") ? start + 1 : start,
      options: HOBBES_METHOD_DOCS.filter((item) => !raw || item.label.toLowerCase().startsWith(raw.toLowerCase())),
    };
  };
}

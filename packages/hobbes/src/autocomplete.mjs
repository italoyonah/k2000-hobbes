export const HOBBES_METHOD_DOCS = [
  { label: "prog", type: "method", info: "Select K2000 program by name or bank:id" },
  { label: "hobbes", type: "method", info: "Mark pattern lane as K2000 VAST target" },
  { label: "k2", type: "method", info: "Alias for .hobbes() (K2000 VAST target)" },
  { label: "k2compat", type: "method", info: "Opt-in compatibility mapping for Strudel synth controls (lpf/lpq/room)" },
  { label: "ch", type: "method", info: "Assign K2000 MIDI channel 1..16" },
  { label: "bus", type: "method", info: "Route track to K2000 output pair A, B, C, or D" },
  { label: "alg", type: "method", info: "Select VAST Algorithm 1..31 (or patterned ALG switching)" },
  { label: "f1", type: "method", info: "Configure VAST DSP block F1" },
  { label: "f2", type: "method", info: "Configure VAST DSP block F2" },
  { label: "f3", type: "method", info: "Configure VAST DSP block F3" },
  { label: "f4", type: "method", info: "Configure VAST DSP block F4 (terminal AMP / + AMP / X-AMP)" },
  { label: "k2layer", type: "method", info: "Edit K2000 VAST layer 1..32 without shadowing Strudel .layer()" },
  { label: "cutoff", type: "method", info: "Shorthand for active Hobbes filter frequency" },
  { label: "res", type: "method", info: "Shorthand for active Hobbes filter resonance" },
  { label: "sep", type: "method", info: "Shorthand for 4-pole filter separation" },
  { label: "shape", type: "method", info: "Shorthand for active Hobbes waveshaper" },
  { label: "wrap", type: "method", info: "Shorthand for active Hobbes WRAP distortion" },
  { label: "pwm", type: "method", info: "Shorthand for active Hobbes PWM oscillator width" },
  { label: "ampenv", type: "method", info: "Edit K2000 7-segment AMPENV" },
  { label: "env2", type: "method", info: "Edit K2000 ENV2" },
  { label: "env3", type: "method", info: "Edit K2000 ENV3" },
  { label: "naturalEnv", type: "method", info: "Use K2000 natural sample amplitude envelope" },
  { label: "lfo", type: "method", info: "Configure K2000 LFO1 / LFO2" },
  { label: "asr", type: "method", info: "Configure K2000 ASR1 / ASR2" },
  { label: "fun", type: "method", info: "Configure K2000 FUN1..FUN4 math generator" },
  { label: "intonation", type: "method", info: "Select K2000 master intonation table and optional tonic pattern" },
  { label: "alt", type: "method", info: "Modulate K2000 AltSwitch (CC24)" },
  { label: "polypress", type: "method", info: "Schedule per-note polyphonic aftertouch" },
  { label: "mwheel", type: "method", info: "Modulate ModWheel (CC1)" },
  { label: "data", type: "method", info: "Modulate K2000 Data slider (CC6)" },
  { label: "fxcc", type: "method", info: "Automate DigiTech realtime FX CC (0..1)" },
  { label: "wet", type: "method", info: "Automate DigiTech wet/dry percentage (0..100)" },
  { label: "fxv", type: "method", info: "Attach sample-accurate visual choreography cue" },
  { label: "k2fx", type: "function", info: "Configure global K2000 DigiTech effect (27 configurations)" },
  { label: "k2bus", type: "function", info: "Configure K2000 output pair folddown (B/C/D)" },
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

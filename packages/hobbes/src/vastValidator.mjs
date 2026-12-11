import { envTimes, frequencyDepth, hz, pitchDepth, width, widthDepth } from './editorTables.mjs';

export function check(condition, message) {
  if (!condition) throw new Error(message);
}
export function number(value, lo, hi, label, integer = false) {
  check(
    Number.isFinite(value) && value >= lo && value <= hi && (!integer || Number.isInteger(value)),
    label + ' requires ' + (integer ? 'an integer' : 'a value') + ' between ' + lo + ' and ' + hi,
  );
  return value;
}
export const int = (v, lo, hi, field) => number(v, lo, hi, field, true);
export function choice(v, values, field) {
  const match = values.find((item) => String(item).toLowerCase() === String(v).toLowerCase());
  check(match !== undefined, 'Unknown ' + field + ' "' + v + '". Choose from ' + values.join(', '));
  return match;
}
export function selector(rows, value, field) {
  const exact = rows?.find((row) => row.id === value);
  if (exact) return exact;
  const q = String(value ?? '').toLowerCase();
  const matches = rows?.filter((row) => row.name?.toLowerCase() === q) ?? [];
  if (matches.length === 1) return matches[0];
  const err = new Error(
    (matches.length ? 'Ambiguous ' : 'Unknown ') + field + ' "' + value + '". Use a catalog ID.',
  );
  const toCandidate = (r) => ({
    id: r.id,
    name: r.name,
    ...(typeof r.id === 'string' && r.id.includes(':') ? { bank: r.id.split(':')[0] } : {}),
    ...(r.algorithm !== undefined ? { algorithm: r.algorithm } : {}),
  });
  if (matches.length > 1) {
    err.details = {
      totalMatches: matches.length,
      candidates: matches.slice(0, 10).map(toCandidate),
    };
  } else if (q && Array.isArray(rows)) {
    const subs = rows
      .filter((r) => r.name?.toLowerCase().includes(q) || String(r.id ?? '').toLowerCase().includes(q))
      .slice(0, 6);
    if (subs.length > 0) {
      err.details = { candidates: subs.map(toCandidate) };
    }
  }
  throw err;
}
export function keys(object, allowed, field) {
  check(object && Object.getPrototypeOf(object) === Object.prototype, field + ' requires an options object');
  for (const key of Object.keys(object)) check(allowed.includes(key), 'Unknown ' + field + ' field ' + key);
  return object;
}
export const fxvEffects = Object.freeze([
  'parry', 'starflash', 'lightning', 'emp', 'ferrofluid', 'superfreeze', 'liberate', 'scan', 'diffraction', 'reaction',
]);

export function visualOptions(opts = {}) {
  keys(opts, ['color', 'intensity', 'duration', 'target'], 'fxv');
  const { color = null, duration = null, intensity = 1, target = 'all' } = opts;
  if ('color' in opts) check(typeof color === 'string', 'fxv color requires text');
  if ('duration' in opts) number(duration, 0, Number.MAX_VALUE, 'fxv duration in seconds');
  number(intensity, 0, 2, 'fxv intensity');
  check(['stage', 'alg', 'timeline', 'all'].includes(target), 'Unknown fxv target ' + target);
  return { color, intensity, duration, target };
}

export function visualEffect(value) {
  const effect = typeof value === 'number' ? String(value) : value;
  check(typeof effect === 'string' && /^[a-z0-9][a-z0-9-]*$/.test(effect), 'Invalid fxv cue name ' + effect);
  return effect;
}

export function source(schema, value) {
  if (String(value).toLowerCase() === 'polypr') value = 102;
  const index =
    typeof value === 'number' ? value : /^cc\s*\d+$/i.test(value) ? Number(value.match(/\d+/)[0]) : undefined;
  const row = schema.controlSources.find(
    (row) => row.index === index || row.name.toLowerCase() === String(value).toLowerCase(),
  );
  check(row, 'Unknown K2000 control source ' + value);
  return row.name;
}
export function layout(schema, alg) {
  return schema.algorithms.find((row) => row.number === int(alg, 1, 31, 'ALG')).slots;
}
export function dsp(schema, alg, slot, name) {
  const slots = layout(schema, alg);
  const position = slots.find((row) => row.slot === slot);
  const normalize = (text) =>
    String(text)
      .toUpperCase()
      .replaceAll('LOWPASS', 'LOPASS')
      .replaceAll('HIGHPASS', 'HIPASS')
      .replace(/[^A-Z0-9+!]/g, '');
  const matches = schema.dspFunctions.filter(
    (row) => normalize(row.name) === normalize(name) || row.id === name,
  );
  check(matches.length, 'Unknown Hobbes function "' + name + '". Run hobbes schema get --section functions or see docs/vast-reference.md.');
  const legal = (s) => matches.some(f => s.allowedFunctions.includes(f.id));
  const fn = matches.find(f => position?.allowedFunctions.includes(f.id));
  if (fn) return fn;
  const example = [schema.algorithms.find(a => a.number === alg), ...schema.algorithms]
    .find(a => a.slots.some(legal));
  const placement = example?.slots.find(legal);
  const options = position?.allowedFunctions.map(id => schema.dspFunctions.find(f => f.id === id)?.name ?? String(id));
  throw new Error(
    'ALG ' + alg + ' ' + slot + (position ? ' is a ' + position.span + '-block slot. Choose from ' + options.join(', ')
      : ' is a continuation page') + '. ' + name + (placement ? ' fits a ' + placement.span + '-block slot such as ' +
      placement.slot + ' in ALG ' + example.number : ' is unavailable here') + '. See Musician’s Guide chapter 26.',
  );
}

export const parameters = {
  freq: [2],
  res: [3],
  sep: [13],
  amount: [4, 8],
  width: [6, 15],
  gain: [1, 5],
  coarse: [],
};
export const shorthand = {
  cutoff: ['freq', [2]],
  res: ['res', [3]],
  sep: ['sep', [13]],
  shape: ['amount', [4]],
  wrap: ['amount', [8]],
  pwm: ['width', [15]],
};
const nearest = (table, v) =>
  table.reduce((best, x, i) => (Math.abs(x - v) < Math.abs(table[best] - v) ? i : best), 0);
export function coarseValue(type, raw) {
  if (type === 2) return hz[int(raw + 60, 0, hz.length - 1, 'frequency coarse')];
  if (type === 6 || type === 4) return width[int(raw, 0, width.length - 1, 'width/amount coarse')];
  if (type === 3 || type === 8) return raw / 2;
  if (type === 13) return raw * 100;
  return raw;
}
export function encodeCoarse(type, value) {
  if (type === 2) return nearest(hz, number(value, hz[0], hz.at(-1), 'frequency Hz')) - 60;
  if (type === 6 || type === 4) return nearest(width, number(value, 0, width.at(-1), 'width/amount'));
  const scale = type === 3 || type === 8 ? 2 : type === 13 ? 0.01 : 1;
  return Math.round(number(value * scale, type === 15 ? 0 : -128, type === 15 ? 100 : 127, 'DSP coarse'));
}

// Select the smallest representable positive depth that covers the interval.
// CC values then interpolate in the hardware page's own modulation units.
export function macroScale(type, key, bounds) {
  function physical(value) {
    if (key !== 'coarse') return value;
    const low = Math.floor(value),
      high = Math.ceil(value);
    const base = coarseValue(type, low);
    if (low === high) return base;
    const next = coarseValue(type, high);
    return type === 2 ? base * (next / base) ** (value - low) : base + (next - base) * (value - low);
  }
  const units = (v) => (type === 2 ? 1200 * Math.log2(v) : type === 7 ? 100 * v : v);
  const minimum = [4, 6].includes(type) ? width[0] : -Infinity;
  const [lo, hi] = bounds.map((v) => Math.max(minimum, physical(v)));
  let coarse = encodeCoarse(type, lo);
  if (coarseValue(type, coarse) > lo && !(coarse === 0 && [4, 6].includes(type))) coarse--;
  const base = units(coarseValue(type, coarse));
  const table = { 2: frequencyDepth, 13: frequencyDepth, 7: pitchDepth, 6: widthDepth }[type];
  const step = { 3: 0.5, 8: 0.5, 4: 0.05 }[type] ?? 1;
  const extent = units(hi) - base;
  const depth = table ? table.findIndex((x) => x + 1e-8 >= extent) : Math.ceil(extent / step);
  int(depth, 0, 127, 'K2000 modulation depth');
  const span = table ? table[depth] : depth * step;
  return {
    coarse,
    depth,
    normalize(value) {
      const v = span ? (units(Math.max(minimum, physical(value))) - base) / span : 0;
      return Math.max(0, Math.min(1, number(v, -0.00001, 1.00001, 'Macro CC range')));
    },
  };
}

export function envelope(target, spec, opts = {}) {
  if (typeof spec === 'string') {
    const groups = spec
      .trim()
      .split(/\s*\|\s*/)
      .map((s) => s.split(/\s+/));
    check(
      groups.map((g) => g.length).join() === '3,1,3',
      'Envelope needs three attack, one decay and three release stages',
    );
    spec = {
      segments: groups.flat().map((stage) => {
        const pair = stage.split(':');
        check(pair.length === 2 && pair.every(Boolean), 'Expected seconds:level for each stage');
        return { time_s: Number(pair[0]), level: Number(pair[1]) };
      }),
    };
  }
  const o = { ...spec, ...opts };
  keys(o, ['segments', 'bipolar', 'loopType', 'numLoops'], target);
  const result = { target };
  if ('bipolar' in o) {
    check(typeof o.bipolar === 'boolean', 'bipolar must be boolean');
    result.bipolar = o.bipolar;
  }
  if ('loopType' in o) result.loop_type = o.loopType;
  if ('numLoops' in o) result.num_loops = int(o.numLoops, 0, 31, 'numLoops');
  check(Array.isArray(o.segments) && o.segments.length <= 7, 'Provide up to seven envelope segments');
  result.segments = o.segments.map((row, i) => {
    keys(row, ['index', 'time_s', 'level', 'rate'], 'envelope stage');
    const segment = { index: int(row.index ?? i, 0, 6, 'stage') };
    if (row.level !== undefined) segment.level = int(row.level, target === 'ampenv' ? 0 : -100, 100, 'level');
    if (row.time_s !== undefined) segment.rate = nearest(envTimes, number(row.time_s, 0, 60, 'seconds'));
    if (row.rate !== undefined) segment.rate = int(row.rate, 0, 255, 'rate');
    return segment;
  });
  return result;
}

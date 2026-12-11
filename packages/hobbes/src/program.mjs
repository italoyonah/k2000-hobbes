import { isPattern, pure } from '@strudel/core';
import { mini } from '@strudel/mini';
import {
  check,
  choice,
  dsp,
  envelope,
  int,
  keys,
  layout,
  macroScale,
  number,
  parameters,
  selector,
  shorthand,
  source,
  encodeCoarse,
} from './vastValidator.mjs';
import { miniText, signalBounds } from './scope.mjs';

export const asPattern = (value) =>
  isPattern(value) ? value : typeof value === 'string' ? mini(value) : pure(value);
export function scalar(value) {
  const text = miniText.get(value);
  if (text !== undefined && /^-?\d+(\.\d+)?$/.test(text)) return Number(text);
  return value;
}
export function patternValues(value, cycles) {
  const text = miniText.get(value);
  if (text && /^[\s<>[\],.\d-]+$/.test(text)) return (text.match(/-?\d+(?:\.\d+)?/g) ?? []).map(Number);
  return asPattern(value)
    .queryArc(0, Math.max(2, cycles))
    .map((hap) => Number(hap.value));
}
function bool(v, name) {
  check(typeof v === 'boolean', name + ' requires a boolean');
  return v;
}
function fields(opts, rules) {
  keys(opts, Object.keys(rules), 'editor');
  return Object.fromEntries(
    Object.entries(opts).map(([name, value]) => {
      const [wire, fn] = rules[name];
      return [wire, fn(value, name)];
    }),
  );
}
const integral = (lo, hi) => (v, k) => int(v, lo, hi, k);
const continuous = (lo, hi) => (v, k) => number(v, lo, hi, k);
const isPlainObject = (v) => Boolean(v) && Object.getPrototypeOf(v) === Object.prototype;

export function lowerProgram(lane, patch, schema, cycles, ccBindings, warnings = null) {
  const layers = (patch.layerMeta ?? [{ algorithm: patch.algorithm ?? 1, slots: {} }]).map((row) => ({
    algorithm: row.algorithm,
    slots: { ...row.slots },
    blocks: structuredClone(row.blocks ?? {}),
  }));
  const edits = [],
    controls = [],
    used = new Set();
  const cc = (v) => int(v, 0, 127, 'CC number');
  const src = (v) => source(schema, v);
  const reserved = (v) => used.add(schema.controlSources.find((s) => s.name === src(v)).index);
  const gate = lane.commands.find((c) => c.name === 'alg' && isPattern(scalar(c.args[0])));
  const allCommands = lane.commands.flatMap(command =>
    command.name === 'layer' ? command.args[1] : [command]);
  for (const { name, args } of allCommands) {
    if (name === 'cc') {
      const index = cc(args[0]);
      check(
        schema.controlSources.some((row) => row.index === index && row.writable),
        'CC ' + index + ' is not a writable K2000 performance source',
      );
      used.add(index);
    }
    if (name === 'alt') used.add(24);
    if (name === 'fun') {
      if (isPlainObject(args[1])) {
        if (args[1].a !== undefined) reserved(args[1].a);
        if (args[1].b !== undefined) reserved(args[1].b);
      } else {
        reserved(args[2]);
        reserved(args[3]);
      }
    }
    if (name === 'lfo' && args[1]?.rateCtrl !== undefined) reserved(args[1].rateCtrl);
    if (name === 'asr' && args[1]?.trigger !== undefined) reserved(args[1].trigger);
    if (name === 'naturalEnv' && isPlainObject(args[0]))
      for (const stage of Object.values(args[0])) {
        if (stage?.control !== undefined) reserved(stage.control);
      }
    if (name === 'enable' || name === 'xfade') reserved(args[0]);
    const opts = name === 'pitch' ? args[0] : /^f[1-4]$/.test(name) ? args[1] : null;
    for (const page of Array.isArray(opts) ? opts : [opts]) {
      if (page?.src1) reserved(page.src1[0]);
      if (page?.src2) {
        reserved(page.src2[0]);
        reserved(page.src2[1]);
      }
    }
  }
  for (const meta of patch.layerMeta ?? []) for (const n of meta.reservedCCs ?? []) used.add(n);
  for (const layer of layers)
    for (const block of Object.values(layer.blocks)) {
      for (const key of ['control', 'depth_ctrl', 'source2']) {
        const value = block[key];
        if (typeof value === 'number') used.add(value);
        else if (value) {
          const source = schema.controlSources.find((s) => s.name.toLowerCase() === value.toLowerCase());
          if (source) used.add(source.index);
        }
      }
    }
  if (gate) {
    check(!used.has(31), 'Patterned ALG reserves CC31');
    used.add(31);
  }
  check(
    !lane.commands.some((c) => c.name === 'alt') ||
      !lane.commands.some((c) => c.name === 'cc' && c.args[0] === 24),
    'AltSwitch reserves CC24',
  );
  const control = (kind, value, data1, convert = (v) => number(v, 0, 1, kind)) => {
    controls.push({ kind, pattern: asPattern(value), data1, convert });
  };
  const byte = integral(-128, 255);
  const edit = (layerIndex, section, values) => edits.push({ section, layerIndex, ...values });
  function block(index, slot, fn, opts, offset = 0, macroCache = null) {
    if (Array.isArray(opts)) {
      check(opts.length === fn.blockTypes.length, slot + ' requires one settings object per DSP page');
      opts.forEach((page, i) => {
        check(!Array.isArray(page), 'Expected DSP page settings');
        block(index, slot, { ...fn, blockTypes: [fn.blockTypes[i]] }, page, i, macroCache);
      });
      return;
    }
    const pitch = slot === 'pitch';
    keys(
      opts,
      [
        ...Object.keys(parameters),
        'fine',
        'kscale',
        'vscale',
        'src1',
        'src2',
        ...(pitch ? ['fine_hz'] : ['pad']),
      ],
      slot,
    );
    const byPage = new Map([[0, {}]]);
    const first = byPage.get(0);
    if (opts.src1) {
      check(Array.isArray(opts.src1) && opts.src1.length === 2, 'Src1 expects [source, depth]');
      Object.assign(first, { control: src(opts.src1[0]), range: byte(opts.src1[1], 'range') });
    }
    if (opts.src2) {
      check(
        Array.isArray(opts.src2) && opts.src2.length === 4,
        'Src2 expects [source, depth control, min, max]',
      );
      Object.assign(first, {
        source2: src(opts.src2[0]),
        depth_ctrl: src(opts.src2[1]),
        min_depth: byte(opts.src2[2], 'min depth'),
        max_depth: byte(opts.src2[3], 'max depth'),
      });
    }
    for (const [key, original] of Object.entries(opts)) {
      const value = scalar(original);
      if (['src1', 'src2'].includes(key)) continue;
      if (!Object.hasOwn(parameters, key)) {
        const normalize = {
          fine: byte,
          kscale: integral(-128, 127),
          vscale: integral(-128, 127),
          pad: integral(0, 3),
          fine_hz: continuous(-12.8, 12.7),
        }[key];
        if (!isPattern(value)) {
          first[key] = normalize(value, key);
          continue;
        }
        throw new Error('Dynamic ' + key + ' is unavailable. Use coarse for pitch modulation.');
      }
      const page = key === 'coarse' ? 0 : fn.blockTypes.findIndex((type) => parameters[key].includes(type));
      check(page >= 0, fn.name + ' has no ' + key + ' parameter page');
      if (!byPage.has(page)) byPage.set(page, {});
      const row = byPage.get(page),
        type = fn.blockTypes[page];
      check(row.coarse === undefined, 'Multiple values target the same DSP page');
      if (!isPattern(value)) {
        row.coarse = key === 'coarse' ? byte(value, key) : encodeCoarse(type, value);
        continue;
      }
      const cacheKey = macroCache ? `${offset + page}:${key}:${type}` : null;
      let shared = cacheKey ? macroCache.get(cacheKey) : null;
      if (!shared) {
        const samples = signalBounds.get(value) ?? patternValues(value, cycles);
        check(samples.length > 0, 'A modulation pattern needs at least one value');
        const bounds = [Math.min(...samples), Math.max(...samples)];
        const scale = macroScale(type, key, bounds);
        const allocation = Array.from({ length: 16 }, (_, i) => 16 + i).find((n) => !used.has(n));
        check(allocation !== undefined, 'All sixteen macro controllers on this channel are occupied');
        used.add(allocation);
        control('controlSource', value, allocation, scale.normalize);
        ccBindings.push({
          channel: lane.channel,
          layerIndex: index,
          slot,
          blockIndex: offset + page,
          parameter: key,
          cc: allocation,
          bounds,
          depth: scale.depth,
        });
        shared = { bounds, scale, allocation };
        if (cacheKey) macroCache.set(cacheKey, shared);
      }
      const { scale, allocation } = shared;
      const previous = { ...layers[index].blocks[slot + ':' + (offset + page)], ...row };
      const secondary = previous.control && previous.control !== 'Off';
      check(
        !secondary || !previous.source2 || previous.source2 === 'Off',
        'Both modulation sources on ' + slot + ' are occupied',
      );
      row.coarse = scale.coarse;
      if ([2, 7, 13].includes(type) && row.fine === undefined) row.fine = 0;
      Object.assign(
        row,
        secondary
          ? { source2: src(allocation), depth_ctrl: src(0), min_depth: scale.depth, max_depth: scale.depth }
          : { control: src(allocation), range: scale.depth },
      );
    }
    for (const [page, row] of byPage)
      if (Object.keys(row).length) {
        edit(index, pitch ? 'pitch' : 'dspBlock', { ...(pitch ? {} : { slot, blockIndex: offset + page }), ...row });
        Object.assign((layers[index].blocks[slot + ':' + (offset + page)] ??= {}), row);
      }
  }
  function setAlgorithm(index, alg) {
    const layer = layers[index];
    const slots = {};
    for (const { slot, allowedFunctions, defaultFunction } of layout(schema, alg)) {
      const page = slot.slice(1);
      const previous = schema.dspFunctions.find((f) => f.id === layer.slots[page]);
      slots[page] = allowedFunctions.includes(previous?.id) ? previous.id : defaultFunction;
      if (slots[page] !== previous?.id) for (let i = 0; i < 3; i++) delete layer.blocks[slot + ':' + i];
    }
    Object.assign(layer, { algorithm: alg, slots });
    edit(index, 'algorithm', { algorithm: alg });
  }
  function layerCommand(index, name, args) {
    const [v, b, c] = args;
    if (['add', 'dup', 'del'].includes(name)) {
      const action = { add: 'add', dup: 'duplicate', del: 'delete' }[name];
      check(name === 'del' ? layers.length > 1 : layers.length < 32, 'Programs require 1–32 layers');
      edit(index, 'layer', { action });
      if (name === 'del') {
        layers.splice(index, 1);
        return Math.min(index, layers.length - 1);
      }
      layers.splice(
        index + 1,
        0,
        name === 'dup'
          ? structuredClone(layers[index])
          : { algorithm: 1, slots: { 1: 62, 4: 1 }, blocks: {} },
      );
      return index + 1;
    }
    if (name === 'keymap') {
      const km = selector(schema.keymaps, v, 'keymap');
      edit(index, 'keymap', { keymap_id: km.id });
      warnings?.push({
        code: 'W_KEYMAP_SWAP_UNSUPPORTED',
        message:
          'Resolved keymap "' +
          km.name +
          '" (' +
          km.id +
          '), but runtime keymap zone swapping is not yet implemented in vast-core; layer ' +
          index +
          ' keeps its patch sample zones. Pick a patch with this keymap via `hobbes patches list --search "' +
          km.name +
          '" --rom-only`.',
      });
    }
    if (name === 'keyRange' || name === 'velRange') {
      const key = name === 'keyRange' ? 'key' : 'vel';
      int(v, 0, key === 'key' ? 127 : 7, name);
      int(b, v, key === 'key' ? 127 : 7, name);
      edit(index, 'layer', { ['lo_' + key]: v, ['hi_' + key]: b });
    }
    if (name === 'transpose') edit(index, 'keymap', { transpose: int(v, -128, 127, name) });
    if (name === 'enable')
      edit(index, 'layer', {
        layer_controls: {
          enable_control: src(v),
          enable_reversed: false,
          enable_min: int(b, -128, 127, name),
          enable_max: int(c, b, 127, name),
        },
      });
    if (name === 'xfade') edit(index, 'layer', { layer_controls: { crossfade_control: src(v) } });
    if (name === 'output') {
      const wire = fields(v, {
        pair: [
          'pair',
          (x) =>
            typeof x === 'number'
              ? int(x, 0, 3, 'pair')
              : ['A', 'B', 'C', 'D'].indexOf(choice(x, ['A', 'B', 'C', 'D'], 'pair')),
        ],
        pan: ['pan', integral(-7, 7)],
        gain: ['gain_db', (x) => int(x / 6, -2, 5, '6 dB gain steps') * 6],
        mode: ['mode', (x) => choice(x, ['Fixed', '+MIDI', 'Auto', 'Reverse'], 'pan mode')],
      });
      edit(index, 'output', { lower: wire, upper: wire });
    }
    if (name === 'alg') setAlgorithm(index, scalar(v));
    if (
      /^f[1-4]$/.test(name) ||
      Object.hasOwn(shorthand, name) ||
      [
        'pitch',
        'playMode',
        'timbreShift',
        'ampenv',
        'env2',
        'env3',
        'naturalEnv',
        'attack',
        'decay',
        'sustain',
        'release',
        'lfo',
        'asr',
        'fun',
      ].includes(name)
    )
      editVoice(index, name, args);
    return index;
  }

  let variants = [0];
  const allTargets = () =>
    variants.length === 1 && variants[0] === 0 && layers.length > 1
      ? layers.map((_, i) => i)
      : variants;
  const findShorthand = (layer, name) => {
    const [, types] = shorthand[name];
    return Object.entries(layer.slots)
      .map(([s, id]) => [s, schema.dspFunctions.find((f) => f.id === id)])
      .find(
        ([page, fn]) =>
          fn?.blockTypes.some((type) => types.includes(type)) &&
          layout(schema, layer.algorithm).some(
            (s) => s.slot === 'F' + page && s.allowedFunctions.includes(fn.id),
          ),
      );
  };
  for (const { name, args } of lane.commands) {
    const [v, b] = args;
    if (['prog', 'ch', 'bus', 'level', 'pan', 'intonation'].includes(name)) continue;
    if (name === 'layer') {
      let index = int(v, 0, layers.length - 1, 'layer index');
      for (const cmd of b) index = layerCommand(index, cmd.name, cmd.args);
      continue;
    }
    if (name === 'alg') {
      const alg = scalar(v);
      if (!isPattern(alg)) {
        for (const index of allTargets()) setAlgorithm(index, alg);
        continue;
      }
      check(variants.length === 1, 'Use one patterned ALG per track');
      const choices = [...new Set(patternValues(alg, Math.max(32, cycles)))];
      check(
        choices.length && choices.length + layers.length - 1 <= 32,
        'ALG variants exceed the 32-layer program limit',
      );
      for (let i = 1; i < choices.length; i++) layerCommand(i - 1, 'dup', []);
      variants = choices.map((a, i) => {
        setAlgorithm(i, a);
        const gateValue = Math.floor((i * 128) / choices.length);
        layerCommand(i, 'enable', [31, gateValue, Math.floor(((i + 1) * 128) / choices.length) - 1]);
        return i;
      });
      control('controlSource', v, 31, (a) => {
        const i = choices.indexOf(a);
        check(i >= 0, 'Unprepared ALG variant ' + a);
        return (Math.floor((i * 128) / choices.length) + 0.5) / 128;
      });
      continue;
    }
    if (['cc', 'data', 'mwheel', 'alt', 'bend', 'wet', 'polypress', 'fxcc', 'muteLayers'].includes(name)) {
      if (name === 'alt') {
        for (const index of allTargets())
          edit(index, 'keymap', { alt_switch: src(24), alternate_method: 'continuous' });
      }
      if (name === 'bend') control('pitchBend', v, undefined, (x) => number(x, -1, 1, 'bend'));
      else if (name === 'wet')
        control('fxWetDry', v, undefined, (x) => Math.round(number(x, 0, 100, 'wet percent')));
      else if (name === 'polypress') control('polyPressure', v);
      else if (name === 'muteLayers')
        control('layerMute', v, undefined, (x) =>
          Array.isArray(x)
            ? x.reduce((mask, i) => (mask | (1 << int(i, 0, 31, 'layer'))) >>> 0, 0)
            : int(x, 0, 0xffffffff, 'layer mute mask'),
        );
      else if (name === 'fxcc') control('fxController', b, cc(v));
      else
        control(
          'controlSource',
          name === 'cc' ? b : v,
          name === 'cc' ? cc(v) : { alt: 24, data: 6, mwheel: 1 }[name],
        );
      continue;
    }
    const targets = name === 'common' ? variants : allTargets();
    const macroCache = targets.length > 1 ? new Map() : null;
    if (Object.hasOwn(shorthand, name) && targets.length > 1) {
      const matched = targets.filter((index) => findShorthand(layers[index], name));
      if (matched.length > 0) {
        for (const index of matched) editVoice(index, name, args, macroCache);
        continue;
      }
    }
    for (const index of targets) editVoice(index, name, args, macroCache);
  }

  function editVoice(index, name, args, macroCache = null) {
    const [v, b, c, d, extra] = args;
    const layer = layers[index];
    if (/^f[1-4]$/.test(name)) {
      const slot = name.toUpperCase(),
        fn = dsp(schema, layer.algorithm, slot, v);
      if (layer.slots[name[1]] !== fn.id) for (let i = 0; i < 3; i++) delete layer.blocks[slot + ':' + i];
      layer.slots[name[1]] = fn.id;
      edit(index, 'algorithm', { slot, function_id: fn.id });
      block(index, slot, fn, b ?? {}, 0, macroCache);
    } else if (Object.hasOwn(shorthand, name)) {
      const [key] = shorthand[name];
      const found = findShorthand(layer, name);
      check(
        found,
        'ALG ' +
          layer.algorithm +
          ' has no compatible ' +
          name +
          ' page. Select ' +
          {
            cutoff: 'ALG 2 F1 2POLE LOWPASS',
            res: 'ALG 2 F1 2POLE LOWPASS',
            sep: 'ALG 1 F1 4POLE LOPASS W/SEP',
            shape: 'ALG 8 F1 SHAPER',
            wrap: 'ALG 8 F1 WRAP',
            pwm: 'ALG 8 F1 PWM',
          }[name] +
          '. Run hobbes schema get --section functions or see docs/vast-reference.md.',
      );
      block(index, 'F' + found[0], found[1], { [key]: v }, 0, macroCache);
    } else if (name === 'pitch') block(index, 'pitch', { name: 'PITCH', blockTypes: [7] }, v, 0, macroCache);
    else if (name === 'keymap') layerCommand(index, name, args);
    else if (name === 'playMode')
      edit(index, 'keymap', { playback_mode: choice(v, schema.playbackModes, name) });
    else if (name === 'timbreShift') edit(index, 'keymap', { timbre_shift: int(v, -128, 127, name) });
    else if (name === 'common')
      edit(
        index,
        'common',
        fields(v, {
          mono: ['mono', bool],
          legato: ['legato', bool],
          globals: ['globals', bool],
          portamento: ['portamento', bool],
          attackPortamento: ['attack_portamento', bool],
          bendRangeCents: ['bend_range_cents', continuous(-7200, 7200)],
          portaRate: ['portamento_keys_per_second', continuous(1, 3000)],
        }),
      );
    else if (name === 'naturalEnv') {
      if (v === false) {
        edit(index, 'envelopeControl', { mode: 'User' });
      } else {
        const rate = (x) =>
          fields(
            x,
            Object.fromEntries(
              ['adjust', 'key_tracking', 'velocity_tracking', 'control', 'depth'].map((k) => [
                k,
                [k, k === 'control' ? src : continuous(0.018, 50)],
              ]),
            ),
          );
        const envOpts = v === true || v === undefined ? {} : v;
        edit(index, 'envelopeControl', {
          ...fields(envOpts, {
            attack: ['attack', rate],
            decay: ['decay', rate],
            release: ['release', rate],
          }),
          mode: 'Natural',
        });
      }
    } else if (['ampenv', 'env2', 'env3', 'attack', 'decay', 'sustain', 'release'].includes(name)) {
      const adsr = { attack: 0, decay: 3, sustain: 3, release: 4 };
      const target = name in adsr ? 'ampenv' : name;
      if (target === 'ampenv') edit(index, 'envelopeControl', { mode: 'User' });
      const spec =
        name in adsr
          ? {
              segments: [
                {
                  index: adsr[name],
                  ...(name === 'sustain'
                    ? { level: Math.round(number(v, 0, 1, name) * 100) }
                    : {
                        time_s: v,
                        ...(name === 'attack' ? { level: 100 } : name === 'release' ? { level: 0 } : {}),
                      }),
                },
                ...(name === 'release'
                  ? [
                      { index: 5, level: 0, time_s: 0 },
                      { index: 6, level: 0, time_s: 0 },
                    ]
                  : []),
              ],
            }
          : v;
      const row = envelope(target, spec, b);
      if (row.loop_type !== undefined) choice(row.loop_type, schema.envLoopTypes, 'envelope loop');
      edit(index, 'envelope', row);
    } else if (['lfo', 'asr', 'fun'].includes(name)) {
      const idx = int(v, 1, name === 'fun' ? 4 : 2, name) - 1;
      const funObj = name === 'fun' && isPlainObject(b);
      const opts = name === 'fun' ? (funObj ? b : (extra ?? {})) : b;
      const rules = { global: ['global', bool] };
      if (name === 'lfo')
        Object.assign(rules, {
          shape: [
            'shape',
            (x) =>
              choice(
                x,
                schema.lfoShapes.map((s) => s.name),
                'LFO shape',
              ),
          ],
          minRate: ['min_rate', integral(0, 255)],
          maxRate: ['max_rate', integral(0, 255)],
          phase: ['phase', integral(0, 3)],
          rateCtrl: ['rate_ctrl', src],
        });
      if (name === 'asr')
        Object.assign(rules, {
          trigger: ['trigger', src],
          mode: ['mode', (x) => choice(x, ['Normal', 'Hold', 'Repeat'], 'ASR mode')],
          ...Object.fromEntries(
            ['delay', 'attack', 'release'].map((k) => [k, [k + '_s', continuous(0, 60)]]),
          ),
        });
      if (funObj)
        Object.assign(rules, {
          op: [
            'operation',
            (x) =>
              choice(
                x,
                schema.funOperations.map((f) => f.name),
                'FUN operation',
              ),
          ],
          a: ['arg_a', src],
          b: ['arg_b', src],
        });
      const values = fields(opts, rules);
      check(!values.global || idx % 2 === 1, 'Only even-numbered modulators have global variants');
      if (name === 'fun' && !funObj)
        Object.assign(values, {
          operation: choice(
            b,
            schema.funOperations.map((f) => f.name),
            'FUN operation',
          ),
          arg_a: src(c),
          arg_b: src(d),
        });
      else if (funObj) {
        check(values.operation !== undefined, 'fun requires an op field');
        values.arg_a ??= src('Off');
        values.arg_b ??= src('Off');
      }
      edit(index, name, { index: idx, active: true, ...values });
    }
  }
  return { edits, controls };
}

import { check } from './vastValidator.mjs';

export function compileToSongTracks(compiled, { title = 'Strudel Song' } = {}) {
  check(compiled.ok, 'Bake requires a valid score');
  check(
    typeof title === 'string' &&
      title.length > 0 &&
      [...title].length <= 32 &&
      !/[\x00-\x1f\x7f]/.test(title),
    'Song title requires 1–32 printable characters',
  );
  const plan = compiled.vastPlan;
  const tick = (frame) => Math.round((frame * 384 * compiled.bpm) / (44100 * 60));
  const tracks = plan.channels.map((part, index) => {
    check(part.gainDB <= 0, 'Song track gain (K2000 CC7) supports −48 to 0 dB; pull louder parts down or boost inside VAST with .f4("AMP", { gain: 6 })');
    const pair = ['A', 'B', 'C', 'D'].indexOf(plan.audio.channelOutputPairs[part.channel]);
    return {
      index,
      name: compiled.channelMap.find((c) => c.channel === part.channel).name.slice(0, 32),
      channel: part.channel,
      patchID: part.patch,
      status: 'play',
      solo: false,
      gainDB: part.gainDB,
      pan: part.pan,
      ...(pair >= 0 ? { outputPairOverride: pair } : {}),
      events: [],
    };
  });
  const byChannel = new Map(tracks.map((t) => [t.channel, t])),
    held = new Map();
  for (const event of plan.events) {
    const { channel, kind, data1, data2, sampleFrame } = event,
      track = byChannel.get(channel);
    if (!track) continue;
    const at = tick(sampleFrame),
      key = channel + '/' + data1;
    const row = { id: 'e' + String(track.events.length).padStart(6, '0'), tick: at, kind };
    if (kind === 'noteOn') {
      Object.assign(row, {
        kind: 'note',
        note: data1,
        velocity: Math.max(1, Math.round(data2 * 127)),
        durationTicks: 1,
      });
      if (!held.has(key)) held.set(key, []);
      held.get(key).push(row);
    } else if (kind === 'noteOff') {
      const note = held.get(key)?.shift();
      if (note) note.durationTicks = Math.max(1, at - note.tick);
      continue;
    } else if (kind === 'controlSource')
      Object.assign(row, { kind: 'cc', controller: data1, value: Math.round(data2 * 127) });
    else if (kind === 'polyPressure') Object.assign(row, { note: data1, value: Math.round(data2 * 127) });
    else if (kind === 'pitchBend') row.value = Math.round(8192 + data2 * (data2 >= 0 ? 8191 : 8192));
    else continue;
    check(track.events.length < 16384, 'Song track limit is 16384 events');
    track.events.push(row);
  }
  return {
    name: title,
    ppq: 384,
    bpm: compiled.bpm,
    lengthBars: Math.max(1, Math.ceil((compiled.cycles * compiled.beatsPerCycle) / 4)),
    tracks,
  };
}

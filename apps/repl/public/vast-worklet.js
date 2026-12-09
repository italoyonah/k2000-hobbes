const enc = typeof TextEncoder !== "undefined" ? new TextEncoder() : null;

function encodeUtf8(str) {
  if (enc) return enc.encode(str);
  const out = [];
  for (let i = 0; i < str.length; i++) {
    let c = str.charCodeAt(i);
    if (c < 0x80) out.push(c);
    else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 0x3f));
    else out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
  }
  return new Uint8Array(out);
}

class VastWorkletProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.exports = null;
    this.enginePtr = 0;
    this.leftPtr = 0;
    this.rightPtr = 0;
    this.cachedBuffer = null;
    this.leftView = null;
    this.rightView = null;

    this.port.onmessage = async (event) => {
      const msg = event.data;
      if (!msg) return;
      try {
        if (msg.type === "init") {
          const { instance } = await WebAssembly.instantiate(msg.wasmBytes, {});
          this.exports = instance.exports;
          this.enginePtr = this.exports.vast_new();
          this.exports.vast_set_sample_rate(this.enginePtr, sampleRate);
          this.leftPtr = this.exports.vast_left_ptr(this.enginePtr);
          this.rightPtr = this.exports.vast_right_ptr(this.enginePtr);

          let pcmLoaded = false;
          if (msg.pcmRomBytes) {
            const rc = this.withBytes(new Uint8Array(msg.pcmRomBytes), (ptr, len) =>
              this.exports.vast_load_pcm_rom(this.enginePtr, ptr, len),
            );
            pcmLoaded = rc === 0 && this.exports.vast_is_pcm_loaded(this.enginePtr) === 1;
          }
          let factoryEffectsCount = 0;
          if (msg.factoryEffectsBytes) {
            const rc = this.withBytes(new Uint8Array(msg.factoryEffectsBytes), (ptr, len) =>
              this.exports.vast_load_factory_effects(this.enginePtr, ptr, len),
            );
            if (rc > 0) factoryEffectsCount = rc;
          }
          if (msg.testToneHz) {
            this.exports.vast_set_test_tone(this.enginePtr, msg.testToneHz, msg.testToneGain ?? 0.25);
          }
          this.port.postMessage({
            type: "ready",
            pcmLoaded,
            factoryEffectsCount,
            sampleRate,
            ownerTablesLen: this.exports.vast_owner_tables_len(),
          });
          return;
        }

        if (!this.exports || !this.enginePtr) return;

        switch (msg.type) {
          case "registerRamWav": {
            const keyBytes = encodeUtf8(String(msg.key || ""));
            const wavBytes = new Uint8Array(msg.wavBytes);
            const rc = this.withBytes(keyBytes, (kp, kl) =>
              this.withBytes(wavBytes, (wp, wl) =>
                this.exports.vast_register_ram_wav(this.enginePtr, kp, kl, wp, wl),
              ),
            );
            if (msg.reqId !== undefined) this.port.postMessage({ type: "ack", reqId: msg.reqId, ok: rc === 0, rc });
            break;
          }
          case "selectPatch": {
            const idBytes = encodeUtf8(String(msg.patchId || ""));
            const jsonBytes = encodeUtf8(typeof msg.patchJson === "string" ? msg.patchJson : JSON.stringify(msg.patchJson));
            const rc = this.withBytes(idBytes, (ip, il) =>
              this.withBytes(jsonBytes, (jp, jl) =>
                this.exports.vast_select_patch_json(this.enginePtr, msg.channel ?? 0, ip, il, jp, jl),
              ),
            );
            if (msg.reqId !== undefined) this.port.postMessage({ type: "ack", reqId: msg.reqId, ok: rc === 0, rc });
            break;
          }
          case "editProgram": {
            const jsonBytes = encodeUtf8(typeof msg.edits === "string" ? msg.edits : JSON.stringify(msg.edits));
            const rc = this.withBytes(jsonBytes, (jp, jl) =>
              this.exports.vast_edit_program_json(this.enginePtr, msg.channel ?? 0, jp, jl),
            );
            if (msg.reqId !== undefined) this.port.postMessage({ type: "ack", reqId: msg.reqId, ok: rc === 0, rc });
            break;
          }
          case "setChannelMix":
            this.exports.vast_set_channel_mix(this.enginePtr, msg.channel ?? 0, msg.gainDB ?? 0, msg.pan ?? 0);
            break;
          case "setChannelOutputPair":
            this.exports.vast_set_channel_output_pair(this.enginePtr, msg.channel ?? 0, msg.pair ?? -1);
            break;
          case "setBusFolddown":
            this.exports.vast_set_bus_folddown(this.enginePtr, msg.b ? 1 : 0, msg.c ? 1 : 0, msg.d ? 1 : 0);
            break;
          case "setMaster": {
            const jsonBytes = encodeUtf8(typeof msg.master === "string" ? msg.master : JSON.stringify(msg.master));
            this.withBytes(jsonBytes, (jp, jl) => this.exports.vast_set_master_json(this.enginePtr, jp, jl));
            break;
          }
          case "setEffect": {
            const jsonBytes = encodeUtf8(typeof msg.effect === "string" ? msg.effect : JSON.stringify(msg.effect));
            const rc = this.withBytes(jsonBytes, (jp, jl) => this.exports.vast_set_effect_json(this.enginePtr, jp, jl));
            if (msg.reqId !== undefined) this.port.postMessage({ type: "ack", reqId: msg.reqId, ok: rc === 0, rc });
            break;
          }
          case "setEffectWetDry":
            this.exports.vast_set_effect_wet_dry(this.enginePtr, msg.percent ?? 50);
            break;
          case "setEffectBypass":
            this.exports.vast_set_effect_bypass(this.enginePtr, msg.bypassed ? 1 : 0);
            break;
          case "setTempo":
            this.exports.vast_set_tempo(this.enginePtr, msg.bpm ?? 120);
            break;
          case "noteOn":
            this.exports.vast_note_on(this.enginePtr, msg.channel ?? 0, msg.midi ?? 60, msg.velocity ?? 0.8);
            if (msg.reqId !== undefined) this.port.postMessage({ type: "ack", reqId: msg.reqId, ok: true });
            break;
          case "noteOff":
            this.exports.vast_note_off(this.enginePtr, msg.channel ?? 0, msg.midi ?? 60, msg.relVel ?? 0);
            break;
          case "cc":
            this.exports.vast_control_source(this.enginePtr, msg.channel ?? 0, msg.source ?? 1, msg.value ?? 0);
            break;
          case "pitchBend":
            this.exports.vast_pitch_bend(this.enginePtr, msg.channel ?? 0, msg.value ?? 0);
            break;
          case "hush":
            this.exports.vast_hush(this.enginePtr);
            break;
          case "panic":
            this.exports.vast_panic(this.enginePtr);
            break;
          case "testTone":
            this.exports.vast_set_test_tone(this.enginePtr, msg.freqHz ?? 0, msg.gain ?? 0);
            break;
        }
      } catch (err) {
        this.port.postMessage({ type: "error", reqId: msg.reqId, message: String(err?.message ?? err) });
      }
    };
  }

  withBytes(bytes, fn) {
    const ptr = this.exports.vast_alloc(bytes.byteLength);
    try {
      new Uint8Array(this.exports.memory.buffer, ptr, bytes.byteLength).set(bytes);
      return fn(ptr, bytes.byteLength);
    } finally {
      this.exports.vast_dealloc(ptr, bytes.byteLength);
    }
  }

  refreshViews() {
    const buf = this.exports.memory.buffer;
    if (buf !== this.cachedBuffer) {
      this.cachedBuffer = buf;
      this.leftView = new Float32Array(buf, this.leftPtr, 128);
      this.rightView = new Float32Array(buf, this.rightPtr, 128);
    }
  }

  process(_inputs, outputs) {
    const out = outputs[0];
    if (!out || !out.length) return true;
    if (!this.exports || !this.enginePtr) {
      for (const ch of out) ch.fill(0);
      return true;
    }
    this.exports.vast_render_128(this.enginePtr);
    this.refreshViews();
    const outL = out[0];
    const outR = out[1] ?? out[0];
    const n = Math.min(128, outL.length);
    outL.set(this.leftView.subarray(0, n));
    if (outR !== outL) outR.set(this.rightView.subarray(0, n));
    return true;
  }
}

registerProcessor("vast-k2000-processor", VastWorkletProcessor);

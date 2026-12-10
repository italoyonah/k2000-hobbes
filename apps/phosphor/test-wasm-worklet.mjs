import assert from "node:assert/strict";
import http from "node:http";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { join } from "node:path";

const REPO_ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const require = createRequire(process.env.PLAYWRIGHT_PKG_JSON || `${REPO_ROOT}/../holophonor/site/package.json`);
const { chromium } = require("playwright-core");

const PUB = `${REPO_ROOT}/apps/phosphor/public`;
const BUNDLE = `${REPO_ROOT}/assets/bundle`;

const server = http.createServer(async (req, res) => {
  try {
    if (req.url === "/") {
      res.writeHead(200, { "Content-Type": "text/html" });
      res.end("<!doctype html><html><body>vast-wasm K2000 worklet test</body></html>");
    } else if (req.url === "/vast-worklet.js") {
      res.writeHead(200, { "Content-Type": "application/javascript" });
      res.end(await readFile(join(PUB, "vast-worklet.js")));
    } else if (req.url === "/vast_wasm.wasm") {
      res.writeHead(200, { "Content-Type": "application/wasm" });
      res.end(await readFile(join(PUB, "vast_wasm.wasm")));
    } else if (req.url.startsWith("/bundle/")) {
      const rel = req.url.slice("/bundle/".length);
      res.writeHead(200, { "Content-Type": "application/octet-stream" });
      res.end(await readFile(join(BUNDLE, rel)));
    } else {
      res.writeHead(404);
      res.end();
    }
  } catch (e) {
    res.writeHead(500);
    res.end(String(e));
  }
});

await new Promise((r) => server.listen(0, "127.0.0.1", r));
const port = server.address().port;

const browser = await chromium.launch({
  headless: true,
  executablePath:
    process.env.PLAYWRIGHT_CHROMIUM_PATH || `${process.env.HOME}/Library/Caches/ms-playwright/chromium_headless_shell-1208/chrome-headless-shell-mac-arm64/chrome-headless-shell`,
});

try {
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${port}/`);

  for (const sr of [44100, 48000]) {
    const result = await page.evaluate(async (sampleRate) => {
      const [wasmBytes, pcmRomBytes, factoryEffectsBytes, bankGzBuf] = await Promise.all([
        fetch("/vast_wasm.wasm").then((r) => r.arrayBuffer()),
        fetch("/bundle/k2000_pcm.bin").then((r) => r.arrayBuffer()),
        fetch("/bundle/factory-effects.json").then((r) => r.arrayBuffer()),
        fetch("/bundle/banks/POLYSIX.KRZ.json.gz").then((r) => r.arrayBuffer()),
      ]);

      // Decompress real K2000 bank in browser via DecompressionStream
      const ds = new DecompressionStream("gzip");
      const bankText = await new Response(new Response(bankGzBuf).body.pipeThrough(ds)).text();
      const patches = JSON.parse(bankText);
      const patch = patches.find((p) => p.record_id === "0x90d5") || patches[0];

      const ctx = new OfflineAudioContext(2, Math.round(sampleRate * 0.35), sampleRate);
      await ctx.audioWorklet.addModule("/vast-worklet.js");
      const node = new AudioWorkletNode(ctx, "vast-k2000-processor", {
        numberOfInputs: 0,
        numberOfOutputs: 1,
        outputChannelCount: [2],
      });
      node.connect(ctx.destination);

      let reqSeq = 0;
      const pending = new Map();
      const ready = await new Promise((resolve, reject) => {
        node.port.onmessage = (e) => {
          const d = e.data;
          if (d?.type === "ready") resolve(d);
          else if (d?.type === "ack" && pending.has(d.reqId)) {
            const p = pending.get(d.reqId);
            pending.delete(d.reqId);
            p.resolve(d);
          } else if (d?.type === "error") reject(new Error(d.message));
        };
        node.port.postMessage(
          { type: "init", wasmBytes, pcmRomBytes, factoryEffectsBytes },
          [wasmBytes, pcmRomBytes, factoryEffectsBytes],
        );
      });

      const sendReq = (msg) =>
        new Promise((resolve) => {
          const reqId = ++reqSeq;
          pending.set(reqId, { resolve });
          node.port.postMessage({ ...msg, reqId });
        });

      // Load authentic Poly6 Saw Bass 1 + apply ALG 10 Hobbes edits + DigiTech Sweet Hall reverb
      const selAck = await sendReq({
        type: "selectPatch",
        channel: 0,
        patchId: "POLYSIX.KRZ:0x90d5",
        patchJson: patch,
      });
      const editAck = await sendReq({
        type: "editProgram",
        channel: 0,
        edits: [
          { section: "algorithm", layerIndex: 0, algorithm: 10 },
          { section: "algorithm", layerIndex: 0, slot: "F1", function_id: 27 },
          { section: "algorithm", layerIndex: 0, slot: "F3", function_id: 15 },
          { section: "algorithm", layerIndex: 0, slot: "F4", function_id: 49 },
        ],
      });
      const fxAck = await sendReq({
        type: "setEffect",
        effect: { mode: "master", presetId: 1, wetDryPercent: 35 },
      });

      node.port.postMessage({ type: "setChannelMix", channel: 0, gainDB: -8, pan: 0 });
      node.port.postMessage({ type: "setTempo", bpm: 120 });
      await sendReq({ type: "noteOn", channel: 0, midi: 48, velocity: 0.88 });
      await sendReq({ type: "noteOn", channel: 0, midi: 55, velocity: 0.78 });

      const rendered = await ctx.startRendering();
      const chL = rendered.getChannelData(0);
      const chR = rendered.getChannelData(1);
      let sumSqL = 0,
        sumSqR = 0,
        peakL = 0,
        peakR = 0,
        nans = 0,
        clips = 0;
      for (let i = 0; i < chL.length; i++) {
        if (!Number.isFinite(chL[i]) || !Number.isFinite(chR[i])) nans++;
        if (Math.abs(chL[i]) > 1 || Math.abs(chR[i]) > 1) clips++;
        sumSqL += chL[i] * chL[i];
        sumSqR += chR[i] * chR[i];
        peakL = Math.max(peakL, Math.abs(chL[i]));
        peakR = Math.max(peakR, Math.abs(chR[i]));
      }
      return {
        ready,
        selOk: selAck.ok,
        editOk: editAck.ok,
        fxOk: fxAck.ok,
        frames: chL.length,
        rmsL: Math.sqrt(sumSqL / chL.length),
        rmsR: Math.sqrt(sumSqR / chR.length),
        peakL,
        peakR,
        nans,
        clips,
      };
    }, sr);

    assert.equal(result.ready.pcmLoaded, true, `PCM ROM failed at ${sr} Hz`);
    assert.ok(result.ready.factoryEffectsCount >= 40, `Expected >=40 factory effects, got ${result.ready.factoryEffectsCount}`);
    assert.equal(result.ready.ownerTablesLen, 217321);
    assert.equal(result.selOk, true, "selectPatch failed");
    assert.equal(result.editOk, true, "editProgram failed");
    assert.equal(result.fxOk, true, "setEffect failed");
    assert.equal(result.nans, 0);
    assert.equal(result.clips, 0);
    assert.ok(result.rmsL > 0.005 && result.rmsR > 0.005, `Expected real K2000 audio, rmsL=${result.rmsL} rmsR=${result.rmsR}`);
    assert.ok(result.peakL > 0.02 && result.peakR > 0.02, `Expected real K2000 peak, peakL=${result.peakL} peakR=${result.peakR}`);
    console.log(
      `PASS K2000 VAST WASM AudioWorklet @ ${sr} Hz: pcmLoaded=true, fxPresets=${result.ready.factoryEffectsCount}, ALG10+SweetHall rms=(${result.rmsL.toFixed(4)}, ${result.rmsR.toFixed(4)}) peak=(${result.peakL.toFixed(4)}, ${result.peakR.toFixed(4)}) nans=0 clips=0`,
    );
  }
} finally {
  await browser.close();
  await new Promise((r) => server.close(r));
}

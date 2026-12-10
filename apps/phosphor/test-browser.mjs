import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";

const REPO_ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const require = createRequire(process.env.PLAYWRIGHT_PKG_JSON || `${REPO_ROOT}/../holophonor/site/package.json`);
const { chromium } = require("playwright-core");

const PORT = 5178;
const vite = spawn("npm", ["--workspace", "@krz/phosphor", "run", "dev", "--", "--port", String(PORT)], {
  cwd: REPO_ROOT,
  stdio: ["ignore", "pipe", "pipe"],
});

await new Promise((resolve, reject) => {
  const timer = setTimeout(() => reject(new Error("Vite startup timeout")), 15000);
  const onData = (d) => {
    if (d.toString().includes(String(PORT))) {
      clearTimeout(timer);
      resolve();
    }
  };
  vite.stdout.on("data", onData);
  vite.stderr.on("data", onData);
});

let browser;
try {
  browser = await chromium.launch({
    headless: true,
    args: ["--enable-webgl", "--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
    executablePath:
      process.env.PLAYWRIGHT_CHROMIUM_PATH ||
      `${process.env.HOME}/Library/Caches/ms-playwright/chromium_headless_shell-1208/chrome-headless-shell-mac-arm64/chrome-headless-shell`,
  });
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await context.newPage();

  const pageErrors = [];
  page.on("pageerror", (e) => {
    console.error("PAGEERROR:", e.message);
    pageErrors.push(e.message);
  });

  await page.goto(`http://127.0.0.1:${PORT}/?nobardo`, { waitUntil: "networkidle" });

  // 1. Phosphor mounts WebGL2 CrtRenderer + CodeMirror + zero-install WASM K2000 backend
  await page.waitForFunction(
    () => window.__phos?.ready === true && window.__phos.backend?.kind !== "preview",
    { timeout: 15000 },
  );
  const bootDiag = await page.evaluate(() => ({
    diag: window.__phos.diagnostics,
    backend: window.__phos.backend,
    status: window.__phos.status(),
    editorVisible: !!document.querySelector("#editor .cm-editor"),
    lines: document.querySelectorAll("#editor .cm-line").length,
  }));

  assert.equal(bootDiag.diag.available, true, "WebGL2 CrtRenderer must be active");
  assert.ok(bootDiag.diag.frameCount >= 1, "CrtRenderer must render frames");
  assert.ok(bootDiag.diag.sceneUploads >= 1, "Direct uploadSignal must upload frames");
  assert.equal(bootDiag.backend.kind, "wasm", `Expected WASM backend, got ${bootDiag.backend.kind}`);
  assert.equal(bootDiag.editorVisible, true, "CodeMirror editor missing");
  assert.ok(bootDiag.lines >= 5, `Expected starter score lines, got ${bootDiag.lines}`);
  console.log(
    `PASS 1: Phosphor booted (WASM K2000, WebGL2 CRT ${bootDiag.diag.width}x${bootDiag.diag.height}, meanFrameMs=${bootDiag.diag.meanFrameMs.toFixed(2)}ms)`,
  );

  // 2. Verify idle caret throttling keeps GPU load low at rest (~24fps cap, not 60fps spin)
  await page.evaluate(() => window.__phos.light.setIdleBreath(true));
  await page.waitForTimeout(350); // let initial persistence settle
  const fBefore = await page.evaluate(() => window.__phos.diagnostics.frameCount);
  await page.waitForTimeout(420);
  const fAfter = await page.evaluate(() => window.__phos.diagnostics.frameCount);
  const idleDelta = fAfter - fBefore;
  assert.ok(idleDelta >= 3 && idleDelta <= 14, `Expected throttled idle cadence (3..14 frames in 420ms), got ${idleDelta}`);
  console.log(`PASS 2: Idle CP 1919 caret throttled cleanly (${idleDelta} frames / 420 ms)`);

  // 3. Evaluate starter score via Play button -> compiles strictly & plays via WASM K2000
  await page.click("#btn-play");
  await page.waitForFunction(() => window.__phos.compiled?.ok === true && window.__phos.status().includes("PLAYING"), {
    timeout: 10000,
  });
  const playInfo = await page.evaluate(() => ({
    compiled: window.__phos.compiled,
    status: window.__phos.status(),
    meanFrameMs: window.__phos.diagnostics.meanFrameMs,
  }));
  assert.equal(playInfo.compiled.ok, true);
  assert.ok(playInfo.compiled.channelMap.length >= 1, "Expected >=1 K2000 channel");
  console.log(
    `PASS 3: Phosphor live evaluation running (${playInfo.status}, channels=${playInfo.compiled.channelMap.length}, meanFrameMs=${playInfo.meanFrameMs.toFixed(2)}ms)`,
  );

  // 4. Graceful stop (release tail) + hard stop
  await page.click("#btn-stop");
  await page.waitForFunction(
    () => window.__phos.status().includes("RELEASING") || window.__phos.status().includes("READY"),
    { timeout: 5000 },
  );
  await page.click("#btn-stop");
  await page.waitForFunction(() => window.__phos.status().includes("READY"), { timeout: 5000 });
  console.log("PASS 4: Graceful Stop -> Hard Stop transition clean");

  assert.equal(pageErrors.length, 0, `Unexpected page errors: ${pageErrors.join("; ")}`);
  console.log("ALL PHOSPHOR BROWSER GATES PASSED!");
} finally {
  if (browser) await browser.close();
  vite.kill("SIGTERM");
}

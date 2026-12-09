import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { createHobbesServer } from "../../server/server.mjs";

const REPO_ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const require = createRequire(process.env.PLAYWRIGHT_PKG_JSON || `${REPO_ROOT}/../holophonor/site/package.json`);
const { chromium } = require("playwright-core");

const srv = await createHobbesServer({ port: 4175, enableAudioPower: false });
const vite = spawn("npm", ["--workspace", "@krz/repl", "run", "dev", "--", "--port", "5175"], {
  cwd: REPO_ROOT,
  stdio: ["ignore", "pipe", "pipe"],
});

// Wait for Vite to be ready
await new Promise((resolve, reject) => {
  const timer = setTimeout(() => reject(new Error("Vite startup timeout")), 15000);
  vite.stdout.on("data", (d) => {
    if (d.toString().includes("5175")) {
      clearTimeout(timer);
      resolve();
    }
  });
});

let browser;
try {
  browser = await chromium.launch({
    headless: true,
    args: ["--enable-webgl", "--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
    executablePath:
      process.env.PLAYWRIGHT_CHROMIUM_PATH || `${process.env.HOME}/Library/Caches/ms-playwright/chromium_headless_shell-1208/chrome-headless-shell-mac-arm64/chrome-headless-shell`,
  });
  const context = await browser.newContext();
  const page = await context.newPage();

  // Stub external unpkg hydra-synth load cleanly so headless test is 100% deterministic offline too
  await page.route("https://unpkg.com/hydra-synth*", async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/javascript",
      body: `
        window.Hydra = class MockHydra {
          constructor(cfg) {
            this.cfg = cfg;
            this.synth = { s0: { init() {}, clear() {} } };
            const chain = new Proxy(function(){}, {
              apply() { return chain; },
              get(_t, p) { return p === "then" ? undefined : chain; }
            });
            for (const k of ["osc","shape","noise","voronoi","solid","gradient","src","render","o0","o1","o2","o3","s0","s1","s2","s3"]) {
              window[k] = chain;
            }
            window.a = { fft: [0,0,0,0], setBins(){}, setSmooth(){}, setScale(){}, setCutoff(){} };
            window.__hydraInitialized = true;
          }
          hush() {}
        };
      `,
    });
  });

  const pageErrors = [];
  page.on("pageerror", (e) => { console.error("PAGEERROR:", e.message); pageErrors.push(e.message); });
  page.on("console", (m) => { if (m.type() === "error" || m.type() === "warning") console.log("CONSOLE", m.type(), m.text()); });

  await page.goto("http://127.0.0.1:5175/", { waitUntil: "networkidle" });

  // 1. Engine connected to native K2000 bridge + StrudelMirror syntax editor mounted
  await page.waitForFunction(() =>
    document.getElementById("badge-engine")?.textContent?.includes("NATIVE K2000"),
  );
  const patchCount = await page.textContent("#patch-count");
  assert.match(patchCount, /2377 \/ 2377/, `Expected 2377 patches, got ${patchCount}`);
  assert.ok(await page.locator("#editor-root .cm-editor").isVisible(), "CodeMirror StrudelMirror not visible");
  assert.ok((await page.locator("#editor-root .cm-line").count()) > 5, "Editor lines missing");
  console.log("PASS 1: Browser REPL connected to NATIVE K2000 bridge with 2,377 patches & StrudelMirror mounted");

  // 2. Patch picker search + click insert
  await page.fill("#patch-search", "Poly6 Saw Bass 1");
  await page.waitForFunction(() => document.querySelectorAll(".patch-row").length >= 1);
  const filteredText = await page.textContent("#patch-count");
  assert.ok(!filteredText.startsWith("2377"), `Expected filtered patch list, got ${filteredText}`);
  console.log("PASS 2: Patch picker search filters live (" + filteredText + ")");

  // 3. Evaluate Recipe 0: Hybrid K2000 Acid + Strudel Drums + Hydra
  await page.click("#btn-play");
  await page.waitForFunction(() =>
    document.getElementById("badge-stats")?.textContent?.includes("HYBRID · K2:1 · WEB:1"),
    { timeout: 5000 }
  );
  await page.waitForFunction(() => window.__hydraInitialized === true, { timeout: 10000 });
  assert.ok(await page.locator("#hydra-canvas").count() === 1, "Hydra canvas not mounted");
  console.log("PASS 3: Hybrid (K2000 + Superdough + Hydra) evaluated live:", await page.textContent("#badge-stats"));

  // 4. Switch to Pure Strudel + Hydra recipe (index 4) and evaluate
  await page.selectOption("#recipe-select", "4");
  await page.click("#btn-play");
  await page.waitForFunction(() =>
    document.getElementById("badge-stats")?.textContent?.includes("HYBRID · K2:0 · WEB:2"),
  );
  console.log("PASS 4: Pure Strudel + Hydra drop-in evaluated live:", await page.textContent("#badge-stats"));

  // 5. Switch to Strict K2000 recipe (index 1) and evaluate
  await page.selectOption("#recipe-select", "1");
  await page.click("#btn-play");
  await page.waitForFunction(() =>
    document.getElementById("badge-stats")?.textContent?.includes("STRICT · K2:1 · WEB:0"),
  );
  console.log("PASS 5: Strict K2000 ALG 10 score evaluated live:", await page.textContent("#badge-stats"));

  // 6. Test Strict mode rejection in the live browser UI
  await page.evaluate(() => {
    const cm = document.querySelector("#editor-root .cm-content");
    cm.focus();
  });
  // Select strict mode and inject WebAudio-only .lpf(800) via editor
  await page.keyboard.press("Meta+A");
  await page.keyboard.type(`note("c3 e3").prog("Poly6 Saw Bass 1").lpf(800)`);
  await page.click("#btn-play");
  await page.waitForFunction(() => !document.getElementById("diagnostics")?.hidden);
  const diagText = await page.textContent("#diagnostics");
  assert.match(diagText, /lpf/i, `Expected strict K2000 diagnostic, got ${diagText}`);
  console.log("PASS 6: Strict mode shows educational K2000 diagnostic in browser:", diagText.trim());

  // 7. HUSH cleanly stops playback
  await page.click("#btn-stop");
  await page.waitForFunction(() => document.getElementById("badge-stats")?.textContent === "HUSHED");
  console.log("PASS 7: HUSH cleanly stopped live playback");

  assert.deepEqual(pageErrors, [], `Unexpected page errors: ${pageErrors.join("; ")}`);
  console.log("ALL 7 BROWSER E2E CHECKS PASSED WITH ZERO PAGE ERRORS!");
} finally {
  if (browser) await browser.close();
  vite.kill("SIGTERM");
  await srv.close();
}

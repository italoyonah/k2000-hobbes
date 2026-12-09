import * as strudelCore from "@strudel/core";
import * as strudelMini from "@strudel/mini";
import * as strudelTonal from "@strudel/tonal";
import * as strudelDraw from "@strudel/draw";
import * as strudelWebaudio from "@strudel/webaudio";
import { StrudelMirror } from "@strudel/codemirror";
import { autocompletion } from "@codemirror/autocomplete";
import { StateEffect } from "@codemirror/state";
import {
  compileHobbes,
  createBrowserHydraBindings,
  createHobbesCompletionSource,
  hobbesTranspiler,
  registerHobbesControls,
  registerHobbesTranspilerPlugin,
} from "@krz/hobbes";
import { K2000Backend, parseMidiNote } from "./k2000Backend.js";
import { RECIPES } from "./recipes.js";

registerHobbesControls();
registerHobbesTranspilerPlugin();

const backend = new K2000Backend();
let currentMode = "hybrid";
let hydraBindings = null;
let latestCompile = null;
let mirror = null;

const elEditorRoot = document.getElementById("editor-root");
const elDiag = document.getElementById("diagnostics");
const elBadgeEngine = document.getElementById("badge-engine");
const elBadgeStats = document.getElementById("badge-stats");
const elPatchList = document.getElementById("patch-list");
const elPatchCount = document.getElementById("patch-count");
const elPatchSearch = document.getElementById("patch-search");
const elPatchDrawer = document.getElementById("patch-drawer");
const elRecipeSelect = document.getElementById("recipe-select");
const elModeButtons = [...document.querySelectorAll("[data-mode]")];

function showDiagnostic(kind, lines) {
  if (!lines || !lines.length) {
    elDiag.hidden = true;
    elDiag.innerHTML = "";
    return;
  }
  elDiag.hidden = false;
  elDiag.className = "diagnostics " + kind;
  elDiag.textContent = lines.join("\n");
}

function setMode(mode) {
  currentMode = mode;
  for (const btn of elModeButtons) {
    btn.classList.toggle("active", btn.dataset.mode === mode);
  }
}

function renderPatchList(query = "") {
  const patches = backend.schema?.catalog?.patches ?? [];
  const q = query.trim().toLowerCase();
  const filtered = q
    ? patches.filter(
        (p) =>
          p.name?.toLowerCase().includes(q) ||
          p.id?.toLowerCase().includes(q) ||
          String(p.algorithm ?? "").includes(q),
      )
    : patches;
  elPatchCount.textContent = `${filtered.length} / ${patches.length}`;
  const slice = filtered.slice(0, 250);
  elPatchList.innerHTML = "";
  const frag = document.createDocumentFragment();
  for (const patch of slice) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "patch-row";
    row.innerHTML = `<span class="patch-name"></span><span class="patch-meta"></span>`;
    row.querySelector(".patch-name").textContent = patch.name;
    row.querySelector(".patch-meta").textContent = `ALG ${patch.algorithm ?? "?"} · ${patch.id}`;
    row.onclick = () => insertOrReplaceProg(patch.name);
    frag.appendChild(row);
  }
  elPatchList.appendChild(frag);
}

function insertOrReplaceProg(name) {
  if (!mirror?.editor) return;
  const view = mirror.editor;
  const { from, to } = view.state.selection.main;
  const snippet = `.prog(${JSON.stringify(name)})`;
  view.dispatch({
    changes: { from, to, insert: snippet },
    selection: { anchor: from + snippet.length },
  });
  view.focus();
}

async function boot() {
  await backend.init();
  elBadgeEngine.textContent =
    backend.kind === "native"
      ? "ENGINE: NATIVE K2000"
      : backend.kind === "wasm"
        ? "ENGINE: RUST WASM"
        : "ENGINE: BROWSER PREVIEW";
  renderPatchList();

  // Populate recipes
  RECIPES.forEach((r, idx) => {
    elRecipeSelect.add(new Option(r.name, String(idx)));
  });

  hydraBindings = await createBrowserHydraBindings({
    getCycleTime: () => strudelCore.getTime(),
  });

  const prebake = async () => {
    await strudelCore.evalScope(
      strudelCore,
      strudelMini,
      strudelTonal,
      strudelDraw,
      strudelWebaudio,
      hydraBindings,
      {
        k2master: () => strudelCore.silence,
        k2fx: () => strudelCore.silence,
        k2bus: () => strudelCore.silence,
        fxcc: () => strudelCore.silence,
        k2mode: (m) => {
          setMode(m);
          return strudelCore.silence;
        },
        fxv: (spec, opts) => strudelCore.silence,
      },
    );
    await Promise.all([
      strudelWebaudio.initAudioOnFirstClick(),
      strudelWebaudio.registerSynthSounds(),
    ]);
  };

  mirror = new StrudelMirror({
    root: elEditorRoot,
    initialCode: RECIPES[0].code,
    transpiler: hobbesTranspiler,
    prebake,
    getTime: () => strudelWebaudio.getAudioContext().currentTime,
    onSchedule: (hap, t, cps) => {
      if (hap.context?.visualOnly) return;
      const val = hap.value;
      if (backend.kind === "native" && latestCompile?.channelMap?.length && !val?.s) {
        // Handled sample-accurately by native Rust K2000 scheduler
        return;
      }
      if (val && typeof val === "object" && !val.s && (val.note !== undefined || val.n !== undefined)) {
        if (backend.kind === "wasm" && backend.wasmNode) {
          const midi = parseMidiNote(val.note ?? val.n);
          if (midi !== null) {
            const ctx = strudelWebaudio.getAudioContext();
            const delayMs = Math.max(0, (t - ctx.currentTime) * 1000);
            const durSec = Math.max(0.03, (hap.duration || 0.25) / Math.max(0.05, cps || 0.5) * (val.clip ?? 0.9));
            const vel = Math.max(0.05, Math.min(1, val.velocity ?? val.gain ?? 0.8));
            backend.triggerWasmNote({ channel: 0, midi, velocity: vel, durationSec: durSec, delayMs });
            return;
          }
        }
        const previewHap = hap.withValue((v) => ({ s: "sawtooth", gain: 0.25, ...v }));
        return strudelWebaudio.webaudioOutput(previewHap, t, cps);
      }
      return strudelWebaudio.webaudioOutput(hap, t, cps);
    },
    beforeEval: async ({ code }) => {
      showDiagnostic("", []);
      const compiled = await compileHobbes(code, {
        catalog: backend.schema.catalog,
        vastSchema: backend.schema.vastSchema,
        effectSchema: backend.schema.effectSchema,
        mode: currentMode,
        cycles: 2,
        allowHydraNoop: currentMode !== "strict",
      });
      latestCompile = compiled;
      if (!compiled.ok) {
        const msgs = compiled.errors.map((e) => e.message);
        showDiagnostic("error", msgs);
        elBadgeStats.textContent = "ERROR";
        throw new Error(msgs.join("\n"));
      }
      if (compiled.warnings.length) {
        showDiagnostic("warn", compiled.warnings.map((w) => w.message));
      }
      const k2Count = compiled.channelMap.length;
      const webCount = compiled.strudelLanes.length;
      elBadgeStats.textContent = `${compiled.mode.toUpperCase()} · K2:${k2Count} · WEB:${webCount} · ${Math.round(compiled.bpm)} BPM`;
      if (backend.kind === "native" && k2Count > 0) {
        await backend.evalNative(code, currentMode);
      } else if (backend.kind === "wasm" && k2Count > 0) {
        const ctx = strudelWebaudio.getAudioContext();
        await backend.applyCompiledToWasm(compiled, ctx);
        elBadgeEngine.textContent = "ENGINE: RUST WASM K2000";
      }
    },
    onEvalError: (err) => {
      showDiagnostic("error", [err?.message ?? String(err)]);
    },
  });

  // Attach Hobbes VAST + K2000 catalog autocomplete to CodeMirror
  if (mirror.editor) {
    mirror.editor.dispatch({
      effects: StateEffect.appendConfig.of(
        autocompletion({
          override: [createHobbesCompletionSource({ getCatalog: () => backend.schema?.catalog })],
        }),
      ),
    });
  }

  document.getElementById("btn-play").onclick = () => mirror.evaluate();
  document.getElementById("btn-stop").onclick = async () => {
    mirror.stop();
    await backend.hushNative();
    elBadgeStats.textContent = "HUSHED";
  };
  document.getElementById("btn-hydra-clear").onclick = () => hydraBindings?.clearHydra();
  document.getElementById("btn-patches").onclick = (e) => {
    const hidden = elPatchDrawer.toggleAttribute("hidden");
    e.currentTarget.classList.toggle("active", !hidden);
  };
  elPatchSearch.oninput = (e) => renderPatchList(e.target.value);
  elRecipeSelect.onchange = (e) => {
    const recipe = RECIPES[Number(e.target.value)];
    if (!recipe) return;
    setMode(recipe.mode);
    mirror.setCode(recipe.code);
  };
  for (const btn of elModeButtons) {
    btn.onclick = () => setMode(btn.dataset.mode);
  }
}

boot().catch((err) => {
  showDiagnostic("error", [err?.message ?? String(err)]);
});

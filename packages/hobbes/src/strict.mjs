import { compileHobbes, compileStrudelK2, pendingStrudelReleases, queryStrudelActivity, queryStrudelWindow } from "./compiler.mjs";
import { compileToSongTracks } from "./songBridge.mjs";
import { registerHobbesControls } from "./k2000Controls.mjs";
import { registerHobbesTranspilerPlugin, hobbesTranspiler } from "./vastSignals.mjs";

export function compileStrict(code, opts = {}) {
  return compileHobbes(code, { ...opts, mode: "strict" });
}

export function compileStrictSync(code, opts = {}) {
  return compileStrudelK2(code, { ...opts, mode: "strict" });
}

export {
  compileStrudelK2,
  compileToSongTracks,
  hobbesTranspiler,
  pendingStrudelReleases,
  queryStrudelActivity,
  queryStrudelWindow,
  registerHobbesControls,
  registerHobbesTranspilerPlugin,
};

import { parentPort } from "node:worker_threads";
import { compileHobbes, pendingStrudelReleases, queryStrudelWindow } from "@krz/hobbes";

let compiled = null;

parentPort.on("message", async ({ id, code, opts, window: win, releases }) => {
  try {
    if (win) {
      parentPort.postMessage({ id, result: queryStrudelWindow(compiled, ...win) });
      return;
    }
    if (releases) {
      parentPort.postMessage({ id, result: pendingStrudelReleases(compiled, ...releases) });
      return;
    }
    compiled = await compileHobbes(code, opts);
    // Strip non-cloneable Pattern functions before crossing Worker boundary
    const { strudelPattern, rootPattern, ...serializable } = compiled;
    parentPort.postMessage({ id, result: serializable });
  } catch (error) {
    parentPort.postMessage({ id, error: error?.message ?? String(error) });
  }
});

import { getTime, isPattern, reify } from "@strudel/core";
import { mini } from "@strudel/mini";

/**
 * Null-safe Strudel -> Hydra pattern bridge H(pattern).
 * Returns 0 on rests (~) instead of throwing on undefined hap.
 */
export function createSafeH(getCycleTime = getTime) {
  return (pattern) => {
    const p = isPattern(pattern) ? pattern : typeof pattern === "string" ? mini(pattern) : reify(pattern);
    return () => {
      const t = getCycleTime();
      const haps = p.queryArc(t, t);
      return haps[0]?.value ?? 0;
    };
  };
}

/**
 * Browser-side Hydra initializer built on upstream @strudel/hydra.
 */
export async function createBrowserHydraBindings({ getCycleTime = getTime } = {}) {
  const mod = await import("@strudel/hydra");
  const H = createSafeH(getCycleTime);
  return {
    initHydra: async (options = {}) => {
      let hydra;
      try {
        hydra = await mod.initHydra(options);
      } catch (err) {
        if (/canvas|webgl/i.test(String(err?.message ?? err))) {
          throw new Error("Hydra requires a WebGL-capable browser canvas (" + err.message + ")");
        }
        throw err;
      }
      const canvas = document.getElementById("hydra-canvas");
      if (canvas) {
        canvas.classList.add("hobbes-hydra-canvas");
        canvas.style.pointerEvents = "none";
      }
      return hydra;
    },
    clearHydra: () => mod.clearHydra(),
    H,
  };
}

#!/usr/bin/env node
/**
 * Thin standalone helper for Agent Skills (`skills/k2000-hobbes/SKILL.md`).
 * Delegates directly to the repository's `bin/hobbes.mjs` CLI with `--json`.
 */
import { spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const cliPath = resolve(__dirname, "../../../bin/hobbes.mjs");
const args = process.argv.slice(2);
if (!args.includes("--json") && !args.some((a) => a.startsWith("--json="))) {
  args.push("--json");
}

const res = spawnSync(process.execPath, [cliPath, ...args], { stdio: "inherit" });
process.exit(res.status ?? 1);

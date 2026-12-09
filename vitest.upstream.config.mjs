import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    setupFiles: ["./packages/hobbes/test/upstream-setup.mjs"],
    exclude: ["**/.git/**"],
    include: [
      "node_modules/@strudel/pattern/test/**/*.test.{js,mjs}",
      "node_modules/@strudel/core/test/**/*.test.{js,mjs}",
      "node_modules/@strudel/mini/test/**/*.test.{js,mjs}",
      "node_modules/@strudel/tonal/test/**/*.test.{js,mjs}",
      "node_modules/@strudel/transpiler/test/**/*.test.{js,mjs}",
    ],
  },
});

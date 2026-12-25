import { defineConfig } from "vitest/config";

export default defineConfig({
  resolve: {
    dedupe: ["react", "react-dom"],
  },
  test: {
    environment: "jsdom",
    // Vitest's jsdom default is runScripts: "dangerously", which runs markup
    // scripts and on* handlers inside the test page. jsdom is no sandbox.
    // "outside-only" keeps the DOM and leaves markup inert. Passing
    // undefined would fall back to vitest's default.
    environmentOptions: { jsdom: { runScripts: "outside-only" } },
    globals: true,
    coverage: {
      provider: "v8",
      thresholds: {
        branches: 90,
        functions: 95,
        lines: 95,
        statements: 95,
      },
    },
  },
});

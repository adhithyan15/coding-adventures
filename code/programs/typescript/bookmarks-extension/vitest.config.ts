import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "jsdom",
    // Vitest's jsdom default is runScripts: "dangerously", which runs markup
    // scripts and on* handlers inside the test page. jsdom is no sandbox.
    // "outside-only" keeps the DOM and leaves markup inert. Passing
    // undefined would fall back to vitest's default.
    environmentOptions: { jsdom: { runScripts: "outside-only" } },
    setupFiles: ["tests/setup.ts"],
    coverage: {
      provider: "v8",
      exclude: [
        "vite.config.ts",
        "vitest.config.ts",
        "src/background/service-worker.ts",
        "dist/**",
        "scripts/**",
        "tests/**",
      ],
      thresholds: {
        lines: 80,
      },
    },
  },
});

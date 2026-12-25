import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    // jsdom provides customElements, shadow DOM, and HTMLElement
    // for testing MosaicHostElement + defineMosaicElement.
    environment: "jsdom",
    // Vitest's jsdom default is runScripts: "dangerously", which runs markup
    // scripts and on* handlers inside the test page. jsdom is no sandbox.
    // "outside-only" keeps the DOM and leaves markup inert. Passing
    // undefined would fall back to vitest's default.
    environmentOptions: { jsdom: { runScripts: "outside-only" } },
    coverage: {
      provider: "v8",
      include: ["src/**/*.ts"],
      thresholds: {
        lines: 80,
        functions: 80,
        branches: 80,
        statements: 80,
      },
    },
  },
});

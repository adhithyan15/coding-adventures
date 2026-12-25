import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  resolve: {
    preserveSymlinks: true,
  },
  test: {
    environment: "jsdom",
    // Vitest's jsdom default is runScripts: "dangerously", which runs markup
    // scripts and on* handlers inside the test page. jsdom is no sandbox.
    // "outside-only" keeps the DOM and leaves markup inert. Passing
    // undefined would fall back to vitest's default.
    environmentOptions: { jsdom: { runScripts: "outside-only" } },
    globals: true,
    setupFiles: ["./tests/setup.ts"],
  },
});

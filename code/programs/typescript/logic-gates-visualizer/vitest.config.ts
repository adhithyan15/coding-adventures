import { defineConfig } from "vitest/config";
import path from "path";

export default defineConfig({
  test: {
    environment: "jsdom",
    // Vitest's jsdom default is runScripts: "dangerously", which runs markup
    // scripts and on* handlers inside the test page. jsdom is no sandbox.
    // "outside-only" keeps the DOM and leaves markup inert. Passing
    // undefined would fall back to vitest's default.
    environmentOptions: { jsdom: { runScripts: "outside-only" } },
    globals: true,
  },
  resolve: {
    // Deduplicate React — file: protocol deps may bundle their own copy,
    // which causes "Invalid hook call" errors. Force all imports of react
    // and react-dom to resolve to this project's single copy.
    dedupe: ["react", "react-dom"],
    alias: {
      react: path.resolve(__dirname, "node_modules/react"),
      "react-dom": path.resolve(__dirname, "node_modules/react-dom"),
    },
  },
});

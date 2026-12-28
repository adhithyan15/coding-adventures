import { defineConfig } from "vitest/config";
import path from "node:path";
import { latticePlugin } from "../../../packages/typescript/vite-plugin-lattice/src/plugin.ts";

export default defineConfig({
  // Tests read the stylesheet as compiled by the build's own Lattice plugin.
  plugins: [latticePlugin()],
  test: {
    environment: "jsdom",
    globals: true,
  },
  resolve: {
    dedupe: ["react", "react-dom"],
    alias: {
      react: path.resolve(__dirname, "node_modules/react"),
      "react-dom": path.resolve(__dirname, "node_modules/react-dom"),
    },
  },
});

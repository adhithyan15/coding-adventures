import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { latticePlugin } from "../../../packages/typescript/vite-plugin-lattice/src/plugin.ts";

export default defineConfig({
  plugins: [latticePlugin(), react()],
  base: "/coding-adventures/ml-learning/",
});

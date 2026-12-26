/**
 * @coding-adventures/vite-plugin-lattice
 *
 * Vite plugin that transpiles Lattice CSS superset files (.lattice) to
 * plain CSS at build time. Lattice extends CSS with variables, mixins,
 * functions, and control flow.
 *
 * Usage in vite.config.ts:
 *
 *   import { latticePlugin } from "@coding-adventures/vite-plugin-lattice";
 *
 *   export default defineConfig({
 *     plugins: [latticePlugin()],
 *   });
 *
 * Then import .lattice files in your source:
 *
 *   import "./styles/app.lattice";
 *
 * The plugin handles:
 *   - Transform: .lattice → CSS at build time
 *   - HMR: Instant style updates during development
 *   - Delivery in development: each .lattice file becomes a JavaScript module
 *     that appends a <style> element, and exports the CSS as its default.
 *   - Delivery in `vite build`: each .lattice file becomes a real .css asset
 *     that index.html links.  No CSS is left in the JavaScript, and the module
 *     has no default export.
 */

export { latticePlugin } from "./plugin.js";
export type { LatticePluginOptions, SsrServer } from "./plugin.js";

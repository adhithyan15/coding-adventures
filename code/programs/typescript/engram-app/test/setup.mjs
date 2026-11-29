/**
 * setup.mjs — Preload module for `node --import=./test/setup.mjs --test`.
 *
 * Registers `loader.mjs` once per test worker before any test module loads so
 * TypeScript/TSX/JSON sources and workspace `file:` dependencies resolve and
 * transpile cleanly under Node's native test runner.
 */

import { register } from "node:module";

const appPkgJsonUrl = new URL("../package.json", import.meta.url).href;
register("./loader.mjs", import.meta.url, {
  data: { appPkgJsonUrl },
});

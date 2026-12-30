// Node runs the TypeScript sources directly. This preload gives it the three
// things the sources expect from a bundler, and nothing else:
//
//   1. "./x.js" and extensionless "./x" mean the ".ts" file beside them;
//   2. a ".json" import needs no `with { type: "json" }` attribute;
//   3. the one virtual module, built by the same two functions the Vite plugin
//      calls (script-inventory-plugin.ts), so the tests read the inventories
//      through the production boundary.
//
// No existing module is replaced. registerHooks needs Node 22.15 or newer.
import fs from "node:fs";
import { registerHooks } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const VIRTUAL_URL = "script-ductus-virtual:inventories";
const curriculumRoot = fileURLToPath(
  new URL("../../../../learning/human-languages", import.meta.url),
);
// Filled in below. The plugin's own imports need hooks 1 and 2, so it can only
// be imported once they are registered.
let inventories;

const isFile = (candidate) =>
  fs.statSync(candidate, { throwIfNoEntry: false })?.isFile() === true;

registerHooks({
  resolve(specifier, context, nextResolve) {
    if (inventories?.resolveScriptInventoryId(specifier) != null) {
      return { url: VIRTUAL_URL, shortCircuit: true };
    }
    if (
      (specifier.startsWith("./") || specifier.startsWith("../")) &&
      context.parentURL?.startsWith("file:")
    ) {
      const target = path.resolve(
        path.dirname(fileURLToPath(context.parentURL)),
        specifier,
      );
      if (!isFile(target)) {
        const base = target.replace(/\.js$/, "");
        for (const candidate of [`${base}.ts`, path.join(base, "index.ts")]) {
          if (isFile(candidate)) {
            return { url: pathToFileURL(candidate).href, shortCircuit: true };
          }
        }
      }
    }
    return nextResolve(specifier, context);
  },
  load(url, context, nextLoad) {
    if (url === VIRTUAL_URL) {
      const source = inventories.loadScriptInventoryModule(
        inventories.RESOLVED_SCRIPT_INVENTORIES_ID,
        curriculumRoot,
        () => {}, // nothing watches in a one-shot test run
      );
      return { format: "module", source, shortCircuit: true };
    }
    if (url.startsWith("file:") && url.endsWith(".json")) {
      // JSON.parse on the text, so that a "__proto__" key stays ordinary data.
      const text = fs.readFileSync(fileURLToPath(url), "utf8");
      return {
        format: "module",
        source: `export default JSON.parse(${JSON.stringify(text)});`,
        shortCircuit: true,
      };
    }
    return nextLoad(url, context);
  },
});

inventories = await import("../script-inventory-plugin.ts");

import { lstatSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

const tests = new URL("./", import.meta.url).href;
const source = new URL("../src/", import.meta.url);
const testImport = /^\.\.\/dist\/([a-z][a-z0-9_.-]*)\.js$/;
const sourceImport = /^\.\/([a-z][a-z0-9_.-]*)\.js$/;

// This resolver runs only for source coverage. The CLI subprocesses and
// ordinary tests still execute the compiled package.
registerHooks({
  resolve(specifier, context, nextResolve) {
    const { parentURL } = context;
    const match = parentURL?.startsWith(tests) ? testImport.exec(specifier)
      : parentURL?.startsWith(source.href) ? sourceImport.exec(specifier)
      : null;
    if (match === null) return nextResolve(specifier, context);

    const target = new URL(match[1] + ".ts", source);
    if (!lstatSync(fileURLToPath(target), { throwIfNoEntry: false })?.isFile()) {
      throw new Error("source coverage requires a regular TypeScript module");
    }
    return nextResolve(target.href, context);
  },
});

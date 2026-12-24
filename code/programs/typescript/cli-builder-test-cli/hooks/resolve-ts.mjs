/**
 * resolve-ts.mjs — let Node follow the packages' `./x.js` imports to `x.ts`.
 *
 * TypeScript packages in this repository ship their sources: `main` is
 * `src/index.ts`, and inside them modules import each other as `./parser.js`
 * (the name the *compiled* file would have). Node can strip the types at load
 * time, but it does not rename `.js` to `.ts` for us.
 *
 * So: ask Node first. Only when it says "no such module" for a `.js` name do
 * we ask again for the `.ts` spelling. Node itself does all the file-system
 * work; this hook reads nothing on its own.
 */
import { registerHooks } from "node:module";

registerHooks({
  resolve(specifier, context, nextResolve) {
    try {
      return nextResolve(specifier, context);
    } catch (error) {
      if (error?.code !== "ERR_MODULE_NOT_FOUND" || !specifier.endsWith(".js")) {
        throw error;
      }
      return nextResolve(`${specifier.slice(0, -".js".length)}.ts`, context);
    }
  },
});

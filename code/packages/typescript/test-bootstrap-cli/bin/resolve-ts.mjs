/**
 * Let Node load the in-repository packages this CLI depends on.
 *
 * `cli-builder`, `state-machine` and `directed-graph` ship TypeScript sources,
 * and their modules import each other as `./parser.js`, the name the compiled
 * file would have.  Node strips the types but does not rename `.js` to `.ts`.
 * So: ask Node first, and only when it finds no such module ask again for the
 * `.ts` spelling.  The rename is offered to those sources alone (an import made
 * by a `.ts` file, or this package's one import of cli-builder's core), and the
 * test files run in other processes, which never see this hook.
 */
import { registerHooks } from "node:module";

registerHooks({
  resolve(specifier, context, nextResolve) {
    try {
      return nextResolve(specifier, context);
    } catch (error) {
      const ours =
        specifier.startsWith("@coding-adventures/cli-builder/src/") ||
        (specifier.startsWith(".") && context.parentURL?.endsWith(".ts") === true);
      if (error?.code !== "ERR_MODULE_NOT_FOUND" || !ours || !specifier.endsWith(".js")) throw error;
      return nextResolve(`${specifier.slice(0, -".js".length)}.ts`, context);
    }
  },
});

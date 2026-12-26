/**
 * refuse-coverage-directives.mjs — a source file may not excuse itself from
 * the coverage gate.
 *
 * Node leaves out of its coverage figures whatever a `node:coverage` comment
 * (`disable`, `ignore next`) marks. A file could then report 100 % while most
 * of it never ran. So loading a source of the package under test that mentions
 * the directive fails the run.
 *
 * It makes no host call: a `load` hook is handed the source Node has read.
 */
import { registerHooks } from "node:module";

const SOURCE_DIRECTORY = "/packages/typescript/directed-graph-test-kit/src/";

/** Throw if the module at `url` is a package source holding a directive. */
export function refuseCoverageDirectives(url, source) {
  if (!url.includes(SOURCE_DIRECTORY)) return;
  const text = typeof source === "string" ? source : new TextDecoder().decode(source);
  if (text.includes("node:coverage")) {
    const name = url.slice(url.lastIndexOf("/") + 1);
    throw new Error(`coverage guard: ${name} holds a node:coverage directive`);
  }
}

registerHooks({
  load(url, context, nextLoad) {
    const loaded = nextLoad(url, context);
    refuseCoverageDirectives(url, loaded.source ?? "");
    return loaded;
  },
});

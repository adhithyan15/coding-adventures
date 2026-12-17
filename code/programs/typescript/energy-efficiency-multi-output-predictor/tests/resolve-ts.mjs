import { register } from "node:module";

// Program-local resolver for the test run.
//
// This program and its in-repo dependencies are authored as CommonJS-style
// TypeScript: relative imports omit the file extension ("../src/index") and
// package entry points are .ts files. Node's ESM resolver wants explicit
// extensions, so on a MODULE_NOT_FOUND from a .ts parent we retry the
// specifier as `.ts`, `/index.ts`, and (for `.js` specifiers) `.ts`.
const hook = `
export async function resolve(specifier, context, nextResolve) {
  try {
    return await nextResolve(specifier, context);
  } catch (err) {
    const relative = specifier.startsWith("./") || specifier.startsWith("../");
    if (
      err?.code === "ERR_MODULE_NOT_FOUND" &&
      context.parentURL?.endsWith(".ts") &&
      relative
    ) {
      const candidates = specifier.endsWith(".js")
        ? [specifier.slice(0, -3) + ".ts"]
        : [specifier + ".ts", specifier + "/index.ts"];
      for (const candidate of candidates) {
        try {
          return await nextResolve(candidate, context);
        } catch {
          /* try the next candidate */
        }
      }
    }
    throw err;
  }
}
`;

register("data:text/javascript," + encodeURIComponent(hook));

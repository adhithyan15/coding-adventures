import { register } from "node:module";

// Program-local resolver for the test run: a `.js` specifier (relative, or a
// package subpath such as "@coding-adventures/lattice-transpiler/src/browser.js")
// imported from a .ts file falls back to the sibling `.ts` file.
const hook = `
export async function resolve(specifier, context, nextResolve) {
  try {
    return await nextResolve(specifier, context);
  } catch (err) {
    if (
      err?.code === "ERR_MODULE_NOT_FOUND" &&
      context.parentURL?.endsWith(".ts") &&
      specifier.endsWith(".js")
    ) {
      return nextResolve(specifier.slice(0, -3) + ".ts", context);
    }
    throw err;
  }
}
`;

register("data:text/javascript," + encodeURIComponent(hook));

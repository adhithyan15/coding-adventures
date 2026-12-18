import { register } from "node:module";

const hook = `
export async function resolve(specifier, context, nextResolve) {
  try {
    return await nextResolve(specifier, context);
  } catch (err) {
    if (
      err?.code === "ERR_MODULE_NOT_FOUND" &&
      context.parentURL?.endsWith(".ts") &&
      specifier.endsWith(".js") &&
      (specifier.startsWith("./") || specifier.startsWith("../"))
    ) {
      return nextResolve(specifier.slice(0, -3) + ".ts", context);
    }
    throw err;
  }
}
`;

register("data:text/javascript," + encodeURIComponent(hook));

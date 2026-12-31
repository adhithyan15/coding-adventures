// Node runs the TypeScript sources directly. They import each other as
// "./x.js" (the emitted name), so this hook points such a relative specifier
// at the ".ts" file beside it. Same hook as the other packages that moved to
// Node's test runner; registerHooks needs Node 22.15 or newer.
import fs from "node:fs";
import { registerHooks } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const TS_EXTENSIONS = [".ts", ".tsx", ".mts", "/index.ts", "/index.tsx"];

registerHooks({
  resolve(specifier, context, nextResolve) {
    if (
      (specifier.startsWith("./") || specifier.startsWith("../")) &&
      context.parentURL?.startsWith("file:")
    ) {
      const parentDir = path.dirname(fileURLToPath(context.parentURL));
      const rawTarget = path.resolve(parentDir, specifier);
      if (!fs.existsSync(rawTarget) || fs.statSync(rawTarget).isDirectory()) {
        const hasJsExt =
          specifier.endsWith(".js") ||
          specifier.endsWith(".jsx") ||
          specifier.endsWith(".mjs");
        const baseSpec = hasJsExt
          ? specifier.replace(/\.(jsx|mjs|js)$/, "")
          : specifier;
        for (const ext of TS_EXTENSIONS) {
          const candidate = path.resolve(parentDir, baseSpec + ext);
          if (fs.existsSync(candidate)) {
            return {
              url: pathToFileURL(candidate).href,
              shortCircuit: true,
            };
          }
        }
      }
    }
    return nextResolve(specifier, context);
  },
});

/**
 * loader.mjs — Node.js ESM loader hook for running TypeScript, TSX, JSON, and
 * monorepo `file:` dependencies directly under `node --test` without Vitest.
 *
 * Why this exists:
 *   1. Workspace packages (`@coding-adventures/store`, `ui-components`, `uuid`,
 *      `directed-graph`, etc.) publish `"main": "src/index.ts"` with TypeScript
 *      ESM `.js` import specifiers pointing at `.ts` / `.tsx` files on disk.
 *   2. React component tests use `.tsx` JSX syntax (`react-jsx` transform) and
 *      JSON locale imports (`import en from "./strings.en.json"`).
 *   3. `file:` protocol dependencies can resolve their own nested `react` copy
 *      unless `"react"` and `"react-dom"` are deduplicated to the app root.
 *
 * Using TypeScript's own `ts.transpileModule` with `inlineSourceMap: true`
 * keeps zero new test-runner dependencies while preserving accurate line maps
 * for stack traces and `node --experimental-test-coverage`.
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import ts from "typescript";

let appPkgJsonUrl = "";

export function initialize(data) {
  appPkgJsonUrl = data?.appPkgJsonUrl ?? "";
}

const TS_EXTENSIONS = [".ts", ".tsx", "/index.ts", "/index.tsx"];

export async function resolve(specifier, context, nextResolve) {
  // Deduplicate React across `file:` workspace dependencies so hooks share one
  // dispatcher instance.
  if (
    appPkgJsonUrl &&
    (specifier === "react" ||
      specifier === "react-dom" ||
      specifier.startsWith("react/") ||
      specifier.startsWith("react-dom/"))
  ) {
    return nextResolve(specifier, { ...context, parentURL: appPkgJsonUrl });
  }

  // Map TypeScript ESM `.js`/`.jsx` relative specifiers (or extensionless
  // relative specifiers) to `.ts`/`.tsx` source files when `.js` is absent.
  if (
    (specifier.startsWith("./") || specifier.startsWith("../")) &&
    context.parentURL?.startsWith("file:")
  ) {
    const parentDir = path.dirname(fileURLToPath(context.parentURL));
    const rawTarget = path.resolve(parentDir, specifier);
    if (!fs.existsSync(rawTarget) || fs.statSync(rawTarget).isDirectory()) {
      const hasJsExt = specifier.endsWith(".js") || specifier.endsWith(".jsx");
      const baseSpec = hasJsExt ? specifier.replace(/\.(jsx|js)$/, "") : specifier;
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
}

export async function load(url, context, nextLoad) {
  if (url.endsWith(".ts") || url.endsWith(".tsx")) {
    const filePath = fileURLToPath(url);
    const source = fs.readFileSync(filePath, "utf8");
    const result = ts.transpileModule(source, {
      fileName: filePath,
      compilerOptions: {
        module: ts.ModuleKind.ESNext,
        target: ts.ScriptTarget.ES2022,
        jsx: ts.JsxEmit.ReactJSX,
        esModuleInterop: true,
        inlineSourceMap: true,
        inlineSources: true,
      },
    });
    return {
      format: "module",
      source: result.outputText,
      shortCircuit: true,
    };
  }

  if (url.endsWith(".json")) {
    const filePath = fileURLToPath(url);
    const source = fs.readFileSync(filePath, "utf8");
    return {
      format: "json",
      source,
      shortCircuit: true,
    };
  }

  if (url.endsWith(".css") || url.endsWith(".lattice")) {
    return {
      format: "module",
      source: "export default '';",
      shortCircuit: true,
    };
  }

  return nextLoad(url, context);
}

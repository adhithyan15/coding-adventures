/**
 * BR05 §8, the no-capability check: `src/` imports only relative modules, and
 * names nothing that reaches the host without an import. It walks the syntax
 * tree TypeScript's own parser builds, so comments and strings do not count.
 *
 * The check is lexical and **incomplete**: `x["ev" + "al"]` would pass it.
 * The stronger guarantee is `tsconfig.json`, which compiles `src/` with
 * `lib: ES2022` and `types: []`, so no host global is even declared.
 *
 * Reading the files is the test's authority, not the library's.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { readdirSync, readFileSync } from "node:fs";
import ts from "typescript";

const AMBIENT = new Set([
  "eval", "Function", "fetch", "WebSocket", "XMLHttpRequest", "process", "globalThis", "require",
  "console", "Buffer", "Date", "setTimeout", "setInterval", "localStorage", "sessionStorage",
  "DOMException",
]);

/** What in `source` breaks the rule. Comments and string contents do not count. */
function violations(source: string): string[] {
  const found: string[] = [];
  const stack: ts.Node[] = [ts.createSourceFile("checked.ts", source, ts.ScriptTarget.ES2022, true)];
  while (stack.length > 0) {
    const node = stack.pop()!;
    if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword) {
      found.push("dynamic import");
    } else if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node) || ts.isImportTypeNode(node)) {
      const from = ts.isImportTypeNode(node)
        ? (node.argument as ts.LiteralTypeNode).literal
        : node.moduleSpecifier;
      if (from !== undefined && !(from as ts.StringLiteral).text.startsWith("./")) {
        found.push(`import of ${(from as ts.StringLiteral).text}`);
      }
    } else if (ts.isIdentifier(node) && AMBIENT.has(node.text)) {
      found.push(node.text);
    } else if (ts.isPropertyAccessExpression(node) && node.name.text === "constructor") {
      found.push(".constructor");
    }
    stack.push(...node.getChildren());
  }
  return found;
}

const src = new URL("../../src/", import.meta.url);

describe("no capability in src/", () => {
  const files = readdirSync(src);

  it("finds the sources (the check is not vacuous)", () => {
    expect(files.length).toBeGreaterThanOrEqual(10);
    expect(files.every((file) => file.endsWith(".ts"))).toBe(true);
  });

  it("imports only relative modules and names no host authority", () => {
    for (const file of files) {
      expect([file, violations(readFileSync(new URL(file, src), "utf8"))]).toEqual([file, []]);
    }
  });

  it("negative controls: each planted escape is found", () => {
    for (const bad of [
      'eval("1")',
      'new Function("return 1")()',
      'await import("./x.js")',
      'import fs from "node:fs";',
      'import "jsdom";',
      'export * from "../outside.js";',
      "fetch(url)",
      "new WebSocket(url)",
      "process.env",
      "globalThis.document",
      "({}).constructor.constructor(code)",
    ]) {
      expect([bad, violations(bad).length > 0]).toEqual([bad, true]);
    }
    expect(violations('import { a } from "./a.js"; // eval fetch\nconst s = "process";')).toEqual([]);
  });
});

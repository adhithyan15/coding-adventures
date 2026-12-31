import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { test } from "node:test";

import { collectNpmModuleReferences, NpmModuleAstError } from "../npm_module_ast.mjs";

const bundle = process.env.VER31F_TYPESCRIPT_TEST_BUNDLE;
assert.ok(bundle, "set VER31F_TYPESCRIPT_TEST_BUNDLE to the checked TypeScript 5.9.3 bundle");
assert.equal(
  createHash("sha256").update(readFileSync(bundle)).digest("hex"),
  "3ae902c92cc44dace175c0e69e13a4b0899f6983c6121d76b9ab8dd5795e7675",
);
const compiler = createRequire(import.meta.url)(bundle);
assert.equal(compiler.version, "5.9.3");

test("uses TypeScript ASTs for supported reference forms and decoded literals", () => {
  const source = [
    '/// <reference path="./root.d.ts" />',
    '/// <reference types="shared" />',
    '/// <reference lib="es2022" />',
    'import { value } from "@\\u0063oding-adventures/example/subpath";',
    'export { value } from "./entry.js";',
    'type Example = import("./shape.mjs").Shape;',
    'import legacy = require("./legacy.js");',
    'declare module "./ambient.js" {}',
    'const deferred = import("node:fs");',
    '// An ordinary comment can mention import("unused") without adding an AST reference.',
  ].join("\n");
  const result = collectNpmModuleReferences(compiler, "entry.d.mts", source);
  assert.deepEqual(
    result.map(({ kind, value }) => [kind, value]),
    [
      ["reference-path", "./root.d.ts"],
      ["reference-types", "shared"],
      ["reference-lib", "es2022"],
      ["import", "@coding-adventures/example/subpath"],
      ["export-from", "./entry.js"],
      ["import-type", "./shape.mjs"],
      ["import-equals", "./legacy.js"],
      ["module-declaration", "./ambient.js"],
      ["dynamic-import", "node:fs"],
    ],
  );
  assert.equal(source.slice(result[3].start, result[3].end), '"@\\u0063oding-adventures/example/subpath"');
  assert.equal(source.slice(result[8].start, result[8].end), '"node:fs"');
});

test("records literal positions after supplementary Unicode text", () => {
  const source = 'const label = "🙂"; export * from "./api.mjs";';
  const [target] = collectNpmModuleReferences(compiler, "entry.mjs", source);
  assert.equal(target.start, source.indexOf('"./api.mjs"'));
  assert.equal(source.slice(target.start, target.end), '"./api.mjs"');
});

test("ignores declarations without module specifiers", () => {
  const source = "const value = 1; export { value }; export default value;";
  assert.deepEqual(collectNpmModuleReferences(compiler, "entry.js", source), []);
});

test("recognizes declared modules without mistaking namespace identifiers for specifiers", () => {
  const source = 'declare namespace internal {} declare module "./files.js" {}';
  assert.deepEqual(
    collectNpmModuleReferences(compiler, "entry.d.ts", source).map(({ value }) => value),
    ["./files.js"],
  );
});

test("refuses unsupported file types and invalid syntax", () => {
  for (const [name, source] of [
    ["entry.cjs", "export {}"],
    ["entry.js", "export {"],
  ]) {
    assert.throws(() => collectNpmModuleReferences(compiler, name, source), NpmModuleAstError);
  }
});

test("refuses nonliteral and multi-argument dynamic imports", () => {
  for (const source of [
    "const value = import(moduleName);",
    'const value = import("./entry.js", {});',
    "type Example = import(Name).Value;",
  ]) {
    assert.throws(() => collectNpmModuleReferences(compiler, "entry.d.ts", source), NpmModuleAstError);
  }
});

test("contains compiler exceptions without returning source text", () => {
  const unavailable = {
    ...compiler,
    createSourceFile() {
      throw new Error("private parser diagnostic");
    },
  };
  assert.throws(
    () => collectNpmModuleReferences(unavailable, "entry.js", "export {};"),
    { name: "NpmModuleAstError", message: "F8e: module parser refused the file" },
  );
});

test("collects attached JSDoc imports and inline type imports in JavaScript", () => {
  const source = [
    '/** @type {import("./shape.js").Shape} */',
    'export const value = null;',
    '/** @import { Theme } from "./theme.js" */',
    'export const label = "";',
    '/** @typedef {import("./token.js").Token} Token */',
    'export const token = null;',
  ].join("\n");
  assert.deepEqual(
    collectNpmModuleReferences(compiler, "entry.js", source).map(({ kind, value, start, end }) => [
      kind, value, source.slice(start, end),
    ]),
    [
      ["import-type", "./shape.js", '"./shape.js"'],
      ["jsdoc-import", "./theme.js", '"./theme.js"'],
      ["import-type", "./token.js", '"./token.js"'],
    ],
  );
});

test("refuses AMD dependency and module directives in the ESM release lane", () => {
  for (const source of [
    '/// <amd-dependency path="./legacy.js" />\nexport {};',
    '/// <amd-module name="old-example" />\nexport {};',
  ]) {
    assert.throws(
      () => collectNpmModuleReferences(compiler, "entry.js", source),
      { name: "NpmModuleAstError", message: "F8e: AMD module directives are unsupported" },
    );
  }
});

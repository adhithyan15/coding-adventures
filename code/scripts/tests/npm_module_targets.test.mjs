import assert from "node:assert/strict";
import { test } from "node:test";
import { expectedNpmModuleTarget } from "../npm_module_targets.mjs";

const regularFiles = new Set([
  "dist/index.js",
  "dist/index.d.ts",
  "dist/config.json",
  "dist/Étiquette.js",
  "inlined/leaf/dist/public.js",
  "inlined/leaf/dist/public.d.ts",
  "inlined/leaf/dist/utility.mjs",
  "inlined/leaf/dist/types.d.mts",
  "inlined/leaf/dist/data.md",
]);
const builtins = new Set(["node:fs", "node:path"]);

function target(source, specifier, resolution = "runtime", files = regularFiles) {
  return expectedNpmModuleTarget({
    regularFiles: files, builtins, source, specifier, resolution,
  });
}

test("matches exact regular members from their own importing directory", () => {
  assert.deepEqual(target("dist/index.js", "../inlined/leaf/dist/public.js"), {
    kind: "member", member: "inlined/leaf/dist/public.js",
  });
  assert.deepEqual(target("inlined/leaf/dist/public.js", "./utility.mjs"), {
    kind: "member", member: "inlined/leaf/dist/utility.mjs",
  });
  assert.deepEqual(target("dist/index.js", "./config.json"), {
    kind: "member", member: "dist/config.json",
  });
  assert.deepEqual(target("dist/index.js", "./Étiquette.js"), {
    kind: "member", member: "dist/Étiquette.js",
  });
});

test("uses only the caller's pinned Node builtin names", () => {
  assert.deepEqual(target("dist/index.js", "node:fs"), {
    kind: "builtin", specifier: "node:fs",
  });
  assert.deepEqual(target("dist/index.d.ts", "node:path", "declaration"), {
    kind: "builtin", specifier: "node:path",
  });
  for (const name of ["node:FS", "node:os", "node:fs/promises"]) {
    assert.throws(() => target("dist/index.js", name), /outside the pinned profile/u);
  }
  assert.throws(
    () => target("dist/index.d.ts", "node:path", "reference-path"),
    /outside the pinned profile/u,
  );
});

test("maps JS extensions to exact declarations only for TypeScript module resolution", () => {
  const source = "inlined/leaf/dist/public.d.ts";
  for (const [specifier, member] of [
    ["./public.js", "inlined/leaf/dist/public.d.ts"],
    ["./types.mjs", "inlined/leaf/dist/types.d.mts"],
    ["./utility.mjs", "inlined/leaf/dist/utility.mjs"],
  ]) {
    assert.deepEqual(target(source, specifier, "declaration"), { kind: "member", member });
  }
  assert.deepEqual(target(source, "./types.d.mts", "reference-path"), {
    kind: "member", member: "inlined/leaf/dist/types.d.mts",
  });
  assert.deepEqual(target(source, "./public.js", "reference-path"), {
    kind: "member", member: "inlined/leaf/dist/public.js",
  });
  assert.throws(() => target(source, "./types.mjs", "reference-path"), /target is missing/u);
  assert.throws(() => target("inlined/leaf/dist/public.js", "./types.mjs"), /target is missing/u);
});

test("refuses nonrelative, encoded, and alternate path spellings", () => {
  for (const specifier of [
    "utility.js", "#alias", "/package/dist/index.js", "file:///package/dist/index.js",
    "https://example.invalid/index.js", "data:text/plain,data", "./%69ndex.js",
    "./index.js#part", "./index.js?query", ".\\index.js", "./can\u0000on.js",
  ]) {
    assert.throws(() => target("dist/index.js", specifier), /canonical relative/u);
  }
  for (const specifier of ["././index.js", "../dist/index.js", ".//index.js", "./index.js/"]) {
    assert.throws(() => target("dist/index.js", specifier), /noncanonical spelling/u);
  }
  assert.throws(() => target("dist/index.js", "../../index.js"), /escapes the package/u);
});

test("refuses case and Unicode aliases without rewriting lookup names", () => {
  for (const specifier of ["./INDEX.js", "./E\u0301tiquette.js", "../inlined/leaf/dist/PUBLIC.js"]) {
    assert.throws(() => target("dist/index.js", specifier), /exact-case regular-file view/u);
  }
  for (const specifier of ["./index.js.", "./ index.js", "../node_moduleſ/leaf.js"]) {
    assert.throws(() => target("dist/index.js", specifier), /noncanonical spelling/u);
  }
});

test("refuses nonmodules, missing importers and modes outside the profile", () => {
  const source = "inlined/leaf/dist/public.js";
  for (const specifier of ["./data.md", "./public.d.ts", "./utility", "./runtime.cjs"]) {
    assert.throws(() => target(source, specifier), /unsupported module target extension/u);
  }
  assert.throws(() => target("dist/missing.js", "./index.js"), /source is not an admitted/u);
  assert.throws(() => target("/dist/index.js", "./index.js"), /source is not an admitted/u);
  assert.throws(() => target(source, "./utility.mjs", "unknown"), /unsupported resolution mode/u);
});

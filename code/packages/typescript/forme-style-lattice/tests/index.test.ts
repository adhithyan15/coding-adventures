import { test } from "node:test";
import assert from "node:assert/strict";
import { compileLatticeStyle, LatticeStyleError, type LatticeCompiler } from "../src/index.ts";
import { createTranspilerLatticeCompiler } from "../src/transpiler.ts";

const fake = (fn: LatticeCompiler["compile"]): LatticeCompiler => ({ compile: fn });

test("passes text and options to the injected compiler and returns the name", () => {
  const seen: unknown[] = [];
  const result = compileLatticeStyle(
    fake((text, options) => { seen.push(text, options); return "a{b:c}"; }),
    { name: "x.lattice", text: "SRC" },
    { minified: true },
  );
  assert.deepEqual(seen, ["SRC", { minified: true }]);
  assert.deepEqual(result, { name: "x.lattice", css: "a{b:c}" });
});

test("minified defaults to false", () => {
  let got: boolean | undefined;
  compileLatticeStyle(fake((_t, o) => { got = o.minified; return ""; }), { name: "n", text: "" });
  assert.equal(got, false);
});

test("compiler errors with line/column become LatticeStyleError with file", () => {
  const err = Object.assign(new Error("bad thing"), { line: 3, column: 9 });
  assert.throws(
    () => compileLatticeStyle(fake(() => { throw err; }), { name: "t.lattice", text: "" }),
    (e: unknown) => e instanceof LatticeStyleError && e.file === "t.lattice" && e.line === 3 && e.column === 9
      && e.message === "t.lattice:3:9: bad thing" && e.reason === "bad thing",
  );
});

test("parser errors carry the location on a token", () => {
  const err = Object.assign(new Error("parse"), { token: { line: 4, column: 2 } });
  assert.throws(
    () => compileLatticeStyle(fake(() => { throw err; }), { name: "t", text: "" }),
    (e: unknown) => e instanceof LatticeStyleError && e.line === 4 && e.column === 2,
  );
});

test("unknown locations are 0, including invalid numbers and null tokens", () => {
  for (const thrown of [new Error("x"), Object.assign(new Error("x"), { line: -1, column: NaN }), Object.assign(new Error("x"), { token: null })]) {
    assert.throws(
      () => compileLatticeStyle(fake(() => { throw thrown; }), { name: "t", text: "" }),
      (e: unknown) => e instanceof LatticeStyleError && e.line === 0 && e.column === 0 && e.message === "t:0:0: x",
    );
  }
});

test("non-Error throws are reported", () => {
  assert.throws(() => compileLatticeStyle(fake(() => { throw "boom"; }), { name: "t", text: "" }), /t:0:0: boom/);
  assert.throws(() => compileLatticeStyle(fake(() => { throw { line: 2, column: 1 }; }), { name: "t", text: "" }), /t:2:1: \[object Object\]/);
  assert.throws(() => compileLatticeStyle(fake(() => { throw null; }), { name: "t", text: "" }), /t:0:0: null/);
});

test("a non-string result is rejected, never passed on", () => {
  assert.throws(
    () => compileLatticeStyle(fake(() => undefined as unknown as string), { name: "t", text: "" }),
    /did not return CSS text/,
  );
});

test("CSS that could close an inline style element is rejected", () => {
  assert.throws(
    () => compileLatticeStyle(fake(() => "a{content:'</STYLE>'}"), { name: "t", text: "" }),
    /closing style tag/,
  );
});

test("real compiler: variables and a mixin expand, and output is deterministic", () => {
  const compiler = createTranspilerLatticeCompiler();
  const text = "$c: #123456;\n@mixin pad($x) { padding: $x; margin: $x; }\n.a .b { color: $c; @include pad(2px); }\n";
  const one = compileLatticeStyle(compiler, { name: "t", text });
  const two = compileLatticeStyle(compiler, { name: "t", text });
  assert.equal(one.css, two.css);
  assert.match(one.css, /color: #123456/);
  assert.match(one.css, /padding: 2px/);
  assert.match(one.css, /margin: 2px/);
  assert.ok(compileLatticeStyle(compiler, { name: "t", text }, { minified: true }).css.length < one.css.length);
});

test("real compiler: errors name file, line and column and emit no CSS", () => {
  const compiler = createTranspilerLatticeCompiler();
  const undef = () => compileLatticeStyle(compiler, { name: "bad.lattice", text: "a {\n  color: $nope;\n}\n" });
  assert.throws(undef, (e: unknown) => e instanceof LatticeStyleError && e.file === "bad.lattice" && e.line === 2 && e.column > 0);
  assert.throws(
    () => compileLatticeStyle(compiler, { name: "syn.lattice", text: "a { color: red;\n" }),
    (e: unknown) => e instanceof LatticeStyleError && e.file === "syn.lattice",
  );
});

test("empty source compiles to empty CSS", () => {
  assert.equal(compileLatticeStyle(createTranspilerLatticeCompiler(), { name: "e", text: "" }).css, "");
});

/**
 * Tests for the browser-compatible Lattice transpiler.
 *
 * Note: browser-transpiler.ts uses Vite `?raw` imports to load grammar files
 * at build time. In vitest, `?raw` imports of files outside the project root
 * do not resolve correctly (Vite restricts filesystem access to the project
 * root). Instead, we test with `transpileLatticeInBrowser` from the
 * lattice-transpiler package which uses identical logic but with embedded
 * grammar strings. Both implementations use the same pipeline:
 *   GrammarLexer → GrammarParser → LatticeTransformer → CSSEmitter
 *
 * browser-transpiler.ts (the Vite `?raw` boundary) is a two-line wiring of
 * the bundled grammar strings into `createLatticeTranspiler`; the pipeline
 * itself lives in transpile-core.ts, which takes the grammar text as
 * parameters and is tested directly below with the repository's grammar
 * files read by the test (the only place a file is read).
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { transpileLatticeInBrowser } from "@coding-adventures/lattice-transpiler/src/browser.js";
import { createLatticeTranspiler } from "../src/transpile-core.js";

/** Wrapper matching the browser-transpiler API for test convenience. */
function transpile(
  source: string,
  options: { minified?: boolean; indent?: string } = {}
): { success: true; css: string } | { success: false; error: string } {
  try {
    const css = transpileLatticeInBrowser(source, options);
    return { success: true, css };
  } catch (err) {
    const message =
      err instanceof Error ? err.message : "Unknown compilation error";
    return { success: false, error: message };
  }
}

describe("transpileLatticeBrowser", () => {
  it("transpiles a plain CSS rule unchanged", () => {
    const result = transpile("h1 { color: red; }");
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.css).toContain("h1");
      expect(result.css).toContain("color: red");
    }
  });

  it("substitutes a variable", () => {
    const result = transpile(
      "$brand: #4a90d9;\n.btn { color: $brand; }"
    );
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.css).toContain("#4a90d9");
      expect(result.css).not.toContain("$brand");
    }
  });

  it("expands a mixin", () => {
    const result = transpile(
      "@mixin bold() { font-weight: bold; }\n.title { @include bold(); }"
    );
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.css).toContain("font-weight: bold");
    }
  });

  it("returns an error for an undefined variable", () => {
    const result = transpile(".btn { color: $undefined-var; }");
    expect(result.success).toBe(false);
  });

  it("handles minified output", () => {
    const result = transpile("h1 { color: red; }", {
      minified: true,
    });
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.css).not.toContain("\n  ");
    }
  });

  it("expands a @for loop", () => {
    const result = transpile(
      "@for $i from 1 through 3 { .item { order: $i; } }"
    );
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.css).toContain("order: 1");
      expect(result.css).toContain("order: 2");
      expect(result.css).toContain("order: 3");
    }
  });
});

// ---------------------------------------------------------------------------
// The program's own pipeline (src/transpile-core.ts), fed the grammar text.
// ---------------------------------------------------------------------------

function readGrammar(name: string): string {
  const url = new URL(`../../../../grammars/lattice/${name}`, import.meta.url);
  return readFileSync(fileURLToPath(url), "utf8");
}

const transpileCore = createLatticeTranspiler({
  tokensText: readGrammar("lattice.tokens"),
  grammarText: readGrammar("lattice.grammar"),
});

describe("createLatticeTranspiler (program pipeline)", () => {
  it("transpiles a plain CSS rule unchanged", () => {
    const result = transpileCore("h1 { color: red; }");
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.css).toContain("h1");
      expect(result.css).toContain("color: red");
    }
  });

  it("substitutes a variable", () => {
    const result = transpileCore("$brand: #4a90d9;\n.btn { color: $brand; }");
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.css).toContain("#4a90d9");
      expect(result.css).not.toContain("$brand");
    }
  });

  it("expands a mixin", () => {
    const result = transpileCore("@mixin bold() { font-weight: bold; }\n.title { @include bold(); }");
    expect(result.success).toBe(true);
    if (result.success) expect(result.css).toContain("font-weight: bold");
  });

  it("returns an error message for an undefined variable", () => {
    const result = transpileCore(".btn { color: $undefined-var; }");
    expect(result.success).toBe(false);
    if (!result.success) expect(result.error.length).toBeGreaterThan(0);
  });

  it("handles minified output", () => {
    const result = transpileCore("h1 { color: red; }", { minified: true });
    expect(result.success).toBe(true);
    if (result.success) expect(result.css).not.toContain("\n  ");
  });

  it("honours a custom indent", () => {
    const result = transpileCore("h1 { color: red; }", { indent: "    " });
    expect(result.success).toBe(true);
    if (result.success) expect(result.css).toContain("    color: red");
  });

  it("expands a @for loop", () => {
    const result = transpileCore("@for $i from 1 through 3 { .item { order: $i; } }");
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.css).toContain("order: 1");
      expect(result.css).toContain("order: 3");
    }
  });

  it("returns an error for an undefined mixin", () => {
    const result = transpileCore(".a { @include missing(); }");
    expect(result.success).toBe(false);
  });

  it("agrees with the package transpiler on the same input", () => {
    const source = "$c: blue;\n.a { color: $c; }";
    const viaCore = transpileCore(source);
    expect(viaCore.success).toBe(true);
    if (viaCore.success) expect(viaCore.css).toBe(transpileLatticeInBrowser(source));
  });
});

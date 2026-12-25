/**
 * transpile-core.ts - the Lattice -> CSS pipeline, free of build-tool and
 * host-service concerns.
 *
 * `createLatticeTranspiler` receives the text of the two grammar files as
 * parameters. The application boundary (browser-transpiler.ts) supplies
 * them from Vite `?raw` imports; tests supply them from whatever source they
 * like. Nothing here imports a bundler feature or touches a file system.
 */

// ── Grammar-tools: parse the text into structured grammar objects ─────────────

import {
  parseTokenGrammar,
  parseParserGrammar,
} from "@coding-adventures/grammar-tools";

// ── Lexer / Parser: generic grammar-driven engines ───────────────────────────

import { GrammarLexer } from "@coding-adventures/lexer";
import { GrammarParser } from "@coding-adventures/parser";

// ── Lattice-specific transformation engine ────────────────────────────────────
//
// These classes are pure TypeScript — no file I/O — so they work in browsers.

import {
  LatticeTransformer,
  CSSEmitter,
} from "@coding-adventures/lattice-ast-to-css";

// ── Public API ────────────────────────────────────────────────────────────────

/** The text of lattice.tokens and lattice.grammar. */
export interface GrammarTexts {
  tokensText: string;
  grammarText: string;
}

/** Options for the browser transpiler. */
export interface TranspileOptions {
  /** Emit minified CSS with no unnecessary whitespace. Default: false. */
  minified?: boolean;
  /** Indentation string for pretty-printed output. Default: "  " (2 spaces). */
  indent?: string;
}

/** Result returned by transpileLatticeBrowser(). */
export type TranspileResult =
  | { success: true; css: string }
  | { success: false; error: string };

/**
 * Transpile Lattice source text to CSS in the browser.
 *
 * This function is equivalent to the Node.js `transpileLattice()` function
 * from `@coding-adventures/lattice-transpiler`, but works without a file
 * system because the grammar files are embedded at build time.
 *
 * Three-pass compilation:
 *   1. Tokenize with the embedded lattice.tokens grammar
 *   2. Parse into an AST with the embedded lattice.grammar rules
 *   3. Transform: collect symbols, expand variables/mixins/control-flow
 *   4. Emit: render the clean CSS AST as a string
 *
 * @param source  - Lattice source text.
 * @param options - Formatting options (minified, indent).
 * @returns       An object with `success: true` and `css`, or `success: false`
 *                and an error message string suitable for display.
 *
 * @example
 *   const result = transpileLatticeBrowser("$color: red; .btn { color: $color; }");
 *   if (result.success) console.log(result.css);
 *   else console.error(result.error);
 */
export function createLatticeTranspiler(
  grammars: GrammarTexts,
): (source: string, options?: TranspileOptions) => TranspileResult {
  // Parse the grammars once and reuse them for every transpilation.
  const tokenGrammar = parseTokenGrammar(grammars.tokensText);
  const parserGrammar = parseParserGrammar(grammars.grammarText);

  return function transpileLatticeBrowser(
    source: string,
    options: TranspileOptions = {},
  ): TranspileResult {
    const { minified = false, indent = "  " } = options;

    try {
      // ── Step 1: Tokenize ─────────────────────────────────────────────────────
      //
      // The GrammarLexer converts the raw Lattice source text into a flat array
      // of Token objects. Whitespace and comments are automatically skipped by
      // the lexer's skip patterns defined in lattice.tokens.

      const tokens = new GrammarLexer(source, tokenGrammar).tokenize();

      // ── Step 2: Parse ────────────────────────────────────────────────────────
      //
      // The GrammarParser converts the token array into an Abstract Syntax Tree
      // (AST). The root node has rule_name "stylesheet" and contains child nodes
      // for every CSS rule and Lattice construct in the source.

      const ast = new GrammarParser(tokens, parserGrammar).parse();

      // ── Step 3: Transform ────────────────────────────────────────────────────
      //
      // The LatticeTransformer performs three passes over the AST:
      //   Pass 1 (Module Resolution): Resolve @use directives. In the browser
      //           playground, @use will raise LatticeError — no file system.
      //   Pass 2 (Symbol Collection): Extract variable/mixin/function definitions
      //           into registries. Remove definition nodes from the tree.
      //   Pass 3 (Expansion): Substitute $variables, inline @include mixins,
      //           evaluate @if/@for/@each control flow, call @function bodies.
      // The result is a clean CSS AST with no Lattice nodes.

      const transformer = new LatticeTransformer();
      const cssAst = transformer.transform(ast);

      // ── Step 4: Emit ─────────────────────────────────────────────────────────
      //
      // The CSSEmitter renders the clean CSS AST as a formatted string. Two modes:
      //   Pretty-print: 2-space indentation, blank lines between rules (default)
      //   Minified: no unnecessary whitespace, no line breaks

      const emitter = new CSSEmitter(indent, minified);
      const css = emitter.emit(cssAst);

      return { success: true, css };
    } catch (err) {
      // Any LatticeError (undefined variable, wrong arity, circular reference,
      // etc.) or ParseError from the grammar engine is caught here and returned
      // as a human-readable error message.
      const message =
        err instanceof Error ? err.message : "Unknown compilation error";
      return { success: false, error: message };
    }
  };
}

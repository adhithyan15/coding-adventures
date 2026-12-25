/**
 * Browser-Compatible Lattice Transpiler
 * ======================================
 *
 * The Node.js lattice-transpiler package reads grammar files from disk using
 * `fs.readFileSync`. That works perfectly in Node.js but breaks in a browser
 * environment where the file system is not accessible.
 *
 * This module solves the problem by importing the grammar files as raw strings
 * at Vite build time (via the `?raw` suffix). Vite replaces the import with
 * an inline string constant, so at runtime in the browser there are no file
 * system reads — the grammar is already embedded in the JavaScript bundle.
 *
 * Architecture:
 *
 *   lattice.tokens  ──(Vite ?raw)──► string constant LATTICE_TOKENS_TEXT
 *   lattice.grammar ──(Vite ?raw)──► string constant LATTICE_GRAMMAR_TEXT
 *       │
 *       ▼
 *   parseTokenGrammar / parseParserGrammar  (grammar-tools, pure JS)
 *       │
 *       ▼
 *   GrammarLexer → GrammarParser  (lexer/parser packages, pure JS)
 *       │
 *       ▼
 *   LatticeTransformer → CSSEmitter  (lattice-ast-to-css, pure JS)
 *       │
 *       ▼
 *   CSS string  ◄────────────────────────────────────────────────────
 *
 * The key insight: the transformation engine (GrammarLexer, GrammarParser,
 * LatticeTransformer, CSSEmitter) is pure JavaScript/TypeScript with no
 * Node.js-specific APIs. Only the thin wrapper functions that *locate* and
 * *read* the grammar files are Node.js-specific. This module replaces those
 * wrappers with Vite-inlined constants.
 *
 * Note on @use directives:
 *
 * The @use module system reads external .lattice files from disk (Pass 1 of
 * the transformer). This is not supported in the browser playground because
 * there is no file system. Any @use directive will produce a LatticeError at
 * compile time. All other Lattice features work fully.
 */

// ── Grammar files inlined at build time by Vite ──────────────────────────────
//
// The `?raw` suffix tells Vite to embed each file as a string constant in the
// bundle. This module is the application boundary: it is the only place that
// depends on that bundler feature. The pipeline itself lives in
// transpile-core.ts and receives the strings as parameters.

import LATTICE_TOKENS_TEXT from "../../../../grammars/lattice/lattice.tokens?raw";
import LATTICE_GRAMMAR_TEXT from "../../../../grammars/lattice/lattice.grammar?raw";
import { createLatticeTranspiler } from "./transpile-core";

export type { TranspileOptions, TranspileResult } from "./transpile-core";

/** Transpile Lattice source text to CSS using the bundled grammars. */
export const transpileLatticeBrowser = createLatticeTranspiler({
  tokensText: LATTICE_TOKENS_TEXT,
  grammarText: LATTICE_GRAMMAR_TEXT,
});

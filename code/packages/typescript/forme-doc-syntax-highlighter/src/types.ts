/**
 * Public contracts for source-preserving lexical annotations.
 *
 * @module types
 */

import type { CodeBlockNode, FencedBlockNode } from "@coding-adventures/document-ast";

/**
 * Backend-neutral, closed presentation vocabulary shared by AST consumers.
 */
export type { CodeTokenType as TokenType, CodeHighlightSpan as HighlightSpan } from "@coding-adventures/document-ast";
import type { CodeHighlightSpan as HighlightSpan, CodeTokenType as TokenType } from "@coding-adventures/document-ast";

/** Source offsets are UTF-16 code units, as in String.slice and GrammarLexer. */
export interface HighlightRange {
  readonly start: number;
  readonly end: number;
  readonly type: TokenType;
}

/** Only this narrow pure collaborator is injected; it receives no host handle. */
export interface HighlightTokenizer {
  tokenize(source: string, language: string, maxTokens: number): readonly HighlightRange[] | null;
}

export type HighlightReason = "highlighted" | "empty" | "unsupported" | "no-tokenizer" | "source-limit" | "invalid-ranges" | "lexer-rejected";
export interface HighlightResult {
  readonly spans: readonly HighlightSpan[];
  readonly reason: HighlightReason;
}

/**
 * A `CodeBlockNode` augmented with a `highlighted` span sequence.
 *
 * Extends `CodeBlockNode` (not `DecoratedCodeBlockNode`) on the type
 * side so callers can highlight raw, decorated, or any future
 * super-type of code blocks — the highlighter is composition-friendly.
 * At runtime, any extra fields on the input node ride through
 * unchanged (object spread), so a decorated block stays decorated
 * after highlighting.
 */
export interface HighlightedCodeBlockNode extends CodeBlockNode {
  readonly highlighted: readonly HighlightSpan[];
}

/**
 * Optional explicit lexical adapter. The highlighter has no ambient default.
 */
export interface HighlightOptions {
  /** Explicitly selected first-party adapters; absent means plain text. */
  readonly tokenizer?: HighlightTokenizer;
  /** Presentation belongs to the downstream stylesheet; retained for compatibility. */
  readonly theme?: string;
}

/** Source-preserving TE04 variant; legacy code interfaces remain unchanged. */
export interface HighlightedFencedBlockNode extends FencedBlockNode {
  readonly highlighted: readonly HighlightSpan[];
}

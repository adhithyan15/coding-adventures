/**
 * First-party binding for the qualified grammar projections.
 *
 * These are generated build-time projections of the repository `.tokens`
 * files. Selecting this optional module binds the three exact lexer grammars;
 * a fence name never loads a module or reads a grammar file.
 */
import { GrammarLexer } from "@coding-adventures/lexer";
import { TOKEN_GRAMMAR as json } from "@coding-adventures/json-lexer";
import { TOKEN_GRAMMAR_TS5_8 as typescript } from "@coding-adventures/typescript-lexer";
import { TOKEN_GRAMMAR as lattice } from "@coding-adventures/lattice-lexer";
import { MAX_RANGES } from "./highlighter.js";
import type { HighlightRange, HighlightTokenizer, TokenType } from "./types.js";

function classify(type: string): TokenType {
  if (/COMMENT/.test(type)) return "comment";
  if (/STRING|TEMPLATE|URL_TOKEN/.test(type)) return "string";
  if (/REGEX/.test(type)) return "regex";
  if (/NUMBER|INT|FLOAT|DIMENSION|PERCENTAGE|BIGINT/.test(type)) return "number";
  if (/KEYWORD|TRUE|FALSE|NULL|UNDEFINED|AT_KEYWORD/.test(type)) return "keyword";
  if (/WHITESPACE|NEWLINE|HASHBANG/.test(type)) return "plain";
  if (/NAME|IDENT|VARIABLE|CUSTOM_PROPERTY|HASH|PLACEHOLDER/.test(type)) return "identifier";
  if (/BRACE|BRACKET|PAREN|COMMA|COLON|SEMICOLON|DOT/.test(type)) return "punctuation";
  return "operator";
}

export function createRepositoryTokenizer(): HighlightTokenizer {
  return Object.freeze({
    tokenize(source: string, language: string, maxTokens: number): readonly HighlightRange[] | null {
      const grammar = language === "json" ? json
        : ["ts", "typescript", "typescript5.8"].includes(language) ? typescript
        : language === "lattice" ? lattice : null;
      if (grammar === null) return null;
      const tokens = new GrammarLexer(source, grammar, { preserveSourceInfo: true, maxTokens }).tokenize();
      const ranges: HighlightRange[] = [];
      const add = (start: number, end: number, type: string): void => {
        if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 0 || end <= start || end > source.length) {
          throw new Error("invalid-source-range");
        }
        if (ranges.length >= MAX_RANGES) throw new Error("range-limit");
        ranges.push({ start, end, type: classify(type) });
      };
      for (const token of tokens) {
        for (const trivia of token.leadingTrivia ?? []) add(trivia.startOffset, trivia.endOffset, trivia.type);
        if (token.type !== "EOF") {
          if (token.startOffset === undefined || token.endOffset === undefined) throw new Error("missing-source-range");
          add(token.startOffset, token.endOffset, token.type);
        }
      }
      return ranges;
    },
  });
}

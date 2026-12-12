/** Pure DOC01 transform. Import ./grammars separately to bind the repository lexer adapters. */
export { highlightCodeBlocks, highlight, highlightDetailed, MAX_SOURCE_UNITS, MAX_TOKENS, MAX_RANGES } from "./highlighter.js";
export { SUPPORTED_LANGUAGES, isSupportedLanguage } from "./supported-languages.js";
export type { HighlightSpan, HighlightedCodeBlockNode, HighlightedFencedBlockNode, HighlightOptions, TokenType, HighlightRange, HighlightTokenizer, HighlightResult, HighlightReason } from "./types.js";

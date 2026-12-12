/** DOC01: source-preserving highlighting with an explicitly injected tokenizer. */
import type {
  DocumentNode,
  BlockNode,
  CodeBlockNode,
  FencedBlockNode,
  BlockquoteNode,
  ListNode,
  ListItemNode,
  TaskItemNode,
  ListChildNode,
} from "@coding-adventures/document-ast";

import type {
  HighlightedCodeBlockNode,
  HighlightedFencedBlockNode,
  HighlightSpan,
  HighlightOptions,
  HighlightResult,
} from "./types.js";

// ─────────────────────────────────────────────────────────────────────
// Public entry
// ─────────────────────────────────────────────────────────────────────

/**
 * Walk a `DocumentNode` and attach a `highlighted` span sequence to
 * every code block.
 *
 * Tokenization is optional and explicitly injected. Unsupported languages,
 * rejected input, and absent adapters remain source-preserving plain text.
 *
 * @param doc - The input DocumentNode.
 * @param options - Optional tokenizer and presentation configuration.
 * @returns A new DocumentNode with every `CodeBlockNode` replaced by
 *          a `HighlightedCodeBlockNode`.
 */
export function highlightCodeBlocks(
  doc: DocumentNode,
  options: HighlightOptions = {},
): DocumentNode {
  return {
    type: "document",
    children: doc.children.map((child) => walkBlock(child, options)),
  };
}

/**
 * Stand-alone helper for callers who already have the raw code
 * string and just want the span array (no AST involved).
 *
 * @param value - The raw code text.
 * @param language - Optional language hint; unsupported names remain plain.
 * @returns Source-preserving spans, or `[]` if `value` is empty.
 */
export const MAX_SOURCE_UNITS = 65_536;
export const MAX_TOKENS = 16_384;
export const MAX_RANGES = 32_768;

/** Never display token.value: grammar engines may decode escape spelling. */
export function highlightDetailed(value: string, language: string | null = null, options: HighlightOptions = {}): HighlightResult {
  const plain = (reason: HighlightResult["reason"]): HighlightResult => ({
    spans: value.length === 0 ? [] : [{ type: "plain", value }], reason,
  });
  if (value.length === 0) return plain("empty");
  if (value.length > MAX_SOURCE_UNITS) return plain("source-limit");
  if (options.tokenizer === undefined) return plain("no-tokenizer");
  if (language === null || language.length > 64) return plain("unsupported");
  try {
    const ranges = options.tokenizer.tokenize(value, language.trim().toLowerCase(), MAX_TOKENS);
    if (ranges === null) return plain("unsupported");
    if (!Array.isArray(ranges) || ranges.length > MAX_RANGES) return plain("invalid-ranges");
    const spans: HighlightSpan[] = [];
    let offset = 0;
    for (const range of ranges) {
      if (range === null || typeof range !== "object"
        || !Number.isSafeInteger(range.start) || !Number.isSafeInteger(range.end)
        || range.start < offset || range.end <= range.start || range.end > value.length
        || splitsSurrogatePair(value, range.start) || splitsSurrogatePair(value, range.end)
        || !TOKEN_TYPES.has(range.type)) return plain("invalid-ranges");
      if (range.start > offset) {
        if (spans.length >= MAX_RANGES) return plain("invalid-ranges");
        spans.push({ type: "plain", value: value.slice(offset, range.start) });
      }
      if (spans.length >= MAX_RANGES) return plain("invalid-ranges");
      spans.push({ type: range.type, value: value.slice(range.start, range.end) });
      offset = range.end;
    }
    if (offset < value.length) {
      if (spans.length >= MAX_RANGES) return plain("invalid-ranges");
      spans.push({ type: "plain", value: value.slice(offset) });
    }
    return { spans, reason: "highlighted" };
  } catch {
    // Diagnostics are stable codes, never raw exception/source text.
    return plain("lexer-rejected");
  }
}

const TOKEN_TYPES = new Set(["plain", "keyword", "string", "number", "comment", "operator", "punctuation", "identifier", "function", "type", "constant", "tag", "attribute", "regex"]);

function splitsSurrogatePair(source: string, offset: number): boolean {
  if (offset <= 0 || offset >= source.length) return false;
  const before = source.charCodeAt(offset - 1);
  const after = source.charCodeAt(offset);
  return before >= 0xD800 && before <= 0xDBFF && after >= 0xDC00 && after <= 0xDFFF;
}

export function highlight(value: string, language: string | null = null, options: HighlightOptions = {}): HighlightSpan[] {
  return [...highlightDetailed(value, language, options).spans];
}

// ─────────────────────────────────────────────────────────────────────
// Recursive walk — mirrors forme-doc-code-block-decorator's structure
// so the pipeline stays consistent.
// ─────────────────────────────────────────────────────────────────────

function walkBlock(block: BlockNode, options: HighlightOptions): BlockNode {
  switch (block.type) {
    case "fenced_block":
    case "code_block":
      return decorate(block, options);
    case "blockquote":
      return walkBlockquote(block, options);
    case "list":
      return walkList(block, options);
    case "list_item":
      return walkListItem(block, options);
    case "task_item":
      return walkTaskItem(block, options);
    default:
      return block;
  }
}

function walkBlockquote(node: BlockquoteNode, options: HighlightOptions): BlockquoteNode {
  return { type: "blockquote", children: node.children.map(child => walkBlock(child, options)) };
}

function walkList(node: ListNode, options: HighlightOptions): ListNode {
  return {
    type: "list",
    ordered: node.ordered,
    start: node.start,
    tight: node.tight,
    children: node.children.map(child => walkListChild(child, options)),
  };
}

function walkListChild(child: ListChildNode, options: HighlightOptions): ListChildNode {
  return child.type === "task_item" ? walkTaskItem(child, options) : walkListItem(child, options);
}

function walkListItem(node: ListItemNode, options: HighlightOptions): ListItemNode {
  return { type: "list_item", children: node.children.map(child => walkBlock(child, options)) };
}

function walkTaskItem(node: TaskItemNode, options: HighlightOptions): TaskItemNode {
  return {
    type: "task_item",
    checked: node.checked,
    children: node.children.map(child => walkBlock(child, options)),
  };
}

// ─────────────────────────────────────────────────────────────────────
// Block annotation
// ─────────────────────────────────────────────────────────────────────

/**
 * Build a `HighlightedCodeBlockNode` from any `CodeBlockNode`
 * (including subtypes like `DecoratedCodeBlockNode` — the spread
 * preserves their added fields).
 */
function decorate(block: CodeBlockNode | FencedBlockNode, options: HighlightOptions): HighlightedCodeBlockNode | HighlightedFencedBlockNode {
  return {
    // Preserve every field on the input node (incl. decorator fields
    // like `copyable`, `languageLabel`, `filename`, `lineNumbers`).
    ...block,
    // Add (or overwrite) the highlighted span sequence.
    highlighted: highlight(block.value, block.type === "fenced_block" ? block.name : block.language, options),
  };
}

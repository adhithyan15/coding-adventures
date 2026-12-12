/**
 * highlighter.test.ts — source-preserving transform and adapter tests.
 *
 * Core callers without an injected tokenizer remain plain text, while
 * injected adapters preserve the original UTF-16 source exactly.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { highlightCodeBlocks, highlight, highlightDetailed } from "../src/index.js";
import { createRepositoryTokenizer } from "../src/grammars.js";
import type {
  DocumentNode,
  BlockNode,
  CodeBlockNode,
  ParagraphNode,
  BlockquoteNode,
  ListNode,
  ListItemNode,
  TaskItemNode,
  InlineNode,
} from "@coding-adventures/document-ast";
import type { HighlightedCodeBlockNode, HighlightSpan } from "../src/types.js";

// ─────────────────────────────────────────────────────────────────────
// AST builders
// ─────────────────────────────────────────────────────────────────────

function text(value: string): InlineNode {
  return { type: "text", value };
}
function paragraph(...children: InlineNode[]): ParagraphNode {
  return { type: "paragraph", children };
}
function codeBlock(language: string | null, value: string): CodeBlockNode {
  return { type: "code_block", language, value };
}
function blockquote(...children: BlockNode[]): BlockquoteNode {
  return { type: "blockquote", children };
}
function list(ordered: boolean, ...items: (ListItemNode | TaskItemNode)[]): ListNode {
  return {
    type: "list",
    ordered,
    start: ordered ? 1 : null,
    tight: true,
    children: items,
  };
}
function item(...children: BlockNode[]): ListItemNode {
  return { type: "list_item", children };
}
function taskItem(checked: boolean, ...children: BlockNode[]): TaskItemNode {
  return { type: "task_item", checked, children };
}
function doc(...children: BlockNode[]): DocumentNode {
  return { type: "document", children };
}

/** Concatenating span values reconstructs the original. */
function reconstruct(spans: readonly HighlightSpan[]): string {
  return spans.map((s) => s.value).join("");
}

// ─────────────────────────────────────────────────────────────────────
// `highlight` stand-alone helper
// ─────────────────────────────────────────────────────────────────────

describe("highlight — no tokenizer binding", () => {
  it("returns one plain span for non-empty input", () => {
    expect(highlight("const x = 1;\n")).toEqual([{ type: "plain", value: "const x = 1;\n" }]);
  });
  it("returns [] for empty input", () => {
    expect(highlight("")).toEqual([]);
  });
  it("keeps unsupported or unbound source plain", () => {
    expect(highlight("x", "ts")).toEqual([{ type: "plain", value: "x" }]);
    expect(highlight("x", null)).toEqual([{ type: "plain", value: "x" }]);
    expect(highlight("x", "cobol")).toEqual([{ type: "plain", value: "x" }]);
  });
  it("preserves whitespace and newlines exactly", () => {
    const code = "  a\n\nb\t\n";
    expect(reconstruct(highlight(code))).toBe(code);
  });
});

describe("DOC01 grammar adapter and bounded ranges", () => {
  const tokenizer = createRepositoryTokenizer();
  const reconstructDetailed = (source: string, language: string) => {
    const result = highlightDetailed(source, language, { tokenizer });
    expect(result.spans.map(span => span.value).join("")).toBe(source);
    return result;
  };

  it("uses repository JSON, TypeScript 5.8, and Lattice token grammars", () => {
    const json = reconstructDetailed('{"name": "🚀\\u2603"}\r\n', "json");
    expect(json.reason).toBe("highlighted");
    expect(json.spans.some(span => span.type === "string" && span.value === '"🚀\\u2603"')).toBe(true);
    const ts = reconstructDetailed('const cafe = "🚀\\u0061"; // ok\r\n', "typescript5.8");
    expect(ts.reason).toBe("highlighted");
    expect(ts.spans.some(span => span.type === "keyword" && span.value === "const")).toBe(true);
    expect(ts.spans.some(span => span.type === "string" && span.value === '"🚀\\u0061"')).toBe(true);
    const lattice = reconstructDetailed(".card { color: #abc; }\n", "lattice");
    expect(lattice.reason).toBe("highlighted");
    expect(lattice.spans.some(span => span.type === "identifier")).toBe(true);
  });

  it("leaves unsupported and lexically rejected snippets as plain source", () => {
    expect(reconstructDetailed("const x = 1", "tsx").reason).toBe("unsupported");
    const input = "`unfinished";
    const result = reconstructDetailed(input, "ts");
    expect(result.reason).toBe("lexer-rejected");
  });

  it("rejects malformed, hostile, over-budget, and surrogate-splitting injected ranges", () => {
    const source = "a🚀<b>";
    const cases = [
      [{ start: 0, end: 2, type: "keyword" }, { start: 2, end: 6, type: "identifier" }],
      [{ start: -1, end: 1, type: "keyword" }],
      [{ start: 0, end: 1, type: "script\" onclick=\"x" }],
      [{ start: 0.5, end: 1, type: "keyword" }],
    ];
    for (const ranges of cases) {
      const result = highlightDetailed(source, "ts", { tokenizer: { tokenize: () => ranges } });
      expect(result.reason).toBe("invalid-ranges");
      expect(result.spans).toEqual([{ type: "plain", value: source }]);
    }
    expect(highlightDetailed("x".repeat(65_537), "ts", { tokenizer }).reason).toBe("source-limit");
    expect(highlightDetailed("x", "ts", { tokenizer: { tokenize: () => { throw new Error("secret source"); } } })).toEqual({ spans: [{ type: "plain", value: "x" }], reason: "lexer-rejected" });
  });

  it("snapshots injected range fields exactly once before validating and emitting", () => {
    const source = "x";
    let typeReads = 0;
    let startReads = 0;
    const range = {
      get start() { startReads += 1; return startReads === 1 ? 0 : 999; },
      get end() { return 1; },
      get type() { typeReads += 1; return typeReads === 1 ? "keyword" : "script\" onclick=\"x"; },
    };
    const result = highlightDetailed(source, "ts", { tokenizer: { tokenize: () => [range] } });
    expect(result.reason).toBe("highlighted");
    expect(result.spans).toEqual([{ type: "keyword", value: "x" }]);
    expect(startReads).toBe(1);
    expect(typeReads).toBe(1);
  });

  it("does not invoke a tokenizer's custom array iterator", () => {
    const ranges = Object.assign([{ start: 0, end: 1, type: "keyword" as const }], {
      [Symbol.iterator]: function* () { yield { start: 0, end: 1, type: "script\" onclick=\"x" }; },
    });
    expect(highlightDetailed("x", "ts", { tokenizer: { tokenize: () => ranges } })).toEqual({
      spans: [{ type: "keyword", value: "x" }], reason: "highlighted",
    });
  });

  it("snapshots the tokenizer range-array length before bounded indexed traversal", () => {
    let lengthReads = 0;
    const ranges = new Proxy([{ start: 0, end: 1, type: "keyword" as const }], {
      get(target, property, receiver) {
        if (property === "length") return ++lengthReads === 1 ? target.length : 32_769;
        return Reflect.get(target, property, receiver);
      },
    });
    expect(highlightDetailed("x", "ts", { tokenizer: { tokenize: () => ranges } })).toEqual({
      spans: [{ type: "keyword", value: "x" }], reason: "highlighted",
    });
    expect(lengthReads).toBe(1);
  });

  it("accepts exact range ceilings and rejects range, token, and emitted-span overflow", () => {
    const source = "x".repeat(32_768);
    const exactRanges = Array.from({ length: 32_768 }, (_, start) => ({ start, end: start + 1, type: "identifier" as const }));
    expect(highlightDetailed(source, "ts", { tokenizer: { tokenize: () => exactRanges } }).reason).toBe("highlighted");
    expect(highlightDetailed(source + "x", "ts", { tokenizer: { tokenize: () => [...exactRanges, { start: 32_768, end: 32_769, type: "identifier" }] } }).reason).toBe("invalid-ranges");

    const sparse = Array.from({ length: 16_385 }, (_, index) => ({ start: index * 2, end: index * 2 + 1, type: "identifier" as const }));
    expect(highlightDetailed("x ".repeat(16_385), "ts", { tokenizer: { tokenize: () => sparse } }).reason).toBe("invalid-ranges");
    expect(highlightDetailed("x ".repeat(16_383), "ts", { tokenizer }).reason).toBe("highlighted");
    expect(highlightDetailed("x ".repeat(16_384), "ts", { tokenizer }).reason).toBe("lexer-rejected");
  });

  it("repeats deterministically across mixed line endings and Unicode", () => {
    const source = "// 🚀\r\nconst x = \"<tag>&\\u003c\";\n";
    expect(highlightDetailed(source, "ts", { tokenizer })).toEqual(highlightDetailed(source, "ts", { tokenizer }));
  });

  it("reconstructs seeded generated TypeScript snippets across comments, escapes, Unicode, and CRLF", () => {
    let state = 0x21010;
    for (let index = 0; index < 128; index++) {
      state ^= state << 13; state ^= state >>> 17; state ^= state << 5;
      const source = `// case ${index} 🚀\r\nconst value_${index} = "<${state}>&\\u2603" + ${state >>> 0};\n`;
      const first = reconstructDetailed(source, "ts");
      expect(first.reason).toBe("highlighted");
      expect(highlightDetailed(source, "ts", { tokenizer })).toEqual(first);
    }
  });
});

// ─────────────────────────────────────────────────────────────────────
// `highlightCodeBlocks` walker
// ─────────────────────────────────────────────────────────────────────

describe("highlightCodeBlocks — top-level", () => {
  it("empty document", () => {
    const r = highlightCodeBlocks(doc());
    expect(r.children).toEqual([]);
  });
  it("no code blocks: non-code children pass through by reference", () => {
    const p = paragraph(text("hi"));
    const r = highlightCodeBlocks(doc(p));
    expect(r.children).toHaveLength(1);
    expect(r.children[0]).toBe(p);
  });
  it("single code block gets a `highlighted` field", () => {
    const r = highlightCodeBlocks(doc(codeBlock("ts", "x = 1\n")));
    const b = r.children[0] as HighlightedCodeBlockNode;
    expect(b.type).toBe("code_block");
    expect(b.language).toBe("ts");
    expect(b.value).toBe("x = 1\n");
    expect(b.highlighted).toEqual([{ type: "plain", value: "x = 1\n" }]);
  });
  it("multiple code blocks all get highlighted", () => {
    const r = highlightCodeBlocks(doc(
      codeBlock("ts", "a"),
      codeBlock("py", "b"),
      codeBlock(null, "c"),
    ));
    expect((r.children[0] as HighlightedCodeBlockNode).highlighted).toEqual([{ type: "plain", value: "a" }]);
    expect((r.children[1] as HighlightedCodeBlockNode).highlighted).toEqual([{ type: "plain", value: "b" }]);
    expect((r.children[2] as HighlightedCodeBlockNode).highlighted).toEqual([{ type: "plain", value: "c" }]);
  });
  it("empty code block gets highlighted: []", () => {
    const r = highlightCodeBlocks(doc(codeBlock("ts", "")));
    const b = r.children[0] as HighlightedCodeBlockNode;
    expect(b.highlighted).toEqual([]);
  });
  it("options.theme is accepted but ignored", () => {
    const r = highlightCodeBlocks(doc(codeBlock("ts", "x")), { theme: "github-light" });
    const b = r.children[0] as HighlightedCodeBlockNode;
    expect(b.highlighted).toEqual([{ type: "plain", value: "x" }]);
  });
});

describe("highlightCodeBlocks — tiling invariant", () => {
  it("span values concatenate to original value (any input)", () => {
    const samples = [
      "",
      "x",
      "const x = 1;\n",
      "  weird\n\nwhitespace\t\n",
      "🚀 emoji 中文 ünïcödé\n",
      "//\n".repeat(100),
    ];
    for (const code of samples) {
      const r = highlightCodeBlocks(doc(codeBlock("ts", code)));
      const b = r.children[0] as HighlightedCodeBlockNode;
      expect(reconstruct(b.highlighted)).toBe(code);
    }
  });
});

// ─────────────────────────────────────────────────────────────────────
// Container recursion
// ─────────────────────────────────────────────────────────────────────

describe("highlightCodeBlocks — container recursion", () => {
  it("blockquote-wrapped code block", () => {
    const r = highlightCodeBlocks(doc(blockquote(codeBlock("ts", "x\n"))));
    const bq = r.children[0] as BlockquoteNode;
    expect(bq.type).toBe("blockquote");
    const b = bq.children[0] as HighlightedCodeBlockNode;
    expect(b.highlighted).toEqual([{ type: "plain", value: "x\n" }]);
  });
  it("list-item-wrapped", () => {
    const r = highlightCodeBlocks(doc(list(false, item(codeBlock("py", "x")))));
    const lst = r.children[0] as ListNode;
    const li = lst.children[0] as ListItemNode;
    const b = li.children[0] as HighlightedCodeBlockNode;
    expect(b.highlighted).toEqual([{ type: "plain", value: "x" }]);
  });
  it("task-item-wrapped, ordered list metadata preserved", () => {
    const r = highlightCodeBlocks(doc({
      type: "list",
      ordered: true,
      start: 7,
      tight: false,
      children: [taskItem(true, codeBlock("rs", "fn"))],
    } as ListNode));
    const lst = r.children[0] as ListNode;
    expect(lst.ordered).toBe(true);
    expect(lst.start).toBe(7);
    expect(lst.tight).toBe(false);
    const ti = lst.children[0] as TaskItemNode;
    expect(ti.checked).toBe(true);
    const b = ti.children[0] as HighlightedCodeBlockNode;
    expect(b.highlighted).toEqual([{ type: "plain", value: "fn" }]);
  });
  it("deeply nested blockquote → list → list-item → code", () => {
    const r = highlightCodeBlocks(
      doc(blockquote(list(false, item(codeBlock("go", "package main\n"))))),
    );
    const bq = r.children[0] as BlockquoteNode;
    const lst = bq.children[0] as ListNode;
    const li = lst.children[0] as ListItemNode;
    const b = li.children[0] as HighlightedCodeBlockNode;
    expect(b.highlighted).toEqual([{ type: "plain", value: "package main\n" }]);
  });
  it("defensive: list_item at top level", () => {
    const r = highlightCodeBlocks(doc(item(codeBlock("ts", "x"))));
    const li = r.children[0] as ListItemNode;
    expect(li.type).toBe("list_item");
    const b = li.children[0] as HighlightedCodeBlockNode;
    expect(b.highlighted).toEqual([{ type: "plain", value: "x" }]);
  });
  it("defensive: task_item at top level", () => {
    const r = highlightCodeBlocks(doc(taskItem(false, codeBlock("py", "x"))));
    const ti = r.children[0] as TaskItemNode;
    expect(ti.type).toBe("task_item");
    expect(ti.checked).toBe(false);
    const b = ti.children[0] as HighlightedCodeBlockNode;
    expect(b.highlighted).toEqual([{ type: "plain", value: "x" }]);
  });
  it("non-code children inside containers pass through by reference", () => {
    const p = paragraph(text("hi"));
    const r = highlightCodeBlocks(doc(blockquote(p, codeBlock("ts", "x"))));
    const bq = r.children[0] as BlockquoteNode;
    expect(bq.children[0]).toBe(p);
  });
});

describe("highlightCodeBlocks — injected tokenizer with nested metadata", () => {
  it("annotates nested fenced blocks and preserves decorator/list/task fields", () => {
    const source = "🚀\r\n";
    const tokenizer = { tokenize: (text: string) => [{ start: 0, end: text.length, type: "keyword" as const }] };
    const result = highlightCodeBlocks(doc(blockquote(list(false, taskItem(true, {
      type: "fenced_block", name: "ts", info: "ts linenos", value: source,
      filename: "src/example.ts", copyable: true,
    } as unknown as BlockNode)))), { tokenizer });
    const bq = result.children[0] as BlockquoteNode;
    const lst = bq.children[0] as ListNode;
    const task = lst.children[0] as TaskItemNode;
    const block = task.children[0] as BlockNode & { highlighted: HighlightSpan[]; filename: string; copyable: boolean };
    expect(block.highlighted).toEqual([{ type: "keyword", value: source }]);
    expect(block.filename).toBe("src/example.ts");
    expect(block.copyable).toBe(true);
  });
});

// ─────────────────────────────────────────────────────────────────────
// Pass-through types
// ─────────────────────────────────────────────────────────────────────

describe("highlightCodeBlocks — non-container, non-code blocks pass through", () => {
  it("heading", () => {
    const h: BlockNode = { type: "heading", level: 1, children: [text("Title")] };
    const r = highlightCodeBlocks(doc(h));
    expect(r.children[0]).toBe(h);
  });
  it("thematic break", () => {
    const hr: BlockNode = { type: "thematic_break" };
    const r = highlightCodeBlocks(doc(hr));
    expect(r.children[0]).toBe(hr);
  });
  it("raw block", () => {
    const rb: BlockNode = { type: "raw_block", format: "html", value: "<x/>" };
    const r = highlightCodeBlocks(doc(rb));
    expect(r.children[0]).toBe(rb);
  });
  it("table", () => {
    const t: BlockNode = { type: "table", alignments: ["left"], children: [] };
    const r = highlightCodeBlocks(doc(t));
    expect(r.children[0]).toBe(t);
  });
});

// ─────────────────────────────────────────────────────────────────────
// Composability: decorator → highlighter preserves decoration fields
// ─────────────────────────────────────────────────────────────────────

describe("highlightCodeBlocks — composability with decorator", () => {
  it("decorator fields ride through (object spread preserves them)", () => {
    // Simulate a DecoratedCodeBlockNode by attaching arbitrary fields.
    // The type system says CodeBlockNode, but the runtime spread
    // copies every own enumerable property.
    const decorated = {
      type: "code_block" as const,
      language: "ts",
      value: "x\n",
      copyable: true,
      languageLabel: "TypeScript",
      filename: "src/auth.ts",
      lineNumbers: true,
    };
    const r = highlightCodeBlocks(doc(decorated));
    const b = r.children[0] as HighlightedCodeBlockNode & {
      copyable: boolean;
      languageLabel: string;
      filename: string;
      lineNumbers: boolean;
    };
    expect(b.copyable).toBe(true);
    expect(b.languageLabel).toBe("TypeScript");
    expect(b.filename).toBe("src/auth.ts");
    expect(b.lineNumbers).toBe(true);
    expect(b.highlighted).toEqual([{ type: "plain", value: "x\n" }]);
  });
});

// ─────────────────────────────────────────────────────────────────────
// Immutability + determinism
// ─────────────────────────────────────────────────────────────────────

describe("highlightCodeBlocks — immutability", () => {
  it("does not mutate input document", () => {
    const input = doc(codeBlock("ts", "x"), blockquote(codeBlock("py", "y")));
    const snapshot = JSON.stringify(input);
    highlightCodeBlocks(input);
    expect(JSON.stringify(input)).toBe(snapshot);
  });
  it("produces a NEW DocumentNode object", () => {
    const input = doc();
    const result = highlightCodeBlocks(input);
    expect(result).not.toBe(input);
  });
});

describe("highlightCodeBlocks — determinism", () => {
  it("same input → identical output", () => {
    const input = doc(
      codeBlock("ts", "a"),
      blockquote(codeBlock("py", "b")),
      codeBlock(null, "c"),
    );
    expect(JSON.stringify(highlightCodeBlocks(input))).toBe(
      JSON.stringify(highlightCodeBlocks(input)),
    );
  });
});

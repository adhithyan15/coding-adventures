# @coding-adventures/forme-doc-syntax-highlighter

A source-preserving lexical highlighter for Document AST code blocks. The core
accepts a narrow injected `HighlightTokenizer`; without one, every block remains
plain text. The optional repository adapter binds the committed JSON,
TypeScript 5.8, and Lattice grammar projections. It does not read grammar files
at runtime or infer modules from fence text.

```ts
import { highlightDetailed } from "@coding-adventures/forme-doc-syntax-highlighter";
import { createRepositoryTokenizer } from "@coding-adventures/forme-doc-syntax-highlighter/src/grammars.js";

const result = highlightDetailed('const name = "Ada";\n', "ts", {
  tokenizer: createRepositoryTokenizer(),
});
// result.reason === "highlighted"
// result.spans reconstruct the original string exactly.
```

Qualified hints are `json`, `ts`, `typescript`, `typescript5.8`, and `lattice`.
JSX/TSX, JavaScript, Go, Rust, Bash, and all other names remain unhighlighted.
Lexically rejected input also falls back to source-only output.

## Source and safety contract

Offsets are UTF-16 code units, matching JavaScript string slicing and the
repository `GrammarLexer`. Spans always slice the original source; decoded token
values are never emitted. The transform accepts bounded source, token, range,
and span counts, validates ordered non-overlapping ranges and rejects offsets
that split a UTF-16 surrogate pair. Failures return a stable reason without raw
exception details. The span vocabulary is a closed `CodeTokenType` union.

`Document AST` code nodes may carry optional `highlighted` metadata. The
`document-ast-to-html` serializer verifies exact source tiling, a bounded span
count, closed token types, nonempty values, and surrogate-safe boundaries before
emitting escaped `<span class="syntax-*">` elements. Any invalid annotation is
rendered as escaped plain source.

The core and adapter have no host capabilities. Adapters are injected explicitly;
`createRepositoryTokenizer()` is an application-boundary convenience for the
three first-party grammars. This is lexical presentation, not semantic parsing
or a claim of full language conformance.

The HTML serializer encodes carriage returns as character references so a
browser's `code.textContent` retains CRLF and lone CR line endings. This
textContent fidelity applies to valid Unicode scalar text; HTML parsing replaces
NUL and does not preserve lone surrogate code units. Clipboard behavior is not
part of this serializer contract.

# DOC01 — source-preserving grammar-backed highlighting

This incremental DOC00 implementation replaces the proposed TextMate dependency
with the repository's token grammars and GrammarLexer. It addresses #21010 and
composes with the Lattice web-theme path in FM04 §9.7. It does not introduce a
second language parser or claim full language conformance from token colouring.

## Composition and supported scope

The pure highlighter accepts an explicit, narrow tokenizer registry. No registry
means plain text, preserving existing callers. A separate first-party adapter
entry imports committed compiled projections of `json.tokens`,
`typescript/ts5.8.tokens` and `lattice.tokens` and injects GrammarLexer with
source metadata enabled. There is no runtime grammar-file read, import derived
from a fence name, host service, or third-party highlighting engine. Grammar
changes must regenerate their owning projections and rebuild consumers.

The initial registry recognises `json`, `ts`/`typescript`/`typescript5.8` and
`lattice`. JSX/TSX, JavaScript, Go, Rust, Bash and other hints remain plain until
their actual adapters are qualified. The former eleven-language inventory is
historical intent, not implemented support. Full parsers may later supply
semantic annotations; incomplete documentation snippets must not require a full
parse. Lexically incomplete or rejected input falls back to plain text.

## Source contract and limits

The registry returns token/trivia ranges in UTF-16 source offsets, with a closed
presentation classification. The first-party GrammarLexer enforces the token
ceiling, including EOF; injected tokenizers receive that ceiling as part of the
contract. The highlighter independently validates safe integer bounds,
ordering, non-overlap, range and emitted-span counts, fills unclassified gaps
with plain source, and slices the ORIGINAL string. Range boundaries may not
bisect a valid UTF-16 surrogate pair. Decoded token values must never become
displayed source. Concatenating spans must equal the original string exactly,
including CRLF, tabs, escapes, comments, Unicode and trailing trivia.

Default ceilings: 65,536 UTF-16 code units per block, 16,384 lexical tokens
(including EOF), and 32,768 ranges including trivia. Oversize, malformed ranges,
lexer failure or unsupported language returns escaped plain text through the
renderer and a stable result reason. Diagnostics contain no rejected source or
exception text. These bounds limit allocation; they do not establish a regex
CPU-time guarantee or replace scoped sandbox/hostile-input qualification.

Document AST owns the optional backend-neutral span/type contract below Forme.
The highlighter preserves existing block metadata and recognises both legacy
code blocks and TE04 fenced blocks, including nested lists and blockquotes.
HTML rendering accepts only the closed type set, nonempty string spans, a bounded
span count and exact source tiling without splitting surrogate pairs. Invalid or
throwing annotations fall back to escaped source. Annotation fields and array
lengths are snapshotted once before validation and serialization. Carriage returns
are emitted as character references so browser `code.textContent` retains CRLF and
lone CR. HTML parsing replaces NUL and does not preserve lone surrogate code
units; DOM text fidelity is claimed only for Unicode scalar source. Every value is
HTML escaped; class names come only from the closed set.
Neither language hints nor token types may inject HTML or CSS.

## Products consumer and Lattice styling

Products explicitly binds the first-party registry. Its code figures retain
their accessible labels and keyboard-focusable local scroll regions. Mermaid
fences still use MD05's diagram provider; highlighting never replaces that path.
Both the shared HTML renderer and Products use the same safe span serializer.

Token classes use the `syntax-` prefix. Their light/dark colours are authored in
`tokens.lattice`, compiled at build time, and retained by per-page CSS slicing
when the corresponding spans occur. Unsupported blocks contain no misleading
highlighting claim. No browser script, inline executable content or network
dependency is needed. The first slice does not migrate all of `products.css`.

## Verification and follow-up

Require real JSON/TS5.8/Lattice fixtures, aliases, comments, Unicode, CRLF,
decoded-string spellings, unfinished and hostile snippets, deterministic repeated
output, property-based reconstruction, and injected malformed tokenizer ranges.
Test HTML escaping, closed classes, invalid annotations and nested fence metadata.
Build Products, verify all links and reproducibility, check owning TypeScript
projects, and inspect highlighted output with JS disabled in both themes at
320/360/390/768/1280. Verify token rules survive CSS slicing and do not introduce
page overflow. Broader PF02 zoom/touch/keyboard and every-route qualification
remain #21037; learning-page migration using existing FM05 remains #21128.

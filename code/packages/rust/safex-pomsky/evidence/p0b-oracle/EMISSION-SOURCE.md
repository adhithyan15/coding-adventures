# Pinned Pomsky literal newline normalization

The official 0.12.0 GNU compiler observations exposed a distinction between decoded syntax values and compiled matching literals. The original 148-case fixture is immutable; its `expected_literal` records authored decoded values, not a correct model of newline-normalized matching semantics for CR-containing literals. No original response or hash was changed.

At upstream commit `7ae27085cf6e2e1ec016c7d5dd9cab10ee99cfe3`, `pomsky-lib/src/regex/mod.rs`, `Regex::codegen`, lines 351–368 normalizes each `Regex::Literal` at code generation. A CR emits LF, then consumes one more character. That following LF is discarded; a following non-LF character is emitted directly with `codegen_char_esc`. Therefore consecutive CRs are not equivalent to replacing every CR with LF: the second CR of a pair is emitted as CR. This observation concerns current pinned semantics, not an assessment of what upstream intended.

`pomsky-lib/src/exprs/mod.rs::Expr::compile` invokes optimize followed by codegen. Literal compilation clones content into `Regex::Literal`; the syntax Literal constructor and quoted-text decoder do not normalize newlines. The group compiler preserves individual parts, and its normal-group codegen calls each part's codegen separately. `pomsky-syntax/src/lexer/tokenize.rs::next_token`, lines 91–97 skips comments until LF, so a bare CR inside a comment does not terminate it. No global source-normalization step was found in the inspected stdin→Expr parse→syntax parse→literal compile→codegen call chain. The official four-case observations agree with these source boundaries.

| Exact source bytes expressed with escapes | Official Rust regex bytes expressed as text |
|---|---|
| `'a' #comment\r'b'` | `a` |
| `"a\r\nb"` | `a\nb` |
| `'a\r''\nb'` | `a\n\nb` |
| `"a\r\rb"` | `a\n\rb` |

The four source/stdout/stderr byte records and validated JSON responses are in `../supplementary-normalization/`; all exited 0 with schema `"1"`, no diagnostics and empty stderr. Its `observations.json` SHA256 is `d1793b046df3db041de628eddc643d5a13e37e163041a6113cfbab84dddbe24b`. No matcher ran during this follow-up. These are finite compile-only observations, not general conformance proof.

Newly acquired primary files are recorded in `manifest.json`, verified both against the previously pinned tree's Git blob/size and by retained SHA256. Existing syntax lexer/parser/helper and Literal files remain under the separate pinned frontend-profile source directory.

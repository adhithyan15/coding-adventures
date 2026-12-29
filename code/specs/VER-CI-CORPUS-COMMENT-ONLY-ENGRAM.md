# VER-CI-CORPUS-COMMENT-ONLY-ENGRAM: source-context corpus reader guard

## Base and observed defect

This P0 correction starts on `main@18abfcc024687aa875207b0b525dd43384796679`.
The consumer guard is
`code/scripts/tests/test_human_language_corpus_consumers.py@dbe772993ce1e8d7475e0eff96628eef66929fea`;
the gate registry is `code/specs/data/ci-gates.json@8e8d6a347ed9eac8977355107926d1159d792c82`.
`code/programs/typescript/engram-docs/src/components/Download.tsx@0361fd0149692e4e2ef1273c00bbc101d86ba367`
mentions `human-languages` once, inside a leading `//` comment about product
releases. It neither imports nor reads the corpus. The existing guard scans
raw lines and incorrectly calls this package a reader. This was reproduced
on the C++ cycle integration, its NN49 parent, and fresh main before this
fix; their failure logs are recorded in the corresponding receipt and P0
backlog row.

## Contract

Keep the `human-language-corpus` gate's package and path selection unchanged.
Keep `MENTION_ONLY` unchanged: a new whole-package exemption could hide a
future real read. In TypeScript and TSX source, classify a corpus token as
inert only when it occurs in a lexically proven comment. Preserve the
original source path and package mapping for every executable mention. A
path string in executable code is conservatively a reader because it can be
passed to a file API later; ambiguous syntax must remain a reader rather
than be discarded. This is a bounded lexical guard, not a TypeScript
compiler or data-flow proof. Other language suffixes retain the current
conservative raw-text rule. The `_fonts`, changelog, generated-directory,
and package-discovery exclusions stay unchanged.

The classifier must distinguish `//` and `/* ... */` comment delimiters from
slashes inside quoted strings and template text, and must not erase code
before an inline comment or after a closed block comment. Newlines remain
separate so the existing `_fonts` exclusion continues to apply to source
lines. If a construct cannot be safely classified, retain its corpus token
as a reader. Update guard diagnostics to describe source-context mentions
instead of claiming every raw mention is a runtime reader.

## Required controls and gates

An executed negative mutates the same engram file to keep or add a comment
containing the corpus token, including a quoted token in comment text, and
requires no new missing package. An executed positive mutates that file to
add an actual corpus import or read outside comments; the guard must find
`typescript/programs/engram-docs` as missing without adding it to the gate.
Add lexical controls for quoted `//` and `/* */` text, inline code before
comments, closed block comments followed by code, and executable string
path mentions. Use the same classifier in direct unit checks and the full
consumer scan; a fabricated skip of the real read must fail the same
acceptance predicate.

Run the exact corpus consumer suite on a complete checkout before and after,
the source-boundary suite, full relevant Python test/lint gates, compiled
global doc-shard and CI-S20 checks, and normal validated plans for a
comment-only candidate, real reader candidate, and registry self-change.
Verify that the reviewed fix also makes the corpus gate pass on a disposable
integration of the exact NN49/C++ warehouse stack, while preserving its
source blobs and honestly naming that as a simulation, not a merge.
Record exact tree, log and plan hashes in a bounded receipt. Check CI-S19
security, private/trigger/open-PR gates, and independent exact-tree review
before warehouse upload. A release PR, hosted CI, and general proof remain
pending; no second coordinator request is authorized while the Java edge
slot is occupied.

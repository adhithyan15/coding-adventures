# VER33a2 / ADL-030.2 — source-member values and raw origins

**Status:** Specification-only child of ADL-030. It fixes the source-member value and byte-origin
boundary needed by a later lane interpreter. It does not implement a parser, establish source
semantics, or authorize an A3-source claim.

**Parent:** [ADL-030.1](VER33a-adl-0301-package-identity-contract.md) defines artifact snapshot `A`,
canonical member paths, the eventual subject `S`, profiles, and the non-circular evidence boundary.
This shard refines how a checked lane consumes a source member of that already selected `A` and
how candidate syntax nodes refer to its exact bytes. [VER04a](VER04a-warrant-source-admission.md)
and [VER04b](VER04b-warrant-layout-capture.md) are related source-origin contracts; they do not
change the byte-preserving requirements here. PIF string terms, escapes, roles, and limits remain
governed by [VER32](VER32-proof-interchange-format.md) §§3.1, 4.1, 5.3, and 7.

## 1. Scope and sequence

The verifier receives `A` through ADL-030.1's independent artifact selector and receives the
required profile set from independently governed policy. For each profile, the reviewed lane
selection and checked package rules derive a provisional candidate set `C(A,profile)` of canonical
source-member paths. The producer does not nominate, add, or prune this set. Each candidate `p`
must resolve to exactly one regular-file member already present in `A`; candidate selection is not
itself a final source disposition. Path resolution never consults a checkout, current directory,
archive extraction tree, package cache, or a second acquisition.

The following value and origin checks precede source-term use. They do not select `A`, decide a
profile, prove that the source is grammatical, resolve exports, or establish noninterference.
The later checked parser and package rules must derive the complete final per-profile disposition
table and export map from the actual members. The final set of `parsed-source` paths must equal
`C(A,profile)` exactly; every candidate must be represented and checked, and no noncandidate may
become `parsed-source`. Every member in `A` must still receive exactly one final disposition. An
omitted candidate, extra source path, incomplete table, or selection that can only be determined
from an unverified term refuses before `S`. Only after these dispositions and exports are checked
may ADL-030.1 finalize `S`. No `S` value, digest, or report may feed back into selecting `A`, `p`, a
profile, or a source term.

This contract concerns source members only. A member classified as non-source data by ADL-030.1
remains arbitrary exact bytes and is governed by that contract; it is not forced through UTF-8 or
turned into a source string here.

## 2. One complete source-member value

For a selected `(A,p)`, let `raw` be the complete retained byte sequence of that exact member. The
checker strictly decodes `raw` as UTF-8 into one owned complete `sourceString`, then verifies
`UTF8(sourceString) == raw` byte-for-byte. The source term is the value of this complete string,
not a path handle, lazy reader, borrowed live file, hash, selected function body, source slice, or
concatenation of fragments. The checked lane consumes that value by value from the retained
snapshot. A later filesystem open, path fallback, substring substitution, producer-supplied
member list, or digest-only equality cannot supply or replace it.

UTF-8 errors, an unsupported encoding, or any failed round trip refuse the source member. Do not
replace invalid sequences, remove a BOM, normalize Unicode, rewrite LF/CRLF, normalize newlines,
strip comments, or reconstruct text from tokens. The exact raw bytes remain the member in `A`;
`sourceString` is only their lossless UTF-8 value. A future lane that requires another encoding or
normalizing parse view needs a separate reviewed contract with a checked raw-origin mapping; this
shard does not authorize one.

The PIF-side `estr` value is decoded by the existing canonical `lits` rules and compared as a
`String` value with the complete `sourceString`. Compare the decoded literal value, never the
escaped spelling or raw PIF record bytes. The canonical encoder must reproduce the same PIF value.
A language-level string literal found inside that source is a separate parsed value: decode its
source escapes only under reviewed lane semantics and compare the resulting `String` value, not its
source spelling or escaped PIF record bytes. Two source spellings may denote equal semantic
literal values while their complete source-member strings and origins remain distinct. This
introduces no new PIF role, feature, record form, or encoding. Existing `lits`/`String` role
bindings and file-class gates remain required; wire, record, display, binding-CTE, and report byte
budgets remain controlling. If one complete
escaped source-member record exceeds an existing bound, refuse it; do not split, chunk, truncate,
or hash-substitute the value to fit.

## 3. Raw origin references

A source-origin reference is the semantic tuple `Origin(A, p, start, end)`. This notation states
identity only; it does not prescribe a PIF declaration or a serialization schema. Any source
context or origin reference is checked against the exact retained `(A,p)` and is independent of
`S`; it is never resolved through `S`.

* `A` is the exact selected artifact identity from ADL-030.1; `p` is its canonical member path.
* `start` and `end` are checked, zero-based offsets into the raw member bytes, with half-open
  meaning `[start,end)`. They are byte offsets, not Unicode scalar, UTF-16, normalized-buffer,
  line/column, or token-value offsets.
* Checked arithmetic must establish `start <= end <= raw.len()` without overflow. Both ends must
  be UTF-8 scalar boundaries in `sourceString`. A range must name the same `(A,p)` value that
  supplied the complete string.
* Positive-width origins have `start < end`. The only permitted zero-width origin is the explicit
  end-of-file boundary `[raw.len(),raw.len())`; it owns no bytes and cannot stand in for a missing
  terminal, trivia, member, or source text. For an empty member this boundary is `[0,0)`.

A reference to identical bytes at another path is a different origin. An origin never changes the
member inventory or `A`, and a matching path or byte digest alone cannot establish that a parsed
term came from those bytes. The verifier checks every range against the retained `raw` member.

## 4. Whole-member leaf accounting

For each selected source member, the checked parser must return one ordered consumed yield over the
complete `sourceString`, followed by exactly one consumed EOF event at raw offset `raw.len()`. EOF
is required for empty and nonempty members; a prefix marker or parser stop before it is not EOF.
For a nonempty member, the yield's leaves are exactly its lane-grammar terminals and explicitly
classified grammar-trivia leaves. Each leaf carries a captured raw spelling that is byte-equal to
the exact retained slice `raw[start..end]`, not merely a length that happens to cover it. Each
leaf has positive width and `Origin(A,p,...)`. In increasing raw-byte order, these leaves are
pairwise disjoint and partition `[0, raw.len())` exactly once: the first starts at zero, each next
start equals the prior end, and the last ends at `raw.len()`. No byte is skipped, covered twice,
silently discarded, or attributed to another member. Only these leaves participate in the partition
rule; the EOF event is not a leaf.

A nested CST node, item, declaration, or other nonleaf has an origin in the same member derived
from the checked parser's ordered contiguous consumed yield and the exact grammar-owned
delimiters/trivia assigned to that production. Its interval is the exact raw interval of that
attributed yield, not an arbitrary containing range. It contains every child origin:
`parent.start <= child.start <= child.end <= parent.end`. Ancestor and descendant nodes may
legitimately have identical spans when their checked yields attribute the same interval. Unrelated
sibling items cannot copy one another's span or claim the same significant leaves; their intervals
follow parser-yield order and may have trivia gaps. Sibling spans are not required to partition the
file; the leaves do. The parser and lane contract must still explain the whole source through its
leaves and later whole-unit rules.

An empty source member has zero positive-width leaves and exactly one consumed EOF event at offset
zero. Whether an empty unit is grammatical is decided by its reviewed lane grammar; origin
validation cannot make an inadmissible unit valid. Zero-width origins at other positions,
including synthetic tokens that claim to represent skipped source, refuse.

These invariants prevent gaps, overlaps, mid-scalar positions, foreign-member references, and
out-of-range spans. They do not attest that an untrusted forest is the output of the reviewed
grammar, that trivia is harmless, or that an opaque item cannot affect an export. A later checked
interpreter must establish grammar acceptance, whole-unit meaning, profile disposition, and
noninterference. Raw origins are evidence links to bytes, not a grammar or opacity proof.

## 5. Required acceptance vectors

A future implementation's positive and negative corpus must include at least:

| Case | Required result |
|---|---|
| Tiny explicit test-classification for raw bytes `61 0d 0a c3 a9` (`a`, CRLF, `é`) | Complete source value is `a\r\né`; canonical PIF `estr` string token is `"a\u{d}\u{a}\u{e9}"` (literal backslashes). Test leaves `[0,1)`, `[1,3)`, `[3,5)` and one consumed EOF `[5,5)`. These are byte/encoding vectors only, not a lane-lexing claim. |
| Raw LF byte `0a` versus raw backslash-plus-`n` bytes `5c 6e` | Distinct complete source values and canonical PIF tokens `"\u{a}"` versus `"\\n"`; do not translate a raw newline into two source bytes or unescape source transport. |
| Composed UTF-8 `c3 a9` versus decomposed `65 cc 81` | Preserve and compare distinct code-point sequences; perform no Unicode normalization. |
| Equivalent decoded source-language literal values with a literal spelling and a backslash-escape spelling | Compare semantic `String` values only when reviewed lane semantics define that escape; retain their distinct complete source bytes and origins. |
| Identical member bytes under two distinct canonical paths in the same `A` | The two origin references remain distinct because `p` differs. |
| Invalid UTF-8, replacement decoding, unknown encoding, BOM stripping, newline rewriting, or failed encode/decode round trip | Refuse before source-term use. |
| Oversized escaped source record | Refuse at the existing bound; no chunking or truncation. |
| Suffix-only parse, unconsumed trailing bytes, missing leaf, duplicated/overlapping leaf, or reordered leaf | Refuse the whole member; no partial source result. |
| Origin with an overflowed/out-of-range endpoint, mid-scalar endpoint, different `(A,p)`, or zero width before EOF | Refuse the origin. |
| Empty source with a nonzero EOF, a fabricated positive leaf, or a grammar-disallowed empty unit | Refuse; zero leaves are accepted only with EOF at zero and grammar acceptance. |
| Stale `A`, path absent from `A`, or producer-chosen member inventory | Refuse; resolve only from the independently selected retained snapshot. |

Acceptance vectors check this value and origin contract at its integration boundary; a
suffix-parse case requires the integrated parser's EOF result but does not define its grammar.
The vectors do not establish grammar conformance, semantic equivalence, whole-package correctness,
A3-source evidence, or a release gate. A malformed or forged term forest must not be accepted as a
substitute for the reviewed parser/interpreter.

## 6. Boundaries and prerequisites

ADL-030.2 defines no grammar or source-term wire format, parser implementation, lane export schema,
profile-selection mechanism, source report, or new resource allowance. It creates no Claim, proof,
signature, certificate, authorization, or release workflow. It does not close ADL-030, ADL-031,
ADL-032, ADL-033, ADL-035, A3-source, or any WIR/evidence rung.

The VER33 §8.0 K1 gates remain: the `lits` feature and bound `String` roles must be admitted under
the existing PIF role/class policy. This shard makes no K2/`Init` decision. The ADL-031 shared
grammar interpreter, ADL-032 whole-unit/profile/export framework, PIF-009, KRN-016, and KRN-019
remain gates where applicable. ADL-030.1's independent artifact selector and complete member
inventory remain prerequisites. A later proof of source-value or origin consistency cannot waive
those gates, create source semantics, or turn an untrusted origin forest into a checked source
derivation.

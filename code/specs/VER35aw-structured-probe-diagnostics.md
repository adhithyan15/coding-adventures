# VER35aw — Structured compiler refusal data and injected-region binding

#21267 hardens VER35ao before qualification. Candidate source can influence
message/rendered text; substring markers in stderr do not identify an actual
compiler error or its origin. Implement the independent pure data receiver
first, then wire pinned JSON emission and source-region checks separately.

## Pinned observed format

Rust1.100 commit0ef1bc386059596dada8fb65b50425aab2ea637a's
rustc_errors/src/json.rs serializes top-level diagnostics with exactly
$message_type=diagnostic, message, code, level, spans, children and rendered.
code is null or {code,explanation}; code.code is the actual error/lint identity.
Children use the same diagnostic object without $message_type. Message,
rendered, labels, snippets, explanations and child/note codes never supply a
primary refusal identity. No rendered-text search or fallback parser.

Actual primary refusal codes are E0433 (std/missing module), unsafe_code
(forbid lint) and E0453 (local allowance). Override can also emit unsafe_code;
unused_unsafe warnings and uncoded terminal summaries are not refusals.
JsonEmitter uses original_relative_byte_pos for byte_start/end. Harmless
locked runs confirmed original UTF-8 byte offsets with a BOM/CRLF fixture;
do not normalize source or substitute character/line offsets.

## Bounded pure decoding

New ver35_rust_diagnostics has no host/CLI/provider/backend. decode_diagnostics
accepts exact immutable NDJSON bytes, <=512KiB total,1..128 nonempty lines,
exactly one terminal LF and no blank lines/CR separators. Per-line reuse
ver35_json preflight with depth16/100000 nodes; all JSON numeric values must
remain type-exact integers. Count <=256 total diagnostics including children,
<=512 spans, <=128 children per node and <=8 child levels. Malformed/non-UTF8,
duplicate fields, float/nonfinite/oversized numeric values and every unmodeled
top/child/span/code shape refuse with fixed text, never source/data echo.

Levels are error,warning,note,help,failure-note. Code strings use bounded
E[0-9]{4} or lowercase lint identifiers, <=128 bytes. Code explanations and
message/rendered fields are bounded strings/null as the pinned schema permits.
Top-level primary errors only can satisfy a code rule; a child code, note,
warning or matching string in any prose cannot satisfy it.

Spans have exactly the pinned fields: file_name,byte_start,byte_end,line_start,
line_end,column_start,column_end,is_primary,text,label,suggested_replacement,
suggestion_applicability,expansion. Validate exact scalar/container types and
bounded lengths/counts. Numeric coordinates are unsigned bounded integers;
byte_end>=byte_start. text rows have text/highlight_start/highlight_end.
Rendering fields remain data. Macro expansion metadata is bounded opaque data
with the pinned span/macro_decl_name/def_site_span shape; any span carrying
expansion is represented as expanded and cannot satisfy the direct probe rule.
Do not derive proof from expanded/call-site text or a nested expansion span.

Return frozen diagnostic/span records containing only relevant codes/levels,
file/byte/primary/expanded fields and an explicit uncoded-summary flag.
Preserve no raw source/message/rendered content in result descriptions. Data
objects are not authenticated compiler receipts or authorization tokens.

## Fixed code policy and source-region predicate

check_refusal_codes(payload, *, case) uses only four closed cases:

| Case | Required primary error | Allowed primary error codes |
| --- | --- | --- |
| ambient-std | E0433 | E0433 |
| missing-module | E0433 | E0433 |
| unsafe | unsafe_code | unsafe_code |
| allow-override | E0453 | E0453,unsafe_code |

Require an actual top-level error with the required code. Reject other primary
error codes. Uncoded errors are allowed only as spanless pinned abort summaries
(`aborting due to N previous error(s)` with optional warning count); they never
satisfy the required code. Warnings/notes/failure-notes remain non-proving data.
Statuses/stdout/artifacts belong to the caller's existing frame checks.

require_probe_refusal(payload, *, case, source, regions) additionally takes
exact immutable raw UTF-8 source <=8MiB+4096 and a trusted tuple of1..8
nonempty, ordered, disjoint integer byte ranges inside that source. The future
closed assembler computes these ranges from its actual fixed injected suffix,
never from candidate diagnostics. Require a top-level error with the required
code and a direct is_primary=True span whose exact filename is
/input/codec/src/lib.rs, whose nonempty original-byte range lies wholly within
one supplied injection range and the retained source. No child/nonprimary/
expanded/outside/other-file/line-number-only match. Code-only classification
without the region predicate is insufficient for construction evidence.

Return a frozen metadata-only probe-match description with case/code/range,
source/stderr identities and fixed producer_origin not-authenticated,
capability/eligibility not-evaluated. It establishes only the supplied
structured-probe predicate under compiler/context assumptions. Caller status,
immutable source/tool/image/policy/evidence and owner binding remain separate.

## Controls and scope

Use inert JSON fixtures for prose/child/note/warning/wrong-code/outside-span/
macro/filename/shape/type/UTF8/size/depth/count refusals; no executable evasion
payload. Exercise actual harmless compiler data and original-byte BOM/CRLF/
UTF8 semantics separately. Meaningful standard-library-only coverage, Ruff,
docs/registry/changelog/lessons and independent read-only review before push.

This slice does not change compiler flags, wire the no_std coordinator, fix
historical v1 records, qualify native coverage/effects, authenticate diagnostics
or authorize publication. The integration must select --error-format=json,
preserve status/no-stdout/no-artifact/positive/tool/cleanup rules, bind retained
fixed probe ranges and version strengthened evidence before using it. No
native/source/permission policy weakening. F13 unavailable; no registry/key/
enrollment/account action.

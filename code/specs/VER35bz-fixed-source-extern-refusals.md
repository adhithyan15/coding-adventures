# VER35bz — Closed SourceMap and extern structured refusal data

#21304: before instrumenting more producer branches, extend the structured
error premises to the two existing SourceMap and extern fixture families.
This first slice is pure data processing. Native modes, staging, production
execution and instrumentation follow separately; historical raw-text controls
and MIR's fixed-v1 predicate stay unchanged.

Add `ver35_fixture_refusal.require_fixture_type_error(payload, *, case)` with
exactly two permitted case names: `source-map-json-type-error` and
`extern-json-type-error`. The former owns the existing fixed root bytes
`mod source_module;\npub fn mismatch() -> u32 { "deliberate mismatch" }\n`
and module bytes `pub const VALUE: u32 = 7; // λ\r\n` encoded as UTF-8. Its
expected primary filename is /input/source-fixture.rs. The latter owns
`#![no_std]\nextern crate std as benign;\npub fn mismatch() -> u32 { "deliberate mismatch" }\n`
and expects /input/extern-fixture.rs. Keep these bytes independent of host
probe imports. Compute each quoted-literal region from its own fixed root;
MIR has different literal bytes and offsets and cannot supply either region.
No source, filename, expected code/span, backend or arbitrary policy override.

Reuse the bounded pinned JSON diagnostic decoder. Require exactly one
top-level E0308 error, at most one permitted abort summary, no other error
root, and exactly one primary span on E0308. That span must be unexpanded,
name the case's fixed file and lie nonempty wholly within its root literal
(including quotes). Secondary spans and warnings remain non-proving validated
data. Child/message/rendered/source text cannot supply a root or primary span.
Unknown/non-string cases refuse before decoding diagnostic data.

Return frozen case/span and root/support source identities using fixed roles,
plus stderr length/SHA-256, with explicit data-only, unauthenticated producer,
unestablished source binding and unevaluated capability/eligibility states.
Do not expose source text, diagnostic messages or caller input in refusals.
Constructing or satisfying this predicate is not an authenticated receipt.
Later assembly must stage these exact root/support bytes and independently
own source/ELF/tool/runtime/exit/output context and cleanup.

Tests must cover both fixed contexts and independently check their bytes and
literal offsets against the original fixtures; reject cross-case file/span
substitution, malformed JSON/types/budgets, missing/duplicate/wrong error
roots, misleading child/rendered/source content, multiple/absent/expanded/
wrong-file/wrong-region primaries and repeated abort summaries. Test immutable
metadata, refusal privacy, closed API and import/computation while host access
is denied. Preserve MIR's existing behavior and previous native commands.
Run full VER35, registry/loading, Ruff, coverage, docs/lessons/changelog checks
and independent read-only review of the exact head before a warehouse push.

No native source change, native execution, CLI, executor/store, coverage claim
upgrade, source closure, effect verdict, registry/key/account operation or
qualification. F13 stays unavailable. #21303 reconciliation and #21300 broader
coverage, #21161 source/origin binding and #21184 effects remain open.

# VER35bl — Bounded native producer coverage summary data

#21292 begins with an independent pure receiver before instrumented builds or
LLVM profile processing. Exact pinned LLVM23.1.5-rust-1.100.0-stable exporter
source at Rust's LLVM submodule0a5579eb649d3634a9c30ac873300cc2944fa070 emits
the following order for LCOV summary-only with branches not skipped:

    SF:/input/definition-driver.rs
    FNF:<functions found>
    FNH:<functions hit>
    BRF:<branches found>
    BRH:<branches hit>
    LF:<mapped source lines>
    LH:<source lines hit>
    end_of_record

The fixed path identifies the owned producer role, not arbitrary source input.
This avoids parsing floating percentages or mistaking rendered compiler text
for measurement. The later application must own exact source/tool/ELF/profile/
invocation admission and isolated LLVM processing. A fabricated summary can
match this structure and is never an authenticated coverage receipt.

## Pure exact-source line-only profile

Add ver35_native_coverage_summary.decode_native_coverage(payload, *, source).
No host adapter, path/profile/threshold override, file lookup or implicit
provider. Both inputs must be exact immutable bytes, not subclasses. Source
must be nonempty UTF8 <=64KiB without NUL; retain raw-byte identity without
BOM/CRLF normalization. Its physical line bound is raw LF count plus one when
the nonempty final line has no LF. Parsing Rust or validating source semantics
is outside this data receiver.

Payload <=1024bytes is exactly the eight records above and one trailing LF,
with no CR, extra files/records/fields/whitespace or reordered tags. The SF path
is fixed, never caller-derived. Numeric tokens are canonical unsigned decimal
0 or nonzero-leading digits, <=10digits and <=u32. Functions found is1..65536;
functions hit <=found. Mapped lines is1..source physical line count; hit lines
<=mapped. Zero hit counts are valid low-coverage data, not errors or passes.
Zero denominators refuse instead of inventing100%.

This first Rust instrumentation profile is deliberately line-only: BRF and BRH
must both be zero. Nonzero branch counts require a separately reviewed profile,
not silent reinterpretation. Zero does not establish branch coverage; branch
and region metrics remain unmeasured. The parser does not set a coverage gate
or deem any reported percentage sufficient.

Return a frozen result retaining original summary bytes, source byte length/
SHA256/physical line count and function/line counts. describe emits only
identities, integer reported basis points (hit*10000//found, rounded down),
counts and fixed limitations. Scope producer-source-only; profile
rust1.100-producer-line-only-v1; measurement_status data-only;
measurement_origin not-authenticated; instrumented_artifact_binding and
production_artifact_coverage not-established; dependency/compiler/library
coverage not-measured; branch/region coverage unmeasured; semantic completeness
not-established and capability/eligibility not-evaluated. Never expose source
bytes or accept an eligible/certified/waiver field through this interface.

## Controls and remaining producer work

Use inert complete/partial/zero-hit data, exact integer arithmetic, frozen
results, direct closed-input/fresh-diagnostic controls, original BOM/CRLF/Unicode identities,
non-terminated source bounds, both byte caps, exact types/UTF8/NUL checks,
wrong/extra/missing/reordered tags/files, leading zeros/signs/whitespace/
float/exponent/nonfinite/overflow counts, invalid totals and unsupported branch
claims. Meaningful coverage, full VER35/registry controls, Ruff/docs/lessons/
changelog and independent exact-head security review before push.

Native instrumentation/build/profile framing, admitted matching LLVM tools,
isolated parser/merge/export runs, actual measurements and measured missing
coverage follow separate committed specs. An instrumented ELF is a different
artifact; even equal finite packets and source hashes do not upgrade
production semantics, authenticated origin or qualification. Preserve all
existing native programs, frames and unknowns. F13 remains unavailable; no
executable evasion payload, registry, hardware-key/account/enrollment action
or package qualification. Parent #21158/#21161/#21184/#21286.

## Standalone main delivery

This pure receiver delivery is #22003 under #21292/#21158. Keep the broader
native-measurement parent open. Preflight the full production/test import
closure before copying: production is standard-library-only and the test
fixture is self-contained. Preserve reviewed production bytes and all fixed
source/report/type/count/refusal profiles. Current-main CI-S16/#21985 replaces
legacy cold-import/module/host replacement controls with direct closed-input
and fresh-diagnostic controls; no parser/backend/threshold or authority knobs.
Unit tests do not establish runtime denial of ambient host services.

LF/LH from the pinned LCOV summary sum over function groups, not unique file
lines. This legacy profile still caps LF by source physical lines as a narrow
admission restriction, not a universal LLVM invariant or completeness proof.
Preserve that limitation and the latest README clarification; use #21303 for
the separate VER35bu follow-up rather than a relative link to its currently
undelivered spec. No native measurement, production coverage receipt, source/
effect/origin certification or eligibility follows from fabricated matching data.

Validate and independently review the delivery against fresh main; scheduling
and dependency priority live in #21158. Preserve/return a borrowed warehouse
checkout after shelving. A dedicated main-delivery checkout belongs to its PR:
preserve the final published head remotely and clean only that owned checkout
after verified merge under AGENTS.md. No registry/key/account/F13 action.

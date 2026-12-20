# VER35da — Fixed two-source LLVM coverage data with distinct line units

#21357 follows #21355/#21331 under #21292/#21303/#21161/#21184/#21158.
Legacy single-file summary and both line profiles remain unchanged. Add pure
ver35_bundled_coverage_data.decode_bundled_summary/decode_bundled_lines, accepting
only original immutable report bytes, manifest bytes, exact source-member byte
dict and external expected_sha256. Re-admit the existing fixed source bundle
through ver35_producer_sources; never accept its caller-built DTO, host paths,
source discovery, native/profile/tool override or host service. Closed source
roles main.rs/statements.rs use exactly SF:/input/producer-src/<role> in that
order. Both roles must occur once, even if a caller invents valid empty-looking
data. Valid input bytes alone never establish actual native measurement.

Summary bytes <=2048, detailed bytes <=512KiB. Exact ASCII LCOV record layout:
SF,FNF,FNH,[DA rows for detailed only],BRF,BRH,LF,LH,end_of_record, LF terminator.
Exactly two records and no blank/extra/prefix/CRLF/alternate source spelling or
unsupported tag. Summary has no DA. Detailed has1..4096 DA per source, at most
8192 total; canonical positive line and unsigned execution count, line strictly
increasing and <=that source's physical lines, count<=uint64. Bound records
before constructing row objects. Sources and manifests use original separate
64KiB/16KiB/80KiB source-set limits. No cap expands a legacy receiver.

All summary counters canonical unsigned uint32; functions-found1..65536,
functions-hit<=found; line-found>=1,line-hit<=line-found; branch-found/hit exactly0.
LF/LH count function-group sums, not unique physical DA rows: LF is bounded by
functions-found * source physical lines (and uint32), never by physical lines
alone. Keep a positive independently authored overlapping function-group
fixture with LF exceeding physical lines. Do not assert any equality/inequality
between these summary totals and unique DA coverage beyond their independent
bounds. Neither self-reported metric proves mapping enumeration/completeness.

Frozen per-source and bundle data retain exact report, normalized summary
bytes, re-admitted source-bundle identity, source bytes/IDs/counts and immutable
DA tuples. Descriptions retain the two metrics under separate named fields:
reported_function_group_line_coverage and (detailed only) unique_file_lines.
Aggregate raw counts across the two closed roles before computing integer
basis points; do not average per-role percentages. Use nonzero denominators.
Detailed normalization removes only DA rows; a later owner must compare those
exact summary bytes with its separate isolated summary export. No claimed
source mapping or zero-hit/omitted physical line interpretation follows.

All descriptions are data-only with reported counts, no threshold/grade/pass,
measurement_origin not-authenticated, native_measurement not-established,
mapping_completeness/summary_reconciliation/source_native_binding not-
established, production_artifact_coverage not-established, compiler/SDK/branch/
region coverage not-measured, semantic/effect/origin/capability/eligibility
unknown or not-evaluated. Fixed errors never echo source/report/digest/path.

Tests independently author positive two-source/overlap/count fixtures, verify
exact normalization, frozen retention and aggregate ratios (unequal sizes),
source-set re-admission before parsing, exact roles/cardinality/order, types,
canonical counters/uint32/uint64/physical/sum/function/byte/row limits, duplicate/
future/unsupported fields, source replacement/traversal/encoding/manifest pin,
old profiles unchanged and no host services. Exercise real limits and boundary
acceptance, not only reduced constants. High meaningful coverage/full VER35/
Ruff/registry/full DocShards/lessons and exact-head review before warehouse push.
Native isolated merge/export/source/ELF/tool/profile binding follows separately;
#21303 independent mapping reconstruction and every SDK/effect/consumer-context
closure remain blockers. No package execution, registry/key/account/F13 action.

## Standalone local dependency composition

For #21357, first compose reviewed source-bundle #21986 with summary #22003
and line-data #22004 shelves. Production imports source-bundle/summary; tests
also import the source fixture helper and both old line profiles. Preflight
the entire transitive import closure before copying. Preserve all reviewed
production bytes, fixed source roles/bounds and separately counted metrics.
Current CI-S16/#21985 replaces the remaining source-order spy and host-function
replacement with direct fixed refusals and immutable byte retention. A test
with invalid source admission plus an invalid report must identify the source
refusal first; do not add a record/parser/backend/limit hook. Runtime ambient
service denial remains a separate obligation.

This composition is validated locally, not claimed already available on main.
Publish only after all production/test prerequisites actually merge, fresh
main integration, affected checks and exact-head review. Existing queued PRs
remain first; #21993 has first publication priority when a slot frees. Preserve
and return the borrowed warehouse checkout after shelving. No native exporter,
SDK/production/source/effect/origin certificate, registry/key/account/F13 or
release qualification follows from self-reported matching data.

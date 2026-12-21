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

## Standalone main delivery and preserved local provenance

Work item #21357 under #21158. The original reviewed local shelf is
 e41c98b7b544534d7dfd30f1382ca085d2eff942, based on prerequisite composition
385891a8fb4ba3a5744c8309d624962833853df1, with spec-first
8e23fd558884a6bb384cc75a8f8a292feae478d2. That historical local validation is
not a current-main delivery result.

Current owned delivery starts at actual main
c530b635a74c720c42b87e8b59c8717af0e08f41. Source bundle #21986, summary
#22016 and distinct line profiles #22044 have actually merged. Preflight has
verified canonical Git blob/mode equality to the reviewed shelf for the entire
five-file production/test import closure: ver35_producer_sources.py,
test_ver35_producer_sources.py, ver35_native_coverage_summary.py,
ver35_native_coverage_lines.py and ver35_json.py. Both prior legacy line
profiles remain unchanged. All six delivered paths are new on this main base.

Commit this refreshed specification before tests or code. Copy only the six
owned paths; preserve all five non-spec production/test/registry/README/root
changelog blobs and modes exactly from the reviewed shelf. The only content
refresh is this dependency/delivery section. Do not import older prerequisite
docs over main, change any source/member/report bound or add an allowance.
The original test already replaced source-order and host-function spies with
independent original-byte refusal and retention controls. An invalid source
plus invalid report identifies source admission first without a parser/backend/
limit hook; this is not cold-import/ambient-host/kernel isolation evidence.

Run fresh meaningful focused coverage of the new receiver and all seven
fixed tests, full related pure-data VER35 modules (exclude native candidate,
artifact-entry and release-floor), CI registry/runner contracts, structural
admission of all current entries and ONLY this new seven-test command. Scan
both owned Python files with zero policy findings/unreadable/oversized paths;
Ruff/docs/lessons/whitespace and exact five-blob/dependency/current-main proofs
must pass. Valid report bytes remain self-reported DATA, not actual native
measurement, independent mapping enumeration or release authority.

Fresh-main integration and independent exact-final-head review precede normal
push, PR creation/attachment and protected squash auto-merge. Babysit expected
head, verify actual merge twice plus both native GitHub Actions gates, normally
archive/fetch/prove final delivery and original shelf reachability before
removing ONLY the clean owned delivery checkout. Preserve the user/shared/
borrowed physical checkouts. At most two own main deliveries queued; active
failures/conflicts/actual merges retain priority. The two reader-policy batches
#22048/#22054 already actually merged before this delivery was picked.

No native exporter/candidate/compiler/SDK/container or retained private actual
evidence execution. No source/tool/effect/origin certificate, registry/key/
account/enrollment/signing/F13 or package qualification operation. #21303
independent mapping and all source/effect/consumer-context closure stay open.

# VER35ev — Original archive controls without imported-state patches

Test-only #22109 under #21985/#21158. Baseline
75213cceda1f287542f755fdf5bfeb6a4ef7c2d5. Commit this specification before
editing tests/allowances. Actual #22104/#22107 failures/conflicts/merges and
main delivery slots interrupt this local work. No package qualification.

## 1. Preserve production and actual inspection semantics

Keep every production blob/mode, all fixed archive limits, imports, public APIs,
profile/refusal behavior, pinned regular input admission and cleanup unchanged.
`release_gate.inspect_artifact` still owns the real descriptor, original gzip
and tar parsing, CRC/termination and same-open identity; no new parser/backend/
provider or runtime hook is introduced for these tests. No source/native SDK,
compiler/container/candidate execution, extraction or private actual evidence.

At this baseline `test_release_artifact_inspection.py` has seven PY2 patch
sites. Remove precisely the Path.read_bytes spy and three sites from
`test_every_resource_budget_has_a_small_refusal_control`. Preserve all other
assertions/helpers/methods byte-for-byte. The first identity test still reads
original harmless fixture bytes and verifies exact members/compressed hash/
length plus the existing convenience API. It no longer claims a spy proves
that no path was reopened or that a host boundary is isolated.

Replace the old lowered-limit method with a separately registered direct-fixture
suite in `test_release_archive_budgets.py`; do not inherit/run old patched host methods
through that class. Compose owned memory readers/standard-library archive
builders and temporary harmless `.crate` files. No module/function/class/global/
limit/env/stream replacement. Fixed native limits stay unmodified.

## 2. Literal, independent budget controls

Pin real current limits in test data, not configurable production policy:
compressed64MiB, expanded128MiB, member8MiB, payload64MiB, headers20000,
PAX64KiB, path1024UTF-8 bytes/depth32, path-index40000nodes/16MiB metadata,
read operations100000. A positive original archive must precede targeted cases.

Exercise direct complete original archives for member8MiB and plus1; aggregate
payload64MiB and plus1 with every individual member within8MiB; 20000 headers
and plus1, including metadata headers counting; expanded128MiB zero padding
and plus1, streamed in owned builder chunks; PAX oversized header before body
allocation and a size-at-cap body that reaches the stricter schema refusal;
valid path depth32 and33, original UTF-8 path1024bytes and beyond, actual index
node population40000/40001. Metadata growth must reach its real16MiB cap in a
complete otherwise-supported path/header population; distinguish bracketing
that exact fixed ceiling from a claim of a maximum-schema positive fixture.

Test compressed size using an owned sparse oversized file refused before gzip
parsing; the same-file wrapper still gets positive real gzip archives in other
cases. Do not falsely claim an arbitrary 64MiB invalid stream is valid at cap.
Use the existing `_ArtifactBudget` with owned recording readers for downstream
allocation/read-operation boundaries at literal real caps, 100000 actual calls
and the100001st refusal before provider work. Smaller explicit private helper
instance limits already permitted by that helper are not global-limit patches;
do not confuse helper acceptance with a whole valid archive at every limit.

Target refusal messages/stages so another malformed header/empty archive/
checksum/path collision cannot stand in for the intended budget. Tight limits
and canonical schema interact: explain impossible simultaneous maxima rather
than altering production limits or counting a stricter earlier refusal as the
intended guard. Build large zero-padding compressed fixtures in bounded chunks;
no huge lists, executable payloads, host services other than explicit owned
fixture staging, or repeated expensive broad native suites.

## 3. Exact policy shrink and honest verification scope

Use the real scoped scanner to establish the original file PY2 count7->3 and
new test source0. Shrink only its existing allowance row count; preserve every
other row/category cap/enforcement setting. Preserve remaining three host
facility/fdopen/fstat fault controls exactly; their migration requires future
owned seams. No global policy-clean or runtime-isolation claim.

Run new direct controls and all patch-free methods of the existing archive
suite; do not execute unchanged imported-state host patches in the local pure
lane. Report that explicit scope. Preserve all existing positive/path/type/PAX/
framing/CRC/padding tests and validate the changed identity method. Scoped
coverage reports the unchanged archive parser's exercised lines/branches, not
whole-release-gate qualification. Run relevant policy-contract tests, exact
allowance-shrink/source-provenance, registry structure/new fixture check, Ruff,
docs/lessons/shards/whitespace, and independent exact-head security review.
The new suite explicitly stages owned temporary files and is therefore a local
fixture lane, separate from the pure core VER35 discovery glob. Runtime parser
behavior is unchanged; tests here are meaningful boundary
regressions, not an implemented isolation or capability certification layer.

Spec -> direct fixture tests/precise allowance shrink -> changelog/README ->
reviewed verified warehouse bundle. GitHub Issues track future host seam work
and delivery priorities. No SDK/native/private-artifact/key/registry/enrollment/
F13/consumer/owner-flow activation or release qualification.

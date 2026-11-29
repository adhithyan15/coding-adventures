# Native assurance scope

`fuzz_coverage.ml` is test-only. It invokes the exported HTTP request parser,
HTTP response decoder, and HTML parser directly in an instrumented OCaml
process. It filters the live `Bisect_common.coverage` table to the single
instrumented source module `coding_adventures_historical_web.ml`, snapshots
points and counters by value, and feeds admitted coverage mutations into later
bounded mutation rounds. The request, response, and HTML targets each run 2,750
mutations against the actual parser; every request mutation is checked both raw
and as a separately generated LF or CRLF frame against a byte-level oracle.
The response target checks its independent ASCII and original-offset oracle.
Every HTML result is checked against an independent UTF-8 validity/offset model,
and successful documents are checked for valid links, unique attribute
partitions, and full arena ownership.

The harness requires coverage novelty, stable copied snapshots, and a repeated
input negative control that must not claim new coverage. It uses no runtime
test hooks, extra production exports, or alternate parser implementation. The
regular test suite parses a strict JSON corpus embedded in
`test/fixture_data.ml`; no fixture I/O occurs in the test process. Each BUILD
front end compares that checked-in byte mirror to the canonical vector before
the tests run. The suite also checks every short wire case, all Unicode scalar
encodings, invalid UTF-8 offsets, deep/wide arena invariants, and a 900-case
run through the real VER05q runner.

Both `BUILD` front ends remove prior exports, run the regular tests and the
mutation harness under Bisect, and enforce at least 95% coverage for the native
parser module from the resulting active exports. `test_coverage_gate.py` also
uses a synthetic 94.99% report to prove that the under-floor path fails.

Receipt from the Linux build on the assurance branch: 439/452 native PPX points
covered (97.12%). The three Alcotest mutation campaigns each completed 2,750
mutations; the measured novel inputs / points were request 4/7, response 2/4,
and HTML 35/318. The deliberately stale fixture-mirror control was rejected.

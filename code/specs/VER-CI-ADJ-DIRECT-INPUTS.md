# ADJ contract CI input selection

Issue: [#24354](https://github.com/adhithyan15/coding-adventures/issues/24354).

## Source and failure

On `main@30d5d81c0afacc8d124755f5527235c928d5cc1e`,
`code/specs/data/ci-gates.json` is blob
`8e8d6a347ed9eac8977355107926d1159d792c82`. The
`contracts-adj-stdlib` gate has an explicit list of ADJ package and data
inputs, four direct ADJ Python test paths, and the additional direct path
`code/scripts/tests/**`. That last path selects this costly contract job when
an unrelated test, such as `test_ts_file_consumer_guard.py`, changes. The gate
does not run that unrelated test. The selected workflow step runs the four
`test_adj_stdlib_*.py` modules and the listed ADJ report, manifest,
contiguity and provenance scripts. The broad path is a false positive, not a
dependency of the ADJ contract.

## Contract

Remove only `code/scripts/tests/**` from the ADJ gate's direct `paths` list.
Keep the four specific ADJ test paths, every other direct path, all four
package clauses, gate scope, workflow step, registry validation and existing
force/fallback behavior unchanged. Do not suppress a legitimate affected
package or direct ADJ input. Do not change optional build-tool conformance
selectors as part of this fix.

## Verification

1. A unit test checks that the four ADJ test paths and all existing non-test
   ADJ inputs still select the gate, while an unrelated `code/scripts/tests/`
   path does not. It also checks package-clause selection, registry self-change
   fail-open selection, and force/fallback behavior through the same evaluator.
2. Normal validated full-tree plans use explicit diff bases and a clean exact
   source tree. An unrelated #24083 guard test is the negative; a direct ADJ
   test, a direct ADJ data/script input and an ADJ package dependency are
   positives. A registry self-change and force/all mode are separate positive
   controls. Record all 33 special flags, including optional build-tool ports.
3. Run the full Go build-tool tests, registry/BUILD validation, global document
   shard, repository boundary and corpus checks. Record exact log and plan
   hashes in a bounded receipt. Independent review checks the staged tree and
   remote commit/blob/trailer identity before release queueing.

The selector is a finite set of exact paths, prefixes and package clauses;
the focused controls are executable checks of these cases. A SAT encoding
would duplicate this small predicate and would not prove the full repository
dependency graph correct. No broad CI load or hardware claim follows from
the checks.

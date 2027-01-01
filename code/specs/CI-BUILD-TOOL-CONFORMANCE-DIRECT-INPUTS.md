# Build-tool conformance job selects direct inputs

Issue: #24435. Source baseline: `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
The CI gate registry is `8e8d6a347ed9eac8977355107926d1159d792c82`,
the workflow is `89d201535204f788bac70dba3d4a2f4b69f24881`,
and the existing selector test is `03d732011f5205e1bb95e88fb4d547e102c47d3e`.

The `contracts-build-tool-conformance` workflow step executes the shared
Python schema, corpus, boundary, and execution-contract checks. Its current
package clause includes `ocaml/programs/build-tool`. OCaml graph edits reach
that package through a legitimate dependency, although the shared Python
checks do not read graph source. The Go build tool remains the repository's
build implementation; this change does not remove the optional OCaml port's
own package build.

## Selection contract

Remove the shared contract gate's affected-package clause. Select it on
changed paths under the Go and OCaml build-tool source trees, and on the
shared fixture, schema, and specification paths. Cover every Python module
imported by the workflow's invoked conformance suite: the entry and
execution scripts, authority, backend loader, capability broker, Linux OCI,
and source-boundary sync. Cover the invoked conformance test modules and the
boundary-sync test. Source-derived inventory controls must detect a newly
invoked module/test that the selector does not cover. A removed or renamed
path is a changed path under the same rule. The registry self-change,
workflow self-change, unknown diff, and explicit force policies remain
fail-open through the Go evaluator. Do not change any optional Java, Kotlin,
or Dart port selector.

The graph-only negative includes an affected OCaml build-tool package and an
OCaml graph changed path; it must leave this shared gate off. Direct Go and
OCaml build-tool source changes, each shared path class including the
previously uncovered boundary and imported modules, registry and workflow
changes, and force must turn it on. A near-path that merely
resembles a build-tool root must remain off. The workflow command remains
byte-exact, including its Linux-only boundary checks.

## Verification and limits

Use the real Go gate evaluator and a validated normal Go plan for the graph
negative and direct-input positives; use small model fixtures only as
additional controls. Confirm the true OCaml package BUILD remains selected
on a graph edit while the shared Python step is off. Check independent
optional-port gate outcomes. Direct Go builder-source changes intentionally
select every job through the existing gating-machinery fail-open rule; the
optional-port negative applies to graph-only and direct OCaml inputs, not to
that safety exception. Run the workflow's Python contract modules,
Go selector tests and coverage, source boundary and conformance corpus
validators, CI-S20 and doc-shard checks, and the relevant build-tool BUILD
gate where possible. Record exact source trees, package counts, selected
versus executed jobs, and unavailable platform gates. A local planner result
is scheduling evidence, not a hosted CI pass or graph correctness proof.

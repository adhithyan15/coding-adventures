# CI-S21: Select Unicode 17 conformance from its inputs

Issue: #24511. Baseline: `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.

Six CI jobs run `generate_tracked_artifact_unicode17.py --check` followed by
one runtime self-check each: Elixir, Lua, Perl, Haskell, Swift and Dart.
The generator checks **all** emitted language tables and Unicode license
copies before choosing the runtime self-check. Consequently, a change to
any emitted table or license copy selects all six jobs. The shared generator,
its common generated Python module, vector-check helper and license fixture
also select all six. Lua's setup script and its test select the Lua job.
Ordinary build-tool source and package dependencies are not inputs to these
six commands. In particular, Graph -> directed-graph -> Haskell build-tool
is a genuine BUILD dependency chain, but a Graph-only change does not select
Unicode conformance.

Use literal repository paths in the six gate entries, with no build-tool
package clause. Keep the Go planner's normal package closure unchanged. The
registry, workflow, unavailable diff/impact and force controls retain the
existing fail-open selection of every gate. A change to a generated table or
license path must trigger even if that file was deleted or renamed.

## Verification contract

Use the production Go gate evaluator and emitted build plan, not a copy of the
matching algorithm. Model the genuine three-package Haskell closure and
verify a Graph-only edit keeps the Haskell build-tool in the BUILD plan while
selecting no Unicode job. Enumerate all eleven generated table targets and
eleven license copies from the source-pinned generator inventory; exercise
each literal path against all six jobs because `--check` reads every output.
Exercise the generator, common Python module, vector-check helper, license
fixture, and Lua setup inputs. Exercise an
unrelated Haskell build-tool source negative, a near-path negative, and the
force, missing-input, registry and workflow broad-selection controls. Verify
the six `ci.yml` commands still match the inputs claimed here. Run Go package
tests and the normal repository plan, then source-boundary, corpus, doc-shard
and CI-S20 checks as selected. Record exact results, costs and limits before
queueing; local checks do not prove hosted CI behavior.

## Executed evidence

On `main@c1929fc4d83ce06c3659d2fad00028ac75413497`, the old registry's
package clauses made the new graph-only and exact-input controls fail as
expected. The corrected registry contains 22 source-derived generated
table/license output paths plus three shared inputs in each gate; the Lua
gate alone adds its two setup paths. The Go tests compare each of the 22
generator constants with every gate's exact literal path set, assert all
six jobs for each output, and reject unrelated package closure and near-path
matches. A normal emitted-plan fixture preserves the three-package Graph ->
directed-graph -> Haskell build-tool BUILD closure with zero Unicode jobs;
six runtime table paths and shared generator/license paths select all six
jobs, including when the named file does not exist in the fixture checkout.
Force, unavailable impact/diff, registry and workflow changes select all
gates. The workflow source check pins all six `--check` commands and their
runtime arguments. These are bounded finite controls over the current
generator inventory and fixture graph, not proof for future inputs.

With Go 1.26.1 and an official task-local PowerShell Core 7.5.4 archive
(SHA-256 `1fd7983fe56ca9e6233f126925edb24bf6b6b33e356b69996d925c4db94e2fef`),
the exact unskipped `go test ./...` passed all 21 build-tool Go packages,
including the PowerShell source-registry round-trip. `go vet ./...` passed;
`internal/cigates` measured 92.0% statement coverage. Go build and CLI help
passed. The full doc-shard suite passed 1,047/1,047; compiled `doc-shard-cli
--check` passed. CI-S20 found no new violations (692 shard directories, 55
baselined repeated ranks and 5,745 baselined monoliths), and its 44 policy
tests passed. Source-input boundary sync passed, and corpus validation passed
210 cases across 328 files. The new lesson appears in `lessons.py index`.

The normal full-tree Go plan at the selector feature source discovered 6,547
packages, marked 16 affected and set `force=false`; SHA-256 of the emitted
plan is `7bb289d38914018bda2be55b6814981dc473f130e40dcf7b44d0dbdb83cd0288`.
It selected all 33 CI jobs because `ci-gates.json` itself changed, invoking
the existing fail-open self-change rule. Those 33 hosted jobs were **not run
locally**, and the local Go/doc checks do not stand in for them. This is a
one-time gate-registry safety cost; the graph-only fixture is the evidence
for future narrow selection. A local Linux check does not establish native
Windows behavior. Independent final review, remote verification, CI-S19
preflight and the release queue remain pending.

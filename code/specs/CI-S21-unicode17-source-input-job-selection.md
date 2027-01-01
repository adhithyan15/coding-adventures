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

---
category: CI & GitHub Actions
---

# A package closure can select unrelated CI jobs when a gate lists every port

Haskell Graph changes legitimately reach the Haskell build tool through
`directed-graph`. Six Unicode 17 CI gates each listed **every** build-tool
port as a package trigger. The normal Go planner therefore selected all six
Unicode conformance jobs for a Graph-only fix, even though those jobs read
generated tables, their generator and license data, not Graph source. The
local Graph test pass could not validate the six selected jobs. The same
pattern can consume scarce CI time without improving verification.

The fix is to match each job to the files its command actually reads. The
Unicode generator's `--check` reads all generated language tables and
license copies before the per-runtime check, so all six jobs select on any
of those outputs or shared inputs. Lua setup remains Lua-specific. The real
Graph-to-build-tool BUILD dependency stays in the package plan.

Before **every warehouse push**, run the normal Go build tool with
`-diff-base origin/main -emit-plan <scratch>/plan.json` on the exact branch.
Inspect both `affected_packages` and every `true` entry in `ci_jobs` against
the commands in `.github/workflows/ci.yml`. Log unexpected fanout as an Issue
and add a positive direct-input and negative unrelated-change planner test
before queueing. If a selected job was not run locally, record that limit;
package tests do not stand in for unrelated job checks. Re-run the plan after
merging main because the selected closure may change.

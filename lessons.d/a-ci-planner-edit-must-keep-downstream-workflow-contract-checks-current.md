---
category: CI & GitHub Actions
---

# A CI planner edit must keep downstream workflow contract checks current

The adaptive PR-shard change expanded the `Plan build matrix` block in
`.github/workflows/ci.yml`. The metadata job's OCAML03 contract intentionally
pins the exact planner block, so it failed closed on a new digest before later
workflow-contract tests could run. The same workflow edit changed the
incremental build arguments to Bash arrays; one serialization regression test
still tried to inject its `-jobs 1` case at the removed `PLAN_FLAG=""` line.

Keep exact workflow digests as fail-closed review boundaries. After reviewing a
legitimate planner change, update the expected digest to the reviewed block;
keep all semantic fragments and separate setup/bootstrap checks. Keep negative
workflow mutations attached to the current command site and make sure the
injected value reaches the validator's input.

Before treating the first failed metadata command as the whole workflow result,
list every later static consumer of the edited workflow and run those contracts
after the focused repair. The metadata step runs tests sequentially, so an early
failure prevents later independent workflow contracts from producing results.

# Split large incremental Windows PR builds into bounded shards

PR #21934 changed the shared Rust lexer, parser and grammar-tools crates. Its
single `build (windows-2025)` job built 879 affected packages and was cancelled
at GitHub's 6-hour job limit, about 99% done, while the Linux leg finished as
two adaptive PR shards. `-adaptive-pr-sharding` now plans the Windows leg too.

- `plan.ComputeAdaptiveWindowsPRShards` runs the existing adaptive policy
  (same measured-weight sharder, 2-then-3 candidates, 64-package and
  1,800-second floors, 80% largest-shard and 130% duplicate-work caps) on the
  Windows platform state. Linux and Windows share
  `computeAdaptivePlatformPRShards`; the Linux decision is unchanged.
- Windows weights are the Linux-measured durations times
  `windowsPRWeightFactor` (1.3), the summed Windows/Linux ratio of two daily
  cross-OS full builds (runs 50723490048 and 50575704781: 1.260 and 1.263).
  Uniform scaling leaves every placement unchanged and moves only the absolute
  floor and the recorded `estimated_cost`.
- New optional plan fields `windows_pr_sharding_selected` and
  `windows_pr_shards`, validated by `plan.ValidateWindowsPRShardPlan` against
  `platform_overrides.windows`. The emitter publishes `windows_pr_sharded`
  beside `pr_sharded`.
- `-pr-shard-worker` now runs on Windows from `windows_pr_shards`, strictly:
  a plan that did not split Windows, a forced plan, a malformed partition or a
  missing index is an error. macOS still rejects the flag. Linux workers read
  `pr_shards` exactly as before.
- No new uses of `fmt`: the Linux and Windows legs share one planning loop
  and one reader, so the fmt ratchet baseline is unchanged.

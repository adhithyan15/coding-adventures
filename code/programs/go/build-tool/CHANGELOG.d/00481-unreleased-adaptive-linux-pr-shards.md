Incremental pull requests may use up to three prerequisite-closed Linux build
shards when measured weights prove a material wall-time estimate improvement
within a bounded duplicate-work budget. Small and uncertain plans keep the
existing single Linux worker; Mac and Windows coverage remains unsharded.

- Fix the native C and C++ Windows matrix test fixtures to carry their shared
  plan runner alongside the borrowed plan helper, preserving the existing
  closure and fail-closed assertions.
- Keep the unsharded Windows PR matrix's explicit `pr_shard: false` marker in
  the Elixir Windows metadata contract; fail if the marker or runner drifts.

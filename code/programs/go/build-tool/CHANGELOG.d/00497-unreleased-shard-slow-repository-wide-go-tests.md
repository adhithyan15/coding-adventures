## Unreleased — Shard slow repository-wide Go tests

- Split the `go/programs/build-tool` recipe into two test shards. The eight
  repository-wide tests (DSP bootstrap, game-clock/fixed-point CLI fallback
  and plan emit/replay, repository proof-tool closure, persisted
  TypeScript-closure, fixed-point verifier inputs) need ~17m on
  windows-2025, so they run in their own `go test` binary with a 25m
  budget; everything else keeps 15m. The `-skip` list is identical to the
  `-run` list, so each test runs exactly once, and double quotes keep the
  alternation intact under both `sh -c` and `cmd /C`.

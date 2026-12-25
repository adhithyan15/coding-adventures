## Unreleased - Network host-port targets and generated witness collisions

- The Rust manifest loader accepts ASCII `:` in `net` targets for host:port patterns; other categories still reject it. This is lexical validation only and does not parse or enforce endpoints.
- Generated witness names stay unchanged for legacy-only collisions. When a newly admitted colon-bearing network target collides with another witness name, the generator adds a deterministic UpperCamelCase `FromNetTargetN` suffix and checks it against names already in the module.


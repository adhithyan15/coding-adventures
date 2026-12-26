### Changed — Register five Rust changelogs for sharding

Split the changelogs of the `aarch64-backend`, `gc-core`, `iir-to-llvm`,
`x86-simulator` and `x86_64-backend` Rust crates into `CHANGELOG.d/`, one shard
per release section (#22958). The `jit-core` changelog is already registered on
main (#23349).

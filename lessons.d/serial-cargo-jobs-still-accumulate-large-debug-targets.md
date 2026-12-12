---
category: Rust
---

# Serial Cargo jobs still accumulate large debug targets

A changed-closure build was run with one package job, but its Rust prerequisite
build still used default debug symbols and incremental compilation. The serial
jobs avoided concurrent peaks; they did not bound the cumulative target tree.
After several prerequisite crates, debug artifacts filled the available disk,
causing unrelated Go temporary-directory creation and Rust linking to fail.

For a large native build gate, set `CARGO_PROFILE_DEV_DEBUG=0`,
`CARGO_PROFILE_TEST_DEBUG=0`, and `CARGO_INCREMENTAL=0` before starting. Check
free space while it runs, and stop before it approaches exhaustion. Job count
alone is not a disk budget.

---
category: Rust
---

# rustfmt --check on a copy of one file outside its crate reports nothing when modules fail to resolve, so check formatting inside the crate before running cargo fmt

To learn whether `html-parser` was rustfmt-clean before a change, the old
`lib.rs` was copied out with `git show HEAD:` and checked alone. rustfmt could
not resolve its `mod` lines and printed no diff, which read as "clean". It was
not: `cargo fmt` then rewrote about 5,000 unrelated lines.

Check in place (`git stash` or a scratch worktree, then `cargo fmt -p <crate>
--check`) and read the exit status and errors, not only the diff count. If the
base is not clean, do not format the whole crate inside a functional change.

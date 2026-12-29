---
category: Testing & coverage
---

# Changing board-vm-ir source invalidates its Warrant evidence manifest, and nothing but the package BUILD notices

`code/packages/rust/board-vm-ir/evidence/test-manifest.json` records
`source_sha256`, a hash of every file under the crate's `src/`. The crate's
BUILD checks it (`check_board_vm_ir_mutant.py --check` and
`run_board_vm_ir_evidence.py`). `cargo test`, clippy and every crate test
pass without it, so a change can look finished while its package BUILD,
and CI, would fail.

On the Board VM eject branch, the commit that added locals and `u32`
operations to the IR changed `src/` and left the manifest naming the old
hash. Nobody noticed for 17 commits. It surfaced only when a later change
to the validator made a worker regenerate the manifest and report the
mismatch. At that point the committed manifest matched neither HEAD nor
the working tree; it still matched the branch's base.

What to do:

- After any change under a package's `src/`, run that package's BUILD
  steps, not just `cargo test`. For `board-vm-ir` that means the evidence
  and mutant scripts in its BUILD.
- When a package has an `evidence/` directory, assume it fingerprints the
  source. Regenerate it in the same commit as the source change, and check
  the diff is the expected field (here only `source_sha256`).
- `run_board_vm_ir_evidence.py` compares against the manifest's committed
  bytes, so it can only pass after the regenerated manifest is committed.
  Commit, then run the BUILD steps, before pushing.

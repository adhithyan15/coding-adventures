---
category: Testing & coverage
---

# A branch that edits a file pinned by a committed freeze must regenerate that freeze in the same PR

ADJ106's `arms/phase4_freeze.json` pins the sha256 of every file the phase-4 run
depends on, including `training/common.py`. The phase-2c silver branch was cut
before the freeze landed on main, and it added one tier name to `TIERS` in
`common.py`. Each branch was green on its own. After merging main into the
silver branch, `freeze.py verify` failed on exactly that one hash.
`test_arms.test_committed_freeze_verifies` would therefore have gone red on
main once the silver PR merged.

**Fix:**
1. Re-run the frozen computation on the merged tree, and confirm its outputs are
   byte-identical (the dev decisions were).
2. Regenerate the freeze deliberately with `--force-new-freeze`.
3. Record in the README and CHANGELOG why the freeze was rewritten.

**Do differently:** after merging main into any branch that touches a
freeze-pinned tree, run the freeze verifier before pushing. A freeze is a
cross-branch contract. A green branch built before the freeze landed proves
nothing about it.

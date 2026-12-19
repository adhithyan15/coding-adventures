---
category: CI & GitHub Actions
---

# Changing a package pinned by a fixture registry needs a repin in the same PR

**What happened.** The Java and Kotlin jackson test waves (#21683, #21684)
rewrote the tests, BUILD files and gradle files of
`code/packages/{java,kotlin}/barcode-layout-1d`. Those lanes are pinned by
content in `code/specs/fixtures/barcode-layout-1d-v1/targets.json`
(`package_tree` = the git tree that was verified, `verified_revision` = the
commit). `test_barcode_layout_1d_fixtures` fails closed when a pinned package
changes outside dependency lockfiles, so "Repo-wide metadata contracts" went
red on both PRs, far from the code that changed.

**Fix.** Re-run the lane's own tests, then in the same PR set `package_tree` to
`git rev-parse <commit>:<package_root>` and `verified_revision` to that commit.
The java, kotlin and dart lanes share one owner item
(`barcode-layout-1d-java-kotlin-dart-lane-parity` in
`.claude/package-parity-loop-state.json`), whose `implementation_revision` must
equal each lane's `verified_revision`. So all three are pinned to one commit
together, and two PRs that each touch one of those lanes conflict: the second
to merge must merge main and repin again.

**Do differently.** Before a sweeping per-package change, search for
content pins: `git grep -l '"package_tree"' -- code/specs`. Repin in the same
PR, edit the JSON as text (these files do not round-trip through `json.dump`
byte for byte), and run `python3 -m unittest test_barcode_layout_1d_fixtures`
from `code/scripts/tests`.

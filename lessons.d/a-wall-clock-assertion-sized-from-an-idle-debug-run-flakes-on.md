---
category: Testing & coverage
---

# A wall-clock assertion sized from an idle debug run flakes on a loaded CI runner

`warrant-bitblast`'s fan-out resource test asserted that the node budget refused a
10-level chain in under 2 s. On an idle debug build the walk takes well under 0.5 s, so 2 s
looked like four times the headroom it needed. On a `windows-2025` runner building about 80
packages in parallel it took 2.04 s, and the Windows build failed on a PR (#21647) that only
rebuilt the crate because it was downstream.

**Fix:** keep the deterministic assertion that carries the claim (W0813 with the detail
`lowering nodes`), and make the clock a backstop against a runaway walk only, with the same
10 s ceiling the crate's call-depth test already used. Amend the spec sentence that fixed
the number.

**Rule:** a wall-clock bound in a test is a backstop, not the claim. Size it for the slowest
CI runner under full parallel load, which can be more than 4x slower than an idle local
debug run, and prefer a deterministic counter (nodes visited, the budget detail) for the
claim itself. When a spec fixes the number, write it as a ceiling that tolerates that load.

---
category: Testing & coverage
---

# Grep a diff for elapsed() bounds before pushing; four wall-clock lessons did not stop a 3 s debug-build bound from flaking on macOS

**What went wrong.** The `brick-proofs` independence tests (ING05 K3, #21730)
asserted `start.elapsed() < Duration::from_secs(3)` around a linear scan of
1,000,000 `use a ` tokens in a debug build. It passed on Linux and failed on
the macOS runner at 3.002 s. The repo already had four lessons saying exactly
this, and the test still went through three review rounds and a security review
without anyone noticing the bound.

**Fix.** Time the scan at n and 8n (best of 5 runs each) and require the ratio
to be under 32. A linear scan measures 7–10× and a deliberately quadratic rescan
72× (checked with a temporary `should_panic` test against a quadratic closure).

**Do differently.** A lesson only helps if something checks for it. Before pushing,
or when reviewing an agent's diff, run
`git diff origin/main...HEAD | grep -nE 'elapsed\(\)|from_secs|from_millis'`. Turn
every bare bound in a test into a ratio of the code against itself, or into a work
count.

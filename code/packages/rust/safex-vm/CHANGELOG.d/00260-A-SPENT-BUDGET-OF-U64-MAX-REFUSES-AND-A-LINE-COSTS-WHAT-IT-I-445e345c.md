### A spent budget of `u64::MAX` refuses, and a line costs what it is charged

- The step, decode and generation-work meters added with saturation, so a
  limit of `u64::MAX` was never passed: a spent budget went on accepting
  charges. Found by a Kani harness.
- Debug builds walked the whole program after every search to check the
  modelled step bound, so under `each line` each line cost `O(P)` of uncharged
  work: 400,000 empty lines under 2,000 stops took 6 s. `P` is now found once
  a call. Release builds were not affected.

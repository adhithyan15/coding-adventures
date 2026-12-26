## Unreleased - 2026-12-26 - leftovers in dead code are rejected

Fixed: a value left on the stack at the end of an unreachable frame was
discarded, so `(unreachable) (i32.const 1)` and `(block (br 0) (i32.const 1))`
validated in a `[] -> []` frame. Node rejects both (#23711). The height check
now always applies.

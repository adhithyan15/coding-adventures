---
category: Rust
---

# A check run on a part of a pattern on its own can accept what the whole would refuse

The ambiguity check of an `except` ran each side alone, as a whole-text pattern.
There `\B` before `a` can never hold, so an overlap that is real after another
step looked impossible, and wrapping a refused choice in `except` made it
accepted.

A part checked alone has no surroundings. Over-approximate what depends on
them (take position tests to pass) and report "not analysed" when that is not
enough to prove the part safe. The same applies to any trial run on a part: a
test that fails at the edge of the trial text may pass in a longer one.

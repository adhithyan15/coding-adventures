---
category: Testing & coverage
---

# An oracle that asks whether the output changed accepts a value that was dropped

`mosaic-emit-html/tests/hostile_literals.rs` checked that hostile style
values were escaped. To prove a value actually reached the output (and was
not silently ignored), it counted a payload when the output *differed from
a harmless probe's output*.

That oracle has a hole. If the emitter drops the hostile value, the style
attribute disappears, and the output differs from the probe's too. A
mutant that discarded every style value containing `<` survived. The test
then claimed "every hostile value reached the output" while checking only
`n > 0`.

### The rule

A "did it change?" oracle needs two baselines: the known-good value, and
the result of the failure you want to rule out. Here that failure is the
output with no style at all. Count a payload only when the output differs
from both.

Then require the count to be the full set (`n == PAYLOADS.len()`), not
`n > 0`. Run a mutant that drops values to show the oracle can fail.

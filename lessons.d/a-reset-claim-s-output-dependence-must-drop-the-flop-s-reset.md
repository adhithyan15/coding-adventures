---
category: Testing & coverage
---

# A reset claim's output-dependence must drop the flop's reset pin, not tie its D, because the reset overrides D and no tie can show in the reset image

The first version of the vacuity `dependence` row for a `reset` claim reused the next-state group: tie each
flop's `D` to a constant and require the claim to fail. Every such row failed (`depends 0`), because a
synchronous reset overrides `D`, so the image of a reset clock cannot show a tie of `D`. The fix was a separate
`reset-image` group over the `drop-reset` and `drop-set` mutants. When a dependence check fails for a whole
class of claims, ask first whether the mutation can reach what the claim observes; and make a group with no
bits tested fail, so an empty or unreachable group cannot pass by counting zero of zero.

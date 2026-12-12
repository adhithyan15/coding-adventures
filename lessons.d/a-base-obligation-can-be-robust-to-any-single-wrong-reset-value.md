---
category: Testing & coverage
---

# A base obligation can be robust to any single wrong reset value, so a reset-side control must flip the whole reset network

In `hw-proof` slice 2 the base row of an invariant (`Rst(i) => P(d(s,i))`) had no killing control
(HW06): sabotaging any single flop's reset value still left the mod-3 counter in `(1,0)` or `(0,1)`,
and `P = !(q1 & q0)` holds on both. A control catalogue made only of single edits cannot show that
such a row is sensitive to the reset path. The fix was one more candidate, `Mutation::ResetNetwork`
(every `DFF_R`/`DFF_S` flipped at once), appended for reset, base and bmc obligations. When a
property is weaker than the exact reset image, check that its control can actually move it before
concluding the control machinery is wrong.

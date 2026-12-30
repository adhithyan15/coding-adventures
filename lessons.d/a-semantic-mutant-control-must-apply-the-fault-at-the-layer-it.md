---
category: Testing & coverage
---

# A semantic mutant control must apply the fault at the layer it mutates

The SafeX mutant control first tried to model a dropped-final-scalar bug by
calling the reference evaluator's `DropFinalScalar` fault. That enum value is
not implemented in the evaluator's fault path; the existing unit control
applies the mutation by truncating the input before evaluating it. The new
control therefore reported a mutant escaping even though its own model was
wrong.

Model each mutant at the layer where the bug occurs. For an input-decoding
mutant, alter the input passed to the public API and compare with the original
expected result. For a reference-evaluator mutant, use its explicit fault
variant. Reuse an existing independent discriminator or add one before
registering a control; do not assume similarly named fault metadata performs
the mutation.

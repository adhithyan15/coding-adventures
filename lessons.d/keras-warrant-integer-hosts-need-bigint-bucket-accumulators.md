---
category: Testing & coverage
---

# Keras Warrant integer hosts need BigInt bucket accumulators

The first Keras model runner used JavaScript number zeros for row buckets and
its zero-operation host. The evaluator represents Warrant Int values with
BigInt, so adding an upstream integer to a number bucket caused a host exception.
The correct-host run failed before any semantic mutant evidence could count.

Use BigInt zero accumulators and a BigInt zero faulty host. Exercise both through
the actual compiler, not only a hand-written transcript. A host/evaluator panic
is a setup or implementation failure, never a semantic counterexample or an
admitted negative control. Preserve the failed exploratory run separately.

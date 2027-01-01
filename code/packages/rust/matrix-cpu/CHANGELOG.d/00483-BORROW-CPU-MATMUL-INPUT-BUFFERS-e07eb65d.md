## [Unreleased] — Borrow CPU MatMul input buffers

- Read both resident MatMul operands directly during CPU dispatch. Keep the evaluator and the checked staged destination write.

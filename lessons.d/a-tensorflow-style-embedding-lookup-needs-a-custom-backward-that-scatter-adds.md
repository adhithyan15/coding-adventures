---
category: Python
---

# A TensorFlow-style embedding lookup needs a custom backward that scatter-adds repeated rows

An embedding forward pass that copies parameter values into a new plain
`Tensor` returns the right numbers but disconnects the output from the table.
Run the defect through the public `GradientTape` training path: assert both
that a gradient is returned and that repeated row IDs accumulate their
upstream contributions. A correct leaf `Function` saves validated row IDs at
forward time and scatter-adds into a table-shaped gradient during backward.
Do not use last-write assignment for duplicate rows or re-read a mutable index
tensor during backward.

The TensorFlow-style layer currently accepts only rank-one IDs; its separate
Keras sibling has a different API and should be handled in a separate change.

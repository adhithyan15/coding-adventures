### Lower product-gated causal Conv1D to native MatrixIR

- Build two frozen causal filters over shared chronological samples, with per-channel tanh product gating, stable sigmoid and affine readout. Bound the value branch's Tanh argument for finite native execution.
- Expose ordered prediction and gate bindings in one F32 MatrixIR graph and reuse the bounded causal affine lowering.
- Cover independent numerical results, batch isolation, causal routing, shape and coefficient refusals, and maximum graph size.

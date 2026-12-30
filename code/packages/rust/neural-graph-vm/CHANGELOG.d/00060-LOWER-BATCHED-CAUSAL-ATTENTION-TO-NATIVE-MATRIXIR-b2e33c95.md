## Lower batched causal attention to native MatrixIR

- Lower checked F32 query, key, and value inputs with independent batch members.
- Honor static valid lengths and return positive-zero context for padded queries.
- Cover bounded storage, numeric parity, and causal and batch isolation controls.

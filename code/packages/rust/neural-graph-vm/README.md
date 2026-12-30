# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.

## Native MatrixIR forward columns

`lower_forward_to_matrix_ir` accepts a compiled CANN v0 forward module and a
row count. It returns a validated F32 graph and its ordered input and output
bindings. Each named tensor has shape `[batch_rows, 1]`. Input positions align
across rows. Output aliases share a graph tensor.

```rust
use neural_graph_vm::{compile_neural_graph_to_bytecode, lower_forward_to_matrix_ir};
use neural_network::{create_neural_graph, add_input, add_output, PropertyBag};

let mut graph = create_neural_graph(Some("named columns"));
add_input(&mut graph, "input", "x", PropertyBag::new());
add_output(&mut graph, "output", "input", "y", PropertyBag::new(), Some("out".into()));

let module = compile_neural_graph_to_bytecode(&graph)?;
let forward = lower_forward_to_matrix_ir(&module, 32)?;
assert_eq!(forward.inputs[0].name, "x");
assert_eq!(forward.outputs[0].name, "y");
# Ok::<(), String>(())
```

This route supports scalar affine forward instructions, identity, ReLU and
tanh. Literal weights are rounded to F32 and encoded once per bit pattern.
Explicit MatrixIR broadcasts supply the batch columns. Sigmoid needs a
separate numerical contract. Native or custom frontends can build the same
MatrixIR directly.

The caller owns runtime placement and execution. The compiler does not
acquire a device or pick a backend. See the
[native forward specification](../../../specs/NN-native-matrix-forward.md)
for validation bounds and the numerical contract.

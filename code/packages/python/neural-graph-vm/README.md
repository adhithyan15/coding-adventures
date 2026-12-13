# coding-adventures-neural-graph-vm

Reference Python compiler and scalar interpreter for NN00 neural graph
bytecode. It includes a bounded NN58 training path for one graph-authored
scalar affine model, squared error, reverse pass, gradient accumulation, and
plain SGD update, all executed by the VM instruction interpreter.

The VM consumes `coding-adventures-neural-network` models, and those models are
backed by the generic `coding-adventures-multi-directed-graph` substrate.

`compile_neural_graph_to_training_bytecode` admits only the exact `x` plus
literal-one affine graph documented by NN58. Use
`create_neural_training_state` and `run_neural_bytecode_training_step` for
training; the legacy `run_neural_bytecode_forward` rejects NN58 modules.
Training state snapshots use strict, bounded JSON and restore into a fresh
owned state. The cursor checks caller-supplied sequence metadata; callers are
responsible for supplying the matching sample at each position.

```python
from neural_graph_vm import (
    compile_neural_graph_to_training_bytecode,
    create_neural_training_state,
    restore_neural_training_state,
    run_neural_bytecode_training_step,
    serialize_neural_training_state,
)
from neural_network import (
    WeightedInput,
    add_constant,
    add_input,
    add_output,
    add_weighted_sum,
    create_neural_graph,
)

graph = create_neural_graph("affine")
add_input(graph, "x", "x")
add_constant(graph, "one", 1.0)
add_weighted_sum(graph, "affine", [
    WeightedInput("x", 0.7, "edge_w", {"nn.trainable": True, "nn.param": "weight"}),
    WeightedInput("one", -0.2, "edge_b", {"nn.trainable": True, "nn.param": "bias"}),
])
add_output(graph, "y", "affine", "y", edge_id="edge_y")

module = compile_neural_graph_to_training_bytecode(graph)
state = create_neural_training_state(module, learning_rate=0.05, sequence_id="batch-0")
result, state = run_neural_bytecode_training_step(
    module, state, x=1.5, target=0.8, sequence_id="batch-0", sample_index=0
)
snapshot = serialize_neural_training_state(module, state)
resumed = restore_neural_training_state(module, snapshot)
assert abs(result["prediction"] - 0.85) < 1e-15
assert resumed.next_sample_index == 1
```

`neural-graph-vm.warrant` is a bounded integer model of gradient contribution,
accumulation, and SGD projection. It does not execute or bind to the Python
VM, prove binary64 behavior, validate instruction dispatch, or establish
general source correctness. The Python package tests provide the actual VM
execution checks, including independent hand and finite-difference gradient
oracles and negative controls.

To run the Warrant model with Node 22 and the repository Warrant compiler:

```sh
npm ci --prefix code/packages/typescript/warrant-compiler --ignore-scripts
npm run build --prefix code/packages/typescript/warrant-compiler
WARRANT_COMPILER_ENTRY="$PWD/code/packages/typescript/warrant-compiler/dist/index.js" \
  node code/packages/python/neural-graph-vm/tests/run_nn58_warrant.mjs
```

The runner executes eight examples and four claims with seed 58 and 128 claim
samples. This is model evidence only; the numerical derivative mutant is
tested against the Python VM's independent oracle in the package suite.

## NN61 model admission and CI

The same selected job also retains the public normalization model and admission
checks. Its NN58 observer targets only the named Torch/NN58 payloads for failure
injection, while the actual job executes all profiles with one locked compiler.
The NN60 helper's compiler environment is accepted only in its canonical shape;
NN58's two steps require their own exact command and compiler binding.

The development runner pins twelve identities/kinds and seed58/128, and requires
two actual arithmetic mutants to fail their named semantic checks. NN61 batches
its admission tests and model with Torch validation under one existing required
Node job/compiler build. Ordinary Python changes do not imply source-bound proof.
Development host bindings, dependency effect analysis and confinement remain
manual/incomplete. Integer model checks are not Python/binary64/SAT/CWE proofs.

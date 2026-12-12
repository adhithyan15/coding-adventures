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

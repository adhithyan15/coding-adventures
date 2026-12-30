# @coding-adventures/neural-graph-vm

Reference Neural Graph VM compiler and scalar bytecode interpreter.

This package is the first executable target for `NN00-neural-graph-vm.md`.
It is not a GPU backend. It is the portable reference layer that future CPU,
WebGPU, Rust-native GPU, compute-unit simulator, and ASIC-style backends can
lower from.

```typescript
import { createNeuralNetwork } from "@coding-adventures/neural-network";
import {
  compileBytecodeToMatrixPlan,
  compileNeuralNetworkToBytecode,
  runNeuralBytecodeForward,
  runNeuralBytecodeForwardWithTrace,
  runNeuralMatrixForward,
  runNeuralMatrixPredictionsAsync,
} from "@coding-adventures/neural-graph-vm";

const network = createNeuralNetwork("tiny-model")
  .input("x0")
  .input("x1")
  .weightedSum("sum", [
    { from: "x0", weight: 0.25, edgeId: "w0" },
    { from: "x1", weight: 0.75, edgeId: "w1" },
  ])
  .output("out", "sum", "prediction");

const bytecode = compileNeuralNetworkToBytecode(network);
const outputs = runNeuralBytecodeForward(bytecode, { x0: 4, x1: 8 });
// { prediction: 7 }

const trace = runNeuralBytecodeForwardWithTrace(bytecode, { x0: 4, x1: 8 });
trace.instructions[0].sourceNode; // "x0"

const matrixPlan = compileBytecodeToMatrixPlan(bytecode);
const batch = runNeuralMatrixForward(matrixPlan, {
  x0: [4, 8],
  x1: [8, 16],
});
// batch.outputs is { prediction: [7, 14] }

const predictions = await runNeuralMatrixPredictionsAsync(matrixPlan, {
  x0: [4, 8],
  x1: [8, 16],
});
// predictions is { prediction: [7, 14] }
```

Supported v0 graph ops:

| `nn.op` | Behavior |
| --- | --- |
| `input` | Loads a scalar runtime input. |
| `constant` | Loads an immutable scalar from `nn.value`. |
| `weighted_sum` | Multiplies incoming source values by edge weights and sums them. |
| `activation` | Applies `relu`, `sigmoid`, `tanh`, or `none`. |
| `output` | Stores a named scalar output. |

The interpreter is intentionally scalar and small. Its job is correctness,
debuggability, and portability.

`runNeuralBytecodeForwardWithTrace` returns each instruction's value reads,
value write, output write, and source graph node/edge metadata. Visualizers can
use that to show how graph edges become bytecode operations without making the
graph data structure own runtime behavior.

`compileBytecodeToMatrixPlan` lowers scalar forward bytecode into a backend-
neutral matrix plan. `runNeuralMatrixForward` executes that plan through a
`MatrixBackend` interface, with `TypeScriptMatrixBackend` adapting the existing
`matrix` package as the reference CPU implementation. Future GPU or WASM
backends can implement the same interface without changing graph or bytecode
compiler code.

The async prediction API returns named output columns from the same compiled
matrix plan. Its default adapter runs on the CPU. A caller can pass a
`WebGpuMatrixBackend` created with the caller's device authority to use WebGPU.
Prediction columns are read after dispatch, once per distinct final backend
handle. Aliased output names receive independent column arrays. For output and
intermediate columns, use `runNeuralMatrixForwardAsync`. The VM disposes the
plan's temporary handles and the caller owns the backend lifecycle. Cleanup
waits for every disposer and preserves the original execution error if a
disposer also fails.

`MultiDirectedGraph` remains generic and domain-neutral. The
`@coding-adventures/neural-network` package is the neural primitive layer on top:
helpers such as `input`, `weightedSum`, `activation`, and `output` author the
metadata that this VM compiler lowers into bytecode.

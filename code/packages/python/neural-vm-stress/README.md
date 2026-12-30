# Neural VM stress workload

Run the repository's Python Neural Graph VM across 200 independently
configured scalar-affine fits and 24 authored forward-only graph topologies.
The data are generated from fixed synthetic functions. The fit records report
arithmetic and replay checks on those functions.

```python
from neural_vm_stress import FIT_COUNT, FORWARD_COUNT, run_fit, run_forward

result = run_fit(0)
print(result["parameters"], result["validation_mae"], result["baseline_mae"])

for index in range(FIT_COUNT):
    result = run_fit(index)
    # Save or summarize the result using the caller's selected output sink.

for index in range(FORWARD_COUNT):
    result = run_forward(index)
    print(result["case_id"], result["opcodes"])
```

Each fit uses five ordered synthetic labeled samples repeated 40 times, and
four disjoint validation inputs. The only training backend is NN58. The
package checks a scalar arithmetic oracle at every primary update, including
the first nonzero gradient accumulation, and compares the independently
restored final state byte for byte. The frozen forward VM must agree with the
scalar inference equation within 1e-12. Checkpoint bytes, their digests and
the five selected trace rows are included in the result. Replay is part of
the original fit. The forward-only graph matrix exercises all four supported
legacy activations, multiple outputs, parallel and skip edges, and an empty
weighted sum.

Use the explicit package `BUILD` test entry point with Python 3.12 or newer on
PATH, as required by the TAP harness. The runtime library supports Python 3.10
or later. For installed use, install the matching repository wheels for
multi-directed-graph, neural-network, neural-graph-vm and neural-vm-stress.
The caller owns timing, process memory measurement, provenance and artifact
storage. The suite has no host capabilities and carries no external or
reserved observations.

See the [workload specification](../../../specs/NN-neural-vm-stress-suite.md)
for input identities and numerical comparison rules.

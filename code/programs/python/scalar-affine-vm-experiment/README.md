# Scalar-affine VM experiment

This program demonstrates one fixed, synthetic ADALINE-style threshold task
using the existing NN58 scalar training VM. The sign rule itself solves these
rows; training demonstrates a reproducible VM lifecycle and says nothing
about real-world generalization or the need for learning.

From the repository root, run the fixed 400-step training schedule:

```sh
PYTHONPATH=code/programs/python/scalar-affine-vm-experiment/src:code/packages/python/neural-graph-vm/src:code/packages/python/neural-network/src:code/packages/python/multi-directed-graph/src python3 -m scalar_affine_vm_experiment train --run-root /tmp/nn59-runs --context-json '{"format":"NN59-context-v1","run_id":"demo","source_revision":"0000000000000000000000000000000000000000","source_files":[{"path":"code/datasets/scalar-threshold-v1/generate.py","sha256":"0000000000000000000000000000000000000000000000000000000000000000"},{"path":"code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py","sha256":"0000000000000000000000000000000000000000000000000000000000000000"},{"path":"code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__main__.py","sha256":"0000000000000000000000000000000000000000000000000000000000000000"}],"runtime":"Python 3.12","packages":[{"name":"multi-directed-graph","version":"0.1.0"},{"name":"neural-graph-vm","version":"0.1.0"},{"name":"neural-network","version":"0.1.0"},{"name":"scalar-affine-vm-experiment","version":"0.1.0"}],"platform":"linux-x86_64"}'
```

The context values above are placeholders for a compact invocation example;
real runs supply their source/tool identity values explicitly. They are labels
and digests, not runtime source attestation. A complete run writes an immutable
run directory and publishes `run_receipt.json` last. A checkpointed run can be
continued in a fresh process with the CLI's `resume` mode and a new run ID.

Offline inference consumes the completed run's `graph.json`, `vm-state.json`,
and `inventory.json`, plus the inventory digest recorded by the receipt. The
inference command executes the existing NN58 forward compiler/interpreter on a
fresh frozen-parameter graph projection. No network, browser runtime, external
data, host-side optimizer, or accelerator is used.

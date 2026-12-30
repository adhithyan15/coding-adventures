"""Fit one scalar score with the local Neural Graph VM's NN58 interpreter.

The caller supplies a train-only byte feature for each row. Host Python samples
rows, standardizes that scalar, and folds the transform into two inference
coefficients. The VM executes the loss, reverse pass and every SGD update.
Run this module directly for an import, training and export smoke test.
"""

from __future__ import annotations

import hashlib
import math
import random
from collections.abc import Sequence
from pathlib import Path

if __package__:
    from .install_vm import REVISION, SHA256, prepare_imports
else:
    from install_vm import REVISION, SHA256, prepare_imports

prepare_imports()
import neural_graph_vm as vm  # noqa: E402 - verify source before importing
from neural_network import (  # noqa: E402 - same verified dependency chain
    WeightedInput,
    add_constant,
    add_input,
    add_output,
    add_weighted_sum,
    create_neural_graph,
)

VM_SHA256 = SHA256["neural_graph_vm/__init__.py"]
if hashlib.sha256(Path(vm.__file__).read_bytes()).hexdigest() != VM_SHA256:
    raise RuntimeError("Expected neural_graph_vm from the pinned upstream revision")

MAX_STEPS = 16_384
MIN_STEPS = 4_096
LEARNING_RATE = 0.002
VM_METADATA = {
    "backend": "neural_graph_vm NN58 Python CPU interpreter",
    "revision": REVISION,
    "module_sha256": VM_SHA256,
    "vm_operations": "scalar affine forward, squared error, backpropagation, SGD",
    "host_operations": "feature extraction, row sampling, scaling, affine export and inference",
    "learning_rate": LEARNING_RATE,
    "max_steps_per_head": MAX_STEPS,
    "min_steps_per_head": MIN_STEPS,
    "sampling": "seeded uniform without replacement, reshuffle small sets to reach minimum",
    "verification": "restored checkpoint forward VM versus exported affine at min, mean, max",
}


def _graph(w: float, b: float, *, training: bool):
    graph = create_neural_graph("er-scalar")
    add_input(graph, "x", "x")
    add_constant(graph, "one", 1.0)
    edges = [
        WeightedInput(
            node,
            value,
            f"edge_{name}",
            {"nn.trainable": True, "nn.param": name} if training else {},
        )
        for node, value, name in (("x", w, "w"), ("one", b, "b"))
    ]
    add_weighted_sum(graph, "affine", edges)
    add_output(graph, "y", "affine", "y", edge_id="edge_y")
    return graph


def fit_scalar(
    x: Sequence[float], targets: Sequence[float], *, seed: int
) -> tuple[float, float, int]:
    """Return weight, bias and actual VM updates. Predict with weight * x + bias."""
    n = len(x)
    if n == 0 or len(targets) != n:
        raise ValueError("Need equally sized nonempty scalar features and targets")
    rng = random.Random(seed)
    indices = rng.sample(range(n), min(n, MAX_STEPS))
    while len(indices) < MIN_STEPS:
        indices.extend(rng.sample(range(n), min(n, MIN_STEPS - len(indices))))
    rows = [(float(x[i]), float(targets[i])) for i in indices]
    if not all(math.isfinite(a) and math.isfinite(b) for a, b in rows):
        raise ValueError("Nonfinite training row")

    center = math.fsum(v for v, _ in rows) / len(rows)
    std = math.sqrt(math.fsum((v - center) ** 2 for v, _ in rows) / len(rows))
    low, high = min(rows)[0], max(rows)[0]
    # Bound |normalized x| by 10 even with rare extreme values. This keeps
    # the SGD update stable without a nonlinear clip in the exported model.
    scale = max(std, (center - low) / 10, (high - center) / 10) or 1.0
    module = vm.compile_neural_graph_to_training_bytecode(
        _graph(0.0, 0.0, training=True)
    )
    sequence = f"er-{seed}"
    state = vm.create_neural_training_state(
        module, learning_rate=LEARNING_RATE, sequence_id=sequence
    )
    for step, (value, target) in enumerate(rows):
        _, state = vm.run_neural_bytecode_training_step(
            module,
            state,
            x=(value - center) / scale,
            target=target,
            sequence_id=sequence,
            sample_index=step,
        )

    snapshot = vm.serialize_neural_training_state(module, state)
    restored = vm.restore_neural_training_state(module, snapshot)
    if (
        restored.next_sample_index != len(rows)
        or restored.parameters != state.parameters
    ):
        raise RuntimeError("NN58 checkpoint failed to round-trip")
    w, b = restored.parameters["w"], restored.parameters["b"]
    frozen = vm.compile_neural_graph_to_bytecode(_graph(w, b, training=False))
    weight = w / scale
    bias = b - center * weight
    for value in (low, center, high):
        reference = vm.run_neural_bytecode_forward(
            frozen, {"x": (value - center) / scale}
        )["y"]
        if not math.isclose(
            reference, weight * value + bias, abs_tol=1e-10, rel_tol=1e-10
        ):
            raise ArithmeticError("Export disagrees with NN58 forward VM")
    return weight, bias, restored.next_sample_index


if __name__ == "__main__":
    import time

    start = time.perf_counter()
    weight, bias, steps = fit_scalar([-2, 2], [0, 1], seed=58)
    if abs(weight - 0.25) > 1e-5 or abs(bias - 0.5) > 1e-5:
        raise ArithmeticError("Incorrect NN58 affine fit")
    print(
        f"NN58 smoke passed, {steps} steps, {steps / (time.perf_counter() - start):.0f} steps/s"
    )

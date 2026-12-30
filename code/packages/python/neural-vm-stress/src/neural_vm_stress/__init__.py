"""Pure, bounded stress workloads for the repository's Python Neural Graph VM."""

from __future__ import annotations

import json
import math
from dataclasses import asdict, dataclass
from hashlib import sha256

from neural_graph_vm import (
    NeuralBytecodeModule,
    NeuralTrainingState,
    compile_neural_graph_to_bytecode,
    compile_neural_graph_to_training_bytecode,
    create_neural_training_state,
    restore_neural_training_state,
    run_neural_bytecode_forward,
    run_neural_bytecode_training_step,
    serialize_neural_training_state,
)
from neural_network import (
    NeuralGraph,
    WeightedInput,
    add_activation,
    add_constant,
    add_input,
    add_output,
    add_weighted_sum,
    create_neural_graph,
)

FIT_COUNT = 200
FORWARD_COUNT = 24
REPEATS = 40
_TOLERANCE = 1e-12
_ACTIVATIONS = ("none", "relu", "tanh", "sigmoid")


@dataclass(frozen=True)
class _FitConfig:
    target_weight: float
    target_bias: float
    initial_weight: float
    initial_bias: float
    learning_rate: float
    train_inputs: tuple[float, ...]
    validation_inputs: tuple[float, ...]
    split_step: int
    repeats: int = REPEATS


def _check_index(index: int, upper: int) -> None:
    if type(index) is not int or not 0 <= index < upper:
        raise ValueError(f"case index must be an integer in [0, {upper})")


def _fit_config(index: int) -> _FitConfig:
    # Each grid cell gives a distinct supervised dataset. Rotate the same
    # five feature values to exercise sequence placement separately.
    slope, intercept = divmod(index, 10)
    samples = (-2.0, -1.0, 0.0, 1.0, 2.0)
    rotation = (slope + intercept) % len(samples)
    return _FitConfig(
        target_weight=(2 * slope - 19) / 8,
        target_bias=(2 * intercept - 9) / 8,
        initial_weight=(index % 11 - 5) / 16,
        initial_bias=(index % 7 - 3) / 32,
        learning_rate=(0.035, 0.05, 0.065, 0.08)[index % 4],
        train_inputs=samples[rotation:] + samples[:rotation],
        validation_inputs=(-1.5, -0.5, 0.5, 1.5),
        split_step=41 + (index * 17) % 123,
    )


def _target(config: _FitConfig, x: float) -> float:
    return config.target_weight * x + config.target_bias


def _digest(text: str) -> str:
    return sha256(text.encode("utf-8")).hexdigest()


def _identity(value: object) -> str:
    return _digest(json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False))


def _affine(weight: float, bias: float, *, trainable: bool) -> NeuralGraph:
    graph = create_neural_graph("stress-affine")
    add_input(graph, "x")
    add_constant(graph, "one", 1.0)
    edges = []
    for source, value, key in (("x", weight, "weight"), ("one", bias, "bias")):
        metadata = {"nn.trainable": True, "nn.param": key} if trainable else {}
        edges.append(WeightedInput(source, value, f"edge-{key}", metadata))
    add_weighted_sum(graph, "affine", edges)
    add_output(graph, "y", "affine", edge_id="edge-output")
    return graph


def _check_close(actual: float, expected: float, label: str, tolerance=_TOLERANCE) -> None:
    if not math.isclose(actual, expected, rel_tol=0.0, abs_tol=tolerance):
        raise RuntimeError(f"{label}: {actual!r} != {expected!r} within {tolerance:g}")


@dataclass
class _Oracle:
    """The affine loss derivative by hand, with no graph or VM dependency."""

    weight: float
    bias: float
    prior_weight_gradient: float
    prior_bias_gradient: float

    def compare_update(self, actual: dict, state: NeuralTrainingState, *,
                       x: float, target: float, rate: float, update: int) -> None:
        predicted = self.weight * x + self.bias
        error = predicted - target
        dw = 2.0 * error * x
        db = 2.0 * error
        collected_dw = dw + self.prior_weight_gradient
        collected_db = db + self.prior_bias_gradient
        self.weight -= rate * collected_dw
        self.bias -= rate * collected_db
        self.prior_weight_gradient = self.prior_bias_gradient = 0.0
        _check_close(actual["prediction"], predicted, "training prediction")
        _check_close(actual["loss"], error * error, "squared loss")
        _check_close(actual["current_gradients"]["weight"], dw, "current weight gradient")
        _check_close(actual["current_gradients"]["bias"], db, "current bias gradient")
        _check_close(actual["accumulated_gradients"]["weight"], collected_dw, "weight accumulation")
        _check_close(actual["accumulated_gradients"]["bias"], collected_db, "bias accumulation")
        _check_close(state.parameters["weight"], self.weight, "weight update")
        _check_close(state.parameters["bias"], self.bias, "bias update")
        if state.gradient_buffers != {"weight": 0.0, "bias": 0.0}:
            raise RuntimeError("training gradient buffers did not reset")
        if state.next_sample_index != update:
            raise RuntimeError("training cursor did not advance once")


def run_fit(index: int) -> dict[str, object]:
    """Fit one of 200 owned affine datasets and independently verify NN58."""
    _check_index(index, FIT_COUNT)
    config = _fit_config(index)
    run_id = f"nn58-affine-{index:03d}"
    train_rows = tuple((x, _target(config, x)) for x in config.train_inputs)
    validation_rows = tuple((x, _target(config, x)) for x in config.validation_inputs)
    schedule = train_rows * config.repeats
    updates = len(schedule)

    module = compile_neural_graph_to_training_bytecode(
        _affine(config.initial_weight, config.initial_bias, trainable=True)
    )
    state = create_neural_training_state(
        module, learning_rate=config.learning_rate, sequence_id=run_id,
        gradient_buffers={"weight": 0.125, "bias": -0.25},
    )
    oracle = _Oracle(config.initial_weight, config.initial_bias, 0.125, -0.25)
    trace_steps = (1, 2, config.split_step, config.split_step + 1, updates)
    trace = []
    checkpoint = ""
    for sample_index, (x, target) in enumerate(schedule):
        result, state = run_neural_bytecode_training_step(
            module, state, x=x, target=target, sequence_id=run_id, sample_index=sample_index,
        )
        update = sample_index + 1
        oracle.compare_update(result, state, x=x, target=target, rate=config.learning_rate,
                              update=update)
        if update in trace_steps:
            trace.append({"update": update, "result": result, "parameters": dict(state.parameters)})
        if update == config.split_step:
            checkpoint = serialize_neural_training_state(module, state)
    final_checkpoint = serialize_neural_training_state(module, state)

    resumed = restore_neural_training_state(module, checkpoint)
    for sample_index in range(config.split_step, updates):
        x, target = schedule[sample_index]
        _, resumed = run_neural_bytecode_training_step(
            module, resumed, x=x, target=target, sequence_id=run_id, sample_index=sample_index,
        )
    if serialize_neural_training_state(module, resumed) != final_checkpoint:
        raise RuntimeError("NN58 checkpoint replay changed final serialized state")

    weight = state.parameters["weight"]
    bias = state.parameters["bias"]
    _check_close(weight, config.target_weight, "fitted slope", 1e-4)
    _check_close(bias, config.target_bias, "fitted intercept", 1e-4)
    frozen = compile_neural_graph_to_bytecode(_affine(weight, bias, trainable=False))
    predictions = []
    absolute_errors = []
    mean_target = math.fsum(y for _, y in train_rows) / len(train_rows)
    for x, target in validation_rows:
        prediction = run_neural_bytecode_forward(frozen, {"x": x})["y"]
        _check_close(prediction, weight * x + bias, "frozen prediction")
        predictions.append(prediction)
        absolute_errors.append(abs(prediction - target))
    mae = math.fsum(absolute_errors) / len(validation_rows)
    baseline = math.fsum(abs(mean_target - y) for _, y in validation_rows) / len(validation_rows)
    if mae >= baseline:
        raise RuntimeError("fit did not beat the training-mean baseline")

    dataset = {"train_cycle": train_rows, "validation": validation_rows}
    return {
        "run_id": run_id,
        "status": "completed",
        "config": asdict(config),
        "config_sha256": _identity(asdict(config)),
        "dataset": dataset,
        "input_sha256": _identity(dataset),
        "split_sha256": {name: _identity(rows) for name, rows in dataset.items()},
        "updates": updates,
        "replay_updates": updates - config.split_step,
        "parameters": dict(state.parameters),
        "validation_predictions": predictions,
        "validation_mae": mae,
        "baseline_mae": baseline,
        "checkpoint_before": checkpoint,
        "checkpoint_after": final_checkpoint,
        "checkpoint_sha256": {"before": _digest(checkpoint), "after": _digest(final_checkpoint)},
        "trace": trace,
    }


def _forward_graph(activation: str, width: int, depth: int) -> NeuralBytecodeModule:
    graph = create_neural_graph("stress-forward")
    for name in ("x", "y"):
        add_input(graph, name)
    add_constant(graph, "one", 1.0)
    leaves = []
    for neuron in range(width):
        node = f"first-sum-{neuron}"
        add_weighted_sum(graph, node, [
            WeightedInput("x", (neuron + 2) / 4, f"first-{neuron}-x"),
            WeightedInput("x", -0.125, f"first-{neuron}-x-parallel"),
            WeightedInput("y", -(neuron + 1) / 8, f"first-{neuron}-y"),
            WeightedInput("one", (neuron - 1) / 4, f"first-{neuron}-bias"),
        ])
        leaf = f"first-activation-{neuron}"
        add_activation(graph, leaf, node, activation, edge_id=f"first-activate-{neuron}")
        if depth == 2:
            node = f"second-sum-{neuron}"
            add_weighted_sum(graph, node, [
                WeightedInput(leaf, 0.75, f"second-{neuron}-first"),
                WeightedInput("x", -0.125, f"second-{neuron}-skip"),
            ])
            leaf = f"second-activation-{neuron}"
            add_activation(graph, leaf, node, activation, edge_id=f"second-activate-{neuron}")
        leaves.append(leaf)
    add_weighted_sum(graph, "main-sum", [
        WeightedInput(leaf, 1.0 / (column + 1), f"main-{column}")
        for column, leaf in enumerate(leaves)
    ])
    add_weighted_sum(graph, "skip-sum", [
        WeightedInput(leaves[-1], 0.5, "skip-final"),
        WeightedInput("y", 0.25, "skip-input"),
    ])
    add_weighted_sum(graph, "empty-sum", [])
    for output in ("main", "skip", "empty"):
        add_output(graph, output, f"{output}-sum", edge_id=f"output-{output}")
    return compile_neural_graph_to_bytecode(graph)


def _activate(value: float, activation: str) -> float:
    if activation == "relu":
        return max(value, 0.0)
    if activation == "tanh":
        return math.tanh(value)
    if activation == "sigmoid":
        bounded = min(max(value, -500.0), 500.0)
        return 1.0 / (1.0 + math.exp(-bounded))
    return value


def _forward_oracle(activation: str, width: int, depth: int, x: float, y: float) -> dict:
    # Fold the two parallel graph edges algebraically. Use a single scalar
    # expression per neuron and a separately computed skip prediction.
    hidden = []
    for neuron in range(width):
        level = _activate(((2 * neuron + 3) * x - (neuron + 1) * y) / 8
                          + (neuron - 1) / 4, activation)
        if depth == 2:
            level = _activate((6 * level - x) / 8, activation)
        hidden.append(level)
    return {
        "main": math.fsum(value / (i + 1) for i, value in enumerate(hidden)),
        "skip": hidden[-1] / 2 + y / 4,
        "empty": 0.0,
    }


def run_forward(index: int) -> dict[str, object]:
    """Exercise one static graph without claiming a trained fit."""
    _check_index(index, FORWARD_COUNT)
    depth = 1 + index // 12
    width = 1 + index // 4 % 3
    activation = _ACTIVATIONS[index % len(_ACTIVATIONS)]
    module = _forward_graph(activation, width, depth)
    probes = []
    for x, y in ((-1600.0, 0.5), (0.0, -1.0), (3.0, 1.0)):
        predictions = run_neural_bytecode_forward(module, {"x": x, "y": y})
        oracle = _forward_oracle(activation, width, depth, x, y)
        if predictions.keys() != oracle.keys():
            raise RuntimeError("forward outputs differ from the scalar oracle")
        for name, expected in oracle.items():
            _check_close(predictions[name], expected, f"forward {name}")
        probes.append({"inputs": {"x": x, "y": y}, "predictions": predictions, "oracle": oracle})
    return {
        "case_id": f"nnvm-forward-{index:03d}",
        "status": "forward-verified",
        "activation": activation,
        "depth": depth,
        "width": width,
        "opcodes": sorted({step.op for function in module.functions for step in function.instructions}),
        "probes": probes,
    }

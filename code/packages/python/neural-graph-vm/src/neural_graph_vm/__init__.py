"""Reference Neural Graph VM compiler and scalar interpreter."""

from __future__ import annotations

import hashlib
import json
import math
import struct
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from math import exp, tanh
from types import MappingProxyType

from neural_network import NeuralGraph, NeuralNetwork

NeuralBytecodeOpcode = str


@dataclass(frozen=True)
class NeuralBytecodeInstruction:
    op: NeuralBytecodeOpcode
    dst: str | None = None
    input_name: str | None = None
    output_name: str | None = None
    edge_id: str | None = None
    value: float | None = None
    left: str | None = None
    right: str | None = None
    inputs: list[str] | None = None
    input: str | None = None
    activation: str | None = None
    source_node: str | None = None
    source_edge: str | None = None
    parameter_id: str | None = None


@dataclass(frozen=True)
class NeuralBytecodeFunction:
    id: str
    kind: str
    instructions: list[NeuralBytecodeInstruction]


@dataclass(frozen=True)
class NeuralBytecodeGraphEdge:
    id: str
    from_node: str
    to_node: str
    weight: float


@dataclass(frozen=True)
class NeuralBytecodeModule:
    magic: str
    version: int
    nodes: list[str]
    edges: list[NeuralBytecodeGraphEdge]
    functions: list[NeuralBytecodeFunction]
    parameter_bindings: tuple[NeuralBytecodeParameterBinding, ...] = ()
    model_id: str | None = None
    training_version: int | None = None


@dataclass(frozen=True)
class NeuralBytecodeParameterBinding:
    parameter_id: str
    role: str
    initial_value: float
    shape: str = "scalar"
    dtype: str = "float64"


@dataclass(frozen=True)
class NeuralTrainingState:
    model_id: str
    parameters: Mapping[str, float]
    gradient_buffers: Mapping[str, float]
    learning_rate: float
    sequence_id: str
    next_sample_index: int


_NN58_MAX_CURSOR = 2**31 - 1
_NN58_MAX_SNAPSHOT_BYTES = 4096


class NeuralGraphCompileError(ValueError):
    pass


def compile_neural_network_to_bytecode(network: NeuralNetwork) -> NeuralBytecodeModule:
    return compile_neural_graph_to_bytecode(network.graph)


def compile_neural_graph_to_bytecode(graph: NeuralGraph) -> NeuralBytecodeModule:
    order = graph.topological_sort()
    instructions: list[NeuralBytecodeInstruction] = []
    values: dict[str, str] = {}
    next_value_id = 0

    def allocate_value() -> str:
        nonlocal next_value_id
        value_id = f"v{next_value_id}"
        next_value_id += 1
        return value_id

    for node in order:
        properties = graph.node_properties(node)
        op = str(properties.get("nn.op", "weighted_sum"))

        if op == "input":
            dst = allocate_value()
            values[node] = dst
            instructions.append(NeuralBytecodeInstruction(
                "LOAD_INPUT",
                dst=dst,
                input_name=str(properties.get("nn.input", node)),
                source_node=node,
            ))
            continue

        if op == "constant":
            dst = allocate_value()
            values[node] = dst
            instructions.append(NeuralBytecodeInstruction(
                "LOAD_CONST",
                dst=dst,
                value=float(properties["nn.value"]),
                source_node=node,
            ))
            continue

        if op == "weighted_sum":
            terms: list[str] = []
            for edge in sorted(graph.incoming_edges(node), key=lambda item: item.id):
                source_value = values.get(edge.from_node)
                if source_value is None:
                    raise NeuralGraphCompileError(f"source node has no value: {edge.from_node}")
                weight_value = allocate_value()
                term_value = allocate_value()
                instructions.append(NeuralBytecodeInstruction(
                    "LOAD_EDGE_WEIGHT",
                    dst=weight_value,
                    edge_id=edge.id,
                    source_edge=edge.id,
                ))
                instructions.append(NeuralBytecodeInstruction(
                    "MUL",
                    dst=term_value,
                    left=source_value,
                    right=weight_value,
                    source_edge=edge.id,
                ))
                terms.append(term_value)
            dst = allocate_value()
            values[node] = dst
            instructions.append(NeuralBytecodeInstruction(
                "LOAD_CONST" if not terms else "ADD",
                dst=dst,
                value=0.0 if not terms else None,
                inputs=terms or None,
                source_node=node,
            ))
            continue

        if op == "activation":
            input_value = _single_input_value(graph, values, node)
            dst = allocate_value()
            values[node] = dst
            instructions.append(NeuralBytecodeInstruction(
                "ACTIVATE",
                dst=dst,
                input=input_value,
                activation=str(properties.get("nn.activation", "relu")),
                source_node=node,
            ))
            continue

        if op == "output":
            input_value = _single_input_value(graph, values, node)
            values[node] = input_value
            instructions.append(NeuralBytecodeInstruction(
                "STORE_OUTPUT",
                output_name=str(properties.get("nn.output", node)),
                input=input_value,
                source_node=node,
            ))
            continue

        raise NeuralGraphCompileError(f"unsupported neural graph op: {op}")

    return NeuralBytecodeModule(
        "CANN",
        0,
        graph.nodes(),
        [
            NeuralBytecodeGraphEdge(edge.id, edge.from_node, edge.to_node, edge.weight)
            for edge in graph.edges()
        ],
        [NeuralBytecodeFunction("forward", "forward", instructions)],
    )


def compile_neural_graph_to_training_bytecode(graph: NeuralGraph) -> NeuralBytecodeModule:
    """Compile only the NN58 scalar affine graph into executable train-step IR."""
    graph_properties = graph.graph_properties()
    if (set(graph_properties) - {"nn.version", "nn.name"} or
            graph_properties.get("nn.version") != "0" or
            ("nn.name" in graph_properties and not isinstance(graph_properties["nn.name"], str))):
        raise NeuralGraphCompileError("NN58 graph has unsupported graph properties")
    required_nodes = {"x", "one", "affine", "y"}
    if set(graph.nodes()) != required_nodes or len(graph.nodes()) != 4:
        raise NeuralGraphCompileError("NN58 requires exactly nodes x, one, affine, and y")
    expected_node_properties = {
        "x": {"nn.op": "input", "nn.input": "x"},
        "one": {"nn.op": "constant", "nn.value": 1.0},
        "affine": {"nn.op": "weighted_sum"},
        "y": {"nn.op": "output", "nn.output": "y"},
    }
    for node, expected in expected_node_properties.items():
        if graph.node_properties(node) != expected:
            raise NeuralGraphCompileError(f"NN58 node {node!r} has unsupported properties")
    if type(graph.node_properties("one")["nn.value"]) is not float:
        raise NeuralGraphCompileError("NN58 bias constant must be a binary64 float")
    if len(graph.edges()) != 3:
        raise NeuralGraphCompileError("NN58 requires exactly three edges")
    by_endpoints: dict[tuple[str, str], object] = {}
    for edge in graph.edges():
        pair = (edge.from_node, edge.to_node)
        if pair in by_endpoints:
            raise NeuralGraphCompileError("NN58 does not accept duplicate edges")
        by_endpoints[pair] = edge
    weight_edge = by_endpoints.get(("x", "affine"))
    bias_edge = by_endpoints.get(("one", "affine"))
    output_edge = by_endpoints.get(("affine", "y"))
    if weight_edge is None or bias_edge is None or output_edge is None:
        raise NeuralGraphCompileError("NN58 requires x/one to affine and affine to y edges")
    if type(output_edge.weight) is not float or graph.edge_properties(output_edge.id) != {"weight": 1.0}:
        raise NeuralGraphCompileError("NN58 output edge must be unit-weight and unannotated")

    bindings: list[NeuralBytecodeParameterBinding] = []
    seen_ids: set[str] = set()
    for role, edge in (("w", weight_edge), ("b", bias_edge)):
        properties = graph.edge_properties(edge.id)
        if set(properties) != {"weight", "nn.trainable", "nn.param"}:
            raise NeuralGraphCompileError("NN58 trainable edges have unsupported annotations")
        if properties["nn.trainable"] is not True:
            raise NeuralGraphCompileError("NN58 parameter edges must be trainable")
        parameter_id = properties["nn.param"]
        if (not isinstance(parameter_id, str) or not parameter_id or "\0" in parameter_id or
                len(parameter_id.encode("ascii", errors="ignore")) != len(parameter_id) or
                len(parameter_id.encode("ascii")) > 64):
            raise NeuralGraphCompileError("NN58 parameter IDs must be non-empty ASCII up to 64 bytes")
        if parameter_id in seen_ids:
            raise NeuralGraphCompileError("NN58 parameter IDs must be distinct")
        seen_ids.add(parameter_id)
        if type(edge.weight) is not float or not math.isfinite(edge.weight):
            raise NeuralGraphCompileError("NN58 initial values must be finite binary64 floats")
        bindings.append(NeuralBytecodeParameterBinding(parameter_id, role, edge.weight))

    hash_input = bytearray(b"NN58-model-v1\0")
    for binding in bindings:
        hash_input.extend(binding.role.encode("ascii"))
        hash_input.append(0)
        hash_input.extend(binding.parameter_id.encode("ascii"))
        hash_input.append(0)
        hash_input.extend(struct.pack(">d", binding.initial_value))
    model_id = hashlib.sha256(hash_input).hexdigest()

    instructions = _nn58_instruction_template(tuple(bindings))
    module_edges = [NeuralBytecodeGraphEdge(e.id, e.from_node, e.to_node, e.weight) for e in graph.edges()]
    return NeuralBytecodeModule(
        "CANN", 1, ["x", "one", "affine", "y"], module_edges,
        [NeuralBytecodeFunction("train_step", "training", instructions)],
        tuple(bindings), model_id, 1,
    )


def create_neural_training_state(
    module: NeuralBytecodeModule,
    *,
    learning_rate: float,
    sequence_id: str,
    parameter_values: Mapping[str, float] | None = None,
    gradient_buffers: Mapping[str, float] | None = None,
    next_sample_index: int = 0,
) -> NeuralTrainingState:
    _validate_nn58_module(module)
    _validate_float(learning_rate, "learning_rate")
    if learning_rate <= 0.0:
        raise ValueError("learning_rate must be positive")
    _validate_sequence_cursor(sequence_id, next_sample_index)
    ids = {binding.parameter_id for binding in module.parameter_bindings}
    defaults = {binding.parameter_id: binding.initial_value for binding in module.parameter_bindings}
    parameters = _copy_numeric_map(parameter_values if parameter_values is not None else defaults, ids, "parameters")
    gradients = _copy_numeric_map(
        gradient_buffers if gradient_buffers is not None else {key: 0.0 for key in ids},
        ids,
        "gradient_buffers",
    )
    return _make_training_state(module.model_id or "", parameters, gradients,
                                learning_rate, sequence_id, next_sample_index)


def run_neural_bytecode_training_step(
    module: NeuralBytecodeModule,
    state: NeuralTrainingState,
    *,
    x: float,
    target: float,
    sequence_id: str,
    sample_index: int,
    register_file: Callable[[], dict[str, float]] = dict,
) -> tuple[dict[str, object], NeuralTrainingState]:
    """Interpret one validated NN58 instruction stream and return a fresh state.

    ``register_file`` builds the empty scratch store that the interpreter's
    named values live in.  It is called only after every input has been
    validated, so a rejected step never creates one.  Each value is still
    checked for finiteness before it is stored.
    """
    _validate_nn58_module(module)
    if not isinstance(state, NeuralTrainingState) or state.model_id != module.model_id:
        raise ValueError("training state belongs to another model")
    _validate_sequence_cursor(state.sequence_id, state.next_sample_index)
    _validate_sequence_cursor(sequence_id, sample_index)
    _validate_float(x, "x")
    _validate_float(target, "target")
    if sequence_id != state.sequence_id or sample_index != state.next_sample_index:
        raise ValueError("sample cursor does not match training state")
    if sample_index >= _NN58_MAX_CURSOR:
        raise ValueError("terminal sample cursor cannot be advanced")
    _validate_float(state.learning_rate, "learning_rate")
    ids = {binding.parameter_id for binding in module.parameter_bindings}
    parameters = _copy_numeric_map(state.parameters, ids, "parameters")
    gradients = _copy_numeric_map(state.gradient_buffers, ids, "gradient_buffers")
    if state.learning_rate <= 0.0:
        raise ValueError("learning_rate must be positive")

    function = next((fn for fn in module.functions if fn.kind == "training"), None)
    if function is None:
        raise ValueError("NN58 module has no training function")
    values = register_file()
    outputs, current_gradients, accumulated, parameters = _interpret_training(
        function.instructions, values, parameters, gradients,
        x=x, target=target, learning_rate=state.learning_rate,
    )
    # The register file is injected, so what it hands back is checked again
    # before it leaves the VM.
    prediction, loss = outputs["y"], values["loss"]
    if any(type(v) is not float or not math.isfinite(v) for v in (prediction, loss)):
        raise ArithmeticError("NN58 register file returned a non-finite result")
    next_state = _make_training_state(
        module.model_id or "", parameters, {key: 0.0 for key in ids},
        state.learning_rate, state.sequence_id, sample_index + 1,
    )
    return {
        "prediction": prediction,
        "loss": loss,
        "current_gradients": dict(current_gradients),
        "accumulated_gradients": dict(accumulated),
    }, next_state


def _interpret_training(
    instructions: list[NeuralBytecodeInstruction],
    values: dict[str, float],
    parameters: dict[str, float],
    gradients: Mapping[str, float],
    *,
    x: float,
    target: float,
    learning_rate: float,
) -> tuple[dict[str, float], dict[str, float], dict[str, float], dict[str, float]]:
    """Execute an instruction stream; return outputs, gradients and parameters.

    This is the arithmetic only.  It trusts nothing about where the stream came
    from and checks nothing about it either: admission (model identity, the
    exact instruction template) belongs to ``_validate_nn58_module``, which the
    public entry point runs first.
    """
    ids = set(parameters)
    outputs: dict[str, float] = {}
    current_gradients: dict[str, float] = {}
    accumulated: dict[str, float] = {}
    candidates: dict[str, float] = {}
    tape: dict[str, float] = {}

    def read(slot: str | None) -> float:
        if slot is None or slot not in values:
            raise ValueError(f"missing VM value {slot!r}")
        return values[slot]

    for instruction in instructions:
        op = instruction.op
        if op == "LOAD_INPUT":
            _write_finite(values, _require_dst(instruction), x)
        elif op == "LOAD_TARGET":
            _write_finite(values, _require_dst(instruction), target)
        elif op == "LOAD_PARAM":
            if instruction.parameter_id not in parameters:
                raise ValueError("LOAD_PARAM references an unknown parameter")
            _write_finite(values, _require_dst(instruction), parameters[instruction.parameter_id])
        elif op == "MUL":
            _write_finite(values, _require_dst(instruction), read(instruction.left) * read(instruction.right))
        elif op == "ADD":
            _write_finite(values, _require_dst(instruction), read(instruction.left) + read(instruction.right))
        elif op == "SUB":
            _write_finite(values, _require_dst(instruction), read(instruction.left) - read(instruction.right))
        elif op == "STORE_OUTPUT":
            outputs[instruction.output_name or "y"] = read(instruction.input)
        elif op == "MSE":
            residual = read(instruction.input)
            _write_finite(values, _require_dst(instruction), residual * residual)
        elif op == "SAVE_TAPE":
            for slot in instruction.inputs or []:
                tape[slot] = read(slot)
        elif op == "GRAD_SEED":
            if instruction.input not in tape:
                raise ValueError("GRAD_SEED reads a value absent from the tape")
            _write_finite(values, _require_dst(instruction), 2.0 * tape[instruction.input])
        elif op == "GRAD_OP":
            parameter_id = instruction.parameter_id
            if parameter_id not in parameters:
                raise ValueError("GRAD_OP references an unknown parameter")
            if instruction.left is None or instruction.left not in values:
                raise ValueError("GRAD_OP reads an unavailable gradient")
            if instruction.right is None:
                gradient = values[instruction.left]
            else:
                if instruction.right not in tape:
                    raise ValueError("GRAD_OP reads a value absent from the tape")
                gradient = values[instruction.left] * tape[instruction.right]
            _write_finite(values, _require_dst(instruction), gradient)
            current_gradients[parameter_id] = gradient
        elif op == "ACCUM_GRAD":
            parameter_id = instruction.parameter_id
            if parameter_id not in gradients:
                raise ValueError("ACCUM_GRAD references an unknown parameter")
            total = gradients[parameter_id] + read(instruction.input)
            _write_finite(values, _require_dst(instruction), total)
            accumulated[parameter_id] = total
        elif op == "PREPARE_SGD":
            parameter_id = instruction.parameter_id
            if parameter_id not in parameters or parameter_id not in accumulated:
                raise ValueError("PREPARE_SGD references an unknown parameter or gradient")
            delta = learning_rate * read(instruction.input)
            _require_finite(delta, "SGD update product")
            candidate = parameters[parameter_id] - delta
            _write_finite(values, _require_dst(instruction), candidate)
            candidates[parameter_id] = candidate
        elif op == "APPLY_SGD":
            if set(candidates) != ids:
                raise ValueError("APPLY_SGD requires all parameter candidates")
            parameters = dict(candidates)
        else:
            raise ValueError(f"unsupported NN58 instruction: {op}")

    if set(candidates) != ids or set(current_gradients) != ids or set(accumulated) != ids:
        raise ValueError("NN58 instruction stream did not update every parameter")
    return outputs, current_gradients, accumulated, parameters


def serialize_neural_training_state(module: NeuralBytecodeModule, state: NeuralTrainingState) -> str:
    _validate_nn58_module(module)
    if not isinstance(state, NeuralTrainingState) or state.model_id != module.model_id:
        raise ValueError("training state belongs to another model")
    ids = sorted(binding.parameter_id for binding in module.parameter_bindings)
    parameters = _copy_numeric_map(state.parameters, set(ids), "parameters")
    gradients = _copy_numeric_map(state.gradient_buffers, set(ids), "gradient_buffers")
    if any(value != 0.0 for value in gradients.values()):
        raise ValueError("only completed-step states can be serialized")
    _validate_float(state.learning_rate, "learning_rate")
    if state.learning_rate <= 0.0:
        raise ValueError("learning_rate must be positive")
    _validate_sequence_cursor(state.sequence_id, state.next_sample_index)
    document = {
        "format": "NN58-v1",
        "model_id": state.model_id,
        "learning_rate": state.learning_rate,
        "sequence_id": state.sequence_id,
        "next_sample_index": state.next_sample_index,
        "parameters": {key: parameters[key] for key in ids},
        "gradient_buffers": {key: gradients[key] for key in ids},
    }
    encoded = json.dumps(document, ensure_ascii=True, allow_nan=False, separators=(",", ":"))
    if len(encoded.encode("utf-8")) > _NN58_MAX_SNAPSHOT_BYTES:
        raise ValueError("snapshot exceeds NN58 size limit")
    return encoded


def restore_neural_training_state(module: NeuralBytecodeModule, snapshot: str) -> NeuralTrainingState:
    _validate_nn58_module(module)
    if not isinstance(snapshot, str) or len(snapshot.encode("utf-8")) > _NN58_MAX_SNAPSHOT_BYTES:
        raise ValueError("snapshot must be bounded UTF-8 JSON text")

    def reject_constant(value: str) -> None:
        raise ValueError(f"non-standard JSON constant: {value}")

    def unique_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
        result: dict[str, object] = {}
        for key, value in pairs:
            if key in result:
                raise ValueError(f"duplicate JSON key: {key}")
            result[key] = value
        return result

    document = json.loads(snapshot, parse_float=float, parse_int=int,
                          parse_constant=reject_constant, object_pairs_hook=unique_keys)
    expected = {"format", "model_id", "learning_rate", "sequence_id", "next_sample_index",
                "parameters", "gradient_buffers"}
    if type(document) is not dict or set(document) != expected:
        raise ValueError("snapshot keys do not match NN58 schema")
    if document["format"] != "NN58-v1" or document["model_id"] != module.model_id:
        raise ValueError("snapshot format or model identity mismatch")
    learning_rate = document["learning_rate"]
    if type(learning_rate) is not float:
        raise ValueError("learning_rate must use a JSON decimal/exponent token")
    _validate_float(learning_rate, "learning_rate")
    if learning_rate <= 0.0:
        raise ValueError("learning_rate must be positive")
    index = document["next_sample_index"]
    if type(index) is not int:
        raise ValueError("next_sample_index must use an integer JSON token")
    sequence_id = document["sequence_id"]
    _validate_sequence_cursor(sequence_id, index)
    ids = {binding.parameter_id for binding in module.parameter_bindings}
    parameters = _copy_numeric_map(document["parameters"], ids, "parameters")
    gradients = _copy_numeric_map(document["gradient_buffers"], ids, "gradient_buffers")
    if any(value != 0.0 for value in gradients.values()):
        raise ValueError("snapshot gradient buffers must be zero")
    return _make_training_state(module.model_id or "", parameters, gradients,
                                learning_rate, sequence_id, index)


def _validate_nn58_module(module: NeuralBytecodeModule) -> None:
    if (not isinstance(module, NeuralBytecodeModule) or module.training_version != 1 or
            module.magic != "CANN" or module.version != 1 or module.model_id is None or
            len(module.parameter_bindings) != 2):
        raise ValueError("operation requires an NN58 training module")
    if any(type(binding.parameter_id) is not str or not binding.parameter_id or
           "\0" in binding.parameter_id or
           len(binding.parameter_id.encode("ascii", errors="ignore")) != len(binding.parameter_id) or
           len(binding.parameter_id.encode("ascii")) > 64
           for binding in module.parameter_bindings):
        raise ValueError("malformed NN58 parameter ID")
    ids = [binding.parameter_id for binding in module.parameter_bindings]
    roles = [binding.role for binding in module.parameter_bindings]
    if len(set(ids)) != 2 or roles != ["w", "b"]:
        raise ValueError("malformed NN58 parameter bindings")
    for binding in module.parameter_bindings:
        _validate_float(binding.initial_value, "initial parameter")
        if binding.shape != "scalar" or binding.dtype != "float64":
            raise ValueError("unsupported NN58 parameter shape or dtype")
    hash_input = bytearray(b"NN58-model-v1\0")
    for binding in module.parameter_bindings:
        hash_input.extend(binding.role.encode("ascii"))
        hash_input.append(0)
        hash_input.extend(binding.parameter_id.encode("ascii"))
        hash_input.append(0)
        hash_input.extend(struct.pack(">d", binding.initial_value))
    if hashlib.sha256(hash_input).hexdigest() != module.model_id:
        raise ValueError("NN58 model identity does not match parameter bindings")
    function = next((fn for fn in module.functions if fn.kind == "training"), None)
    expected_ops = [
        "LOAD_INPUT", "LOAD_PARAM", "MUL", "LOAD_PARAM", "ADD", "STORE_OUTPUT",
        "LOAD_TARGET", "SUB", "MSE", "SAVE_TAPE", "GRAD_SEED", "GRAD_OP", "GRAD_OP",
        "ACCUM_GRAD", "ACCUM_GRAD", "PREPARE_SGD", "PREPARE_SGD", "APPLY_SGD",
    ]
    if (function is None or [item.op for item in function.instructions] != expected_ops or
            function.instructions != _nn58_instruction_template(module.parameter_bindings)):
        raise ValueError("malformed NN58 instruction stream")
    if module.functions.count(function) != 1 or len(module.functions) != 1:
        raise ValueError("NN58 module must have exactly one training function")


def _nn58_instruction_template(
    bindings: tuple[NeuralBytecodeParameterBinding, ...],
) -> list[NeuralBytecodeInstruction]:
    weight_id, bias_id = bindings[0].parameter_id, bindings[1].parameter_id
    return [
        NeuralBytecodeInstruction("LOAD_INPUT", dst="x", input_name="x", source_node="x"),
        NeuralBytecodeInstruction("LOAD_PARAM", dst="w", parameter_id=weight_id),
        NeuralBytecodeInstruction("MUL", dst="wx", left="w", right="x"),
        NeuralBytecodeInstruction("LOAD_PARAM", dst="b", parameter_id=bias_id),
        NeuralBytecodeInstruction("ADD", dst="prediction", left="wx", right="b"),
        NeuralBytecodeInstruction("STORE_OUTPUT", output_name="y", input="prediction", source_node="y"),
        NeuralBytecodeInstruction("LOAD_TARGET", dst="target", input_name="target"),
        NeuralBytecodeInstruction("SUB", dst="residual", left="prediction", right="target"),
        NeuralBytecodeInstruction("MSE", dst="loss", input="residual"),
        NeuralBytecodeInstruction("SAVE_TAPE", inputs=["x", "w", "b", "residual"]),
        NeuralBytecodeInstruction("GRAD_SEED", dst="g_residual", input="residual"),
        NeuralBytecodeInstruction("GRAD_OP", dst="g_weight", left="g_residual", right="x",
                                  parameter_id=weight_id),
        NeuralBytecodeInstruction("GRAD_OP", dst="g_bias", left="g_residual", parameter_id=bias_id),
        NeuralBytecodeInstruction("ACCUM_GRAD", dst="acc_weight", input="g_weight", parameter_id=weight_id),
        NeuralBytecodeInstruction("ACCUM_GRAD", dst="acc_bias", input="g_bias", parameter_id=bias_id),
        NeuralBytecodeInstruction("PREPARE_SGD", dst="next_weight", input="acc_weight", parameter_id=weight_id),
        NeuralBytecodeInstruction("PREPARE_SGD", dst="next_bias", input="acc_bias", parameter_id=bias_id),
        NeuralBytecodeInstruction("APPLY_SGD", inputs=["next_weight", "next_bias"]),
    ]


def _validate_float(value: object, label: str) -> None:
    if type(value) is not float or not math.isfinite(value):
        raise ValueError(f"{label} must be a finite binary64 float")


def _require_finite(value: float, label: str) -> None:
    if not math.isfinite(value):
        raise ArithmeticError(f"non-finite {label}")


def _write_finite(values: dict[str, float], name: str, value: float) -> None:
    _require_finite(value, f"VM value {name}")
    values[name] = value


def _copy_numeric_map(source: Mapping[str, float], ids: set[str], label: str) -> dict[str, float]:
    if not isinstance(source, Mapping) or set(source) != ids:
        raise ValueError(f"{label} must contain exactly the compiled parameter IDs")
    copied: dict[str, float] = {}
    for key in ids:
        _validate_float(source[key], f"{label}[{key}]")
        copied[key] = source[key]
    return copied


def _validate_sequence_cursor(sequence_id: object, index: object) -> None:
    if (not isinstance(sequence_id, str) or not sequence_id or "\0" in sequence_id or
            len(sequence_id.encode("ascii", errors="ignore")) != len(sequence_id) or
            len(sequence_id.encode("ascii")) > 64):
        raise ValueError("sequence_id must be non-empty ASCII up to 64 bytes")
    if type(index) is not int or index < 0 or index > _NN58_MAX_CURSOR:
        raise ValueError("sample index must be an integer in the NN58 cursor range")


def _make_training_state(
    model_id: str,
    parameters: Mapping[str, float],
    gradients: Mapping[str, float],
    learning_rate: float,
    sequence_id: str,
    index: int,
) -> NeuralTrainingState:
    return NeuralTrainingState(model_id, MappingProxyType(dict(parameters)),
                               MappingProxyType(dict(gradients)), learning_rate,
                               sequence_id, index)


def run_neural_bytecode_forward(module: NeuralBytecodeModule, inputs: dict[str, float]) -> dict[str, float]:
    if module.training_version is not None:
        raise ValueError("training modules require an explicit parameter-state executor")
    forward = next((fn for fn in module.functions if fn.kind == "forward"), None)
    if forward is None:
        raise ValueError("neural bytecode module has no forward function")

    values: dict[str, float] = {}
    edge_weights = {edge.id: edge.weight for edge in module.edges}
    outputs: dict[str, float] = {}

    def read(value_id: str | None) -> float:
        if value_id is None or value_id not in values:
            raise ValueError(f"missing value: {value_id or '<undefined>'}")
        return values[value_id]

    for instruction in forward.instructions:
        if instruction.op == "LOAD_INPUT":
            input_name = instruction.input_name
            if input_name is None or input_name not in inputs:
                raise ValueError(f"missing input: {input_name or '<undefined>'}")
            values[_require_dst(instruction)] = inputs[input_name]
        elif instruction.op == "LOAD_CONST":
            values[_require_dst(instruction)] = instruction.value or 0.0
        elif instruction.op == "LOAD_EDGE_WEIGHT":
            values[_require_dst(instruction)] = edge_weights.get(instruction.edge_id or "", 1.0)
        elif instruction.op == "MUL":
            values[_require_dst(instruction)] = read(instruction.left) * read(instruction.right)
        elif instruction.op == "ADD":
            values[_require_dst(instruction)] = sum(read(value_id) for value_id in instruction.inputs or [])
        elif instruction.op == "ACTIVATE":
            values[_require_dst(instruction)] = apply_neural_activation(
                read(instruction.input),
                instruction.activation or "relu",
            )
        elif instruction.op == "STORE_OUTPUT":
            outputs[instruction.output_name or "output"] = read(instruction.input)
    return outputs


def apply_neural_activation(value: float, activation: str) -> float:
    if activation == "relu":
        return max(0.0, value)
    if activation == "sigmoid":
        clamped = max(-500.0, min(500.0, value))
        return 1.0 / (1.0 + exp(-clamped))
    if activation == "tanh":
        return tanh(value)
    if activation == "none":
        return value
    return value


def _single_input_value(graph: NeuralGraph, values: dict[str, str], node: str) -> str:
    incoming = sorted(graph.incoming_edges(node), key=lambda item: item.id)
    if len(incoming) != 1:
        raise NeuralGraphCompileError(f"expected exactly one input edge for {node}")
    value = values.get(incoming[0].from_node)
    if value is None:
        raise NeuralGraphCompileError(f"source node has no value: {incoming[0].from_node}")
    return value


def _require_dst(instruction: NeuralBytecodeInstruction) -> str:
    if instruction.dst is None:
        raise ValueError(f"instruction {instruction.op} is missing dst")
    return instruction.dst

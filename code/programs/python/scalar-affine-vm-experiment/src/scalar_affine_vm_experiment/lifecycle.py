"""Bounded NN59 lifecycle logic for the fixed scalar-affine experiment.

Think of the lifecycle as three gates: admit exact bytes, advance one VM cursor,
then describe the frozen result. This module owns none of the host services.
The CLI supplies bytes, and receives bytes to publish. Dataset membership is
fixed before scheduling; only the four training rows can reach a training call.
"""

from __future__ import annotations

import hashlib
import json
import math
import re
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from multi_directed_graph import MultiDirectedGraph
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


@dataclass(frozen=True, slots=True)
class VmOperations:
    """The three VM operations that an NN59 invocation may observe."""

    compile_forward: Callable[[MultiDirectedGraph[str]], NeuralBytecodeModule]
    training_step: Callable[..., tuple[dict[str, float], NeuralTrainingState]]
    forward: Callable[[NeuralBytecodeModule, dict[str, float]], dict[str, float]]


DEFAULT_VM_OPERATIONS = VmOperations(
    compile_forward=compile_neural_graph_to_bytecode,
    training_step=run_neural_bytecode_training_step,
    forward=run_neural_bytecode_forward,
)

DATASET_ID = "scalar-threshold-v1"
GENERATOR_ID = "scalar-threshold-generator-v1"
EXECUTOR_ID = "neural-graph-vm/python-cpu-reference/NN58-v1"
MAX_INPUT = 4096
MAX_CHECKPOINT = 32768
MAX_RECEIPT = 32768
MAX_BUNDLE = 16384
TRAIN_ROWS = (
    ("train-neg-2", -2, -1),
    ("train-neg-1", -1, -1),
    ("train-pos-1", 1, 1),
    ("train-pos-2", 2, 1),
)
VALIDATION_ROWS = (("validation-neg-3", -3, -1), ("validation-pos-3", 3, 1))
TEST_ROWS = (("test-neg-4", -4, -1), ("test-pos-4", 4, 1))
ALL_ROWS = (
    *((row_id, "train", x, target) for row_id, x, target in TRAIN_ROWS),
    *((row_id, "validation", x, target) for row_id, x, target in VALIDATION_ROWS),
    *((row_id, "test", x, target) for row_id, x, target in TEST_ROWS),
)


class ContractError(ValueError):
    """Input or state violates the bounded NN59 contract."""


def _float_token(token: str) -> float:
    if len(token.encode("ascii")) > 24:
        raise ContractError("numeric token exceeds 24 bytes")
    value = float(token)
    if not math.isfinite(value):
        raise ContractError("non-finite number")
    return value


def _int_token(token: str) -> int:
    if len(token.encode("ascii")) > 24:
        raise ContractError("numeric token exceeds 24 bytes")
    return int(token)


def _reject_constant(token: str) -> None:
    raise ContractError(f"non-standard JSON number {token}")


def _unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    if len(pairs) > 32:
        raise ContractError("JSON object exceeds 32-field limit")
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ContractError(f"duplicate JSON key {key}")
        result[key] = value
    return result


def _check_json_depth(text: str) -> None:
    # Scan structural delimiters before recursive JSON decoding. Delimiters
    # inside a quoted string are data, and an escaped quote does not end it.
    depth = 0
    in_string = False
    escaped = False
    for character in text:
        if in_string:
            if escaped:
                escaped = False
            elif character == "\\":
                escaped = True
            elif character == '"':
                in_string = False
            continue
        if character == '"':
            in_string = True
        elif character in "[{":
            depth += 1
            if depth > 6:
                raise ContractError("JSON nesting exceeds six levels")
        elif character in "]}":
            depth -= 1
            if depth < 0:
                raise ContractError("unbalanced JSON structure")
    if in_string or depth != 0:
        raise ContractError("unterminated JSON structure")


def _validate_json_shape(value: Any, depth: int = 1, *, allow_snapshot_string: bool = False) -> None:
    if depth > 6:
        raise ContractError("JSON nesting exceeds six levels")
    if type(value) is str:
        maximum = 4096 if allow_snapshot_string else 128
        if len(value.encode("utf-8")) > maximum:
            raise ContractError("JSON string exceeds its byte limit")
    elif type(value) is list:
        for child in value:
            _validate_json_shape(child, depth + 1)
    elif type(value) is dict:
        if len(value) > 32:
            raise ContractError("JSON object exceeds 32-field limit")
        for key, child in value.items():
            if len(key.encode("utf-8")) > 128:
                raise ContractError("JSON key exceeds 128-byte limit")
            _validate_json_shape(child, depth + 1, allow_snapshot_string=key == "state_snapshot_utf8")


def parse_json_bytes(data: bytes, limit: int = MAX_INPUT) -> Any:
    if type(data) is not bytes or len(data) > limit:
        raise ContractError("JSON input is oversized or not bytes")
    try:
        text = data.decode("utf-8", errors="strict")
        _check_json_depth(text)
        value = json.loads(
            text,
            parse_float=_float_token,
            parse_int=_int_token,
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
        )
        _validate_json_shape(value)
        return value
    except (UnicodeDecodeError, json.JSONDecodeError, ValueError) as exc:
        raise ContractError(f"invalid JSON input: {exc}") from exc


def compact_bytes(value: Any) -> bytes:
    try:
        return json.dumps(value, ensure_ascii=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
    except (TypeError, ValueError) as exc:
        raise ContractError(f"cannot serialize bounded JSON: {exc}") from exc


def _keys(value: Any, expected: tuple[str, ...], label: str) -> dict[str, Any]:
    if type(value) is not dict or tuple(value) != expected:
        raise ContractError(f"{label} must have exact ordered keys {expected}")
    return value


def _parse_canonical_json(data: bytes, limit: int, label: str) -> Any:
    # Parsing validates values; re-encoding additionally fixes token spelling,
    # whitespace and escaping. Ordered-key checks enforce each schema afterward.
    value = parse_json_bytes(data, limit)
    if compact_bytes(value) != data:
        raise ContractError(f"{label} must use the exact compact JSON encoding")
    return value


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _require_sha(value: object, expected: str | None = None) -> str:
    if type(value) is not str or re.fullmatch(r"[0-9a-f]{64}", value) is None:
        raise ContractError("invalid lowercase SHA-256")
    if expected is not None and value != expected:
        raise ContractError("SHA-256 mismatch")
    return value


def expected_dataset_bytes() -> bytes:
    return b"".join(compact_bytes({"id": row_id, "partition": partition, "x": x, "target": target}) + b"\n" for row_id, partition, x, target in ALL_ROWS)


def validate_context(raw: bytes) -> dict[str, Any]:
    if len(raw) > MAX_INPUT:
        raise ContractError("context exceeds 4096 bytes")
    context = _keys(
        _parse_canonical_json(raw, MAX_INPUT, "context"),
        ("format", "run_id", "source_revision", "source_files", "runtime", "packages", "platform"),
        "context",
    )
    if context["format"] != "NN59-context-v1":
        raise ContractError("unsupported context format")
    if type(context["run_id"]) is not str or re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", context["run_id"]) is None:
        raise ContractError("invalid run ID")
    if type(context["source_revision"]) is not str or re.fullmatch(r"[0-9a-f]{40}", context["source_revision"]) is None:
        raise ContractError("invalid source revision")
    files = context["source_files"]
    if type(files) is not list or not 1 <= len(files) <= 16:
        raise ContractError("invalid source file list")
    last = ""
    for item in files:
        _keys(item, ("path", "sha256"), "source file")
        path = item["path"]
        if type(path) is not str or not path.isascii() or len(path.encode()) > 128 or path <= last:
            raise ContractError("source files must be sorted unique ASCII paths")
        if "\\" in path or any(part in {"", ".", ".."} for part in path.split("/")):
            raise ContractError("invalid source path")
        last = path
        _require_sha(item["sha256"])
    required = {
        "code/datasets/scalar-threshold-v1/generate.py",
        "code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py",
        "code/packages/python/neural-network/src/neural_network/__init__.py",
        "code/packages/python/multi-directed-graph/src/multi_directed_graph/__init__.py",
        "code/packages/python/multi-directed-graph/src/multi_directed_graph/multi_directed_graph.py",
        *(
            "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/" + name
            for name in ("__init__.py", "__main__.py", "cli.py", "lifecycle.py")
        ),
    }
    if not required.issubset({item["path"] for item in files}):
        raise ContractError("context omits required identity paths")
    for name, maximum in (("runtime", 32), ("platform", 64)):
        if type(context[name]) is not str or not context[name].isascii() or len(context[name].encode()) > maximum:
            raise ContractError(f"invalid context {name}")
    packages = context["packages"]
    if type(packages) is not list or not 1 <= len(packages) <= 8:
        raise ContractError("invalid package list")
    prior = ""
    for package in packages:
        _keys(package, ("name", "version"), "package")
        if type(package["name"]) is not str or not package["name"].isascii() or package["name"] <= prior or len(package["name"].encode()) > 48:
            raise ContractError("packages must be sorted by unique name")
        if type(package["version"]) is not str or not package["version"].isascii() or len(package["version"].encode()) > 32:
            raise ContractError("invalid package version")
        prior = package["name"]
    return context


def _load_dataset(raw: bytes) -> list[dict[str, Any]]:
    if len(raw) > MAX_INPUT or raw != expected_dataset_bytes():
        raise ContractError("dataset bytes do not match the fixed fixture")
    rows: list[dict[str, Any]] = []
    for line in raw.splitlines(keepends=True):
        if len(line) > 128 or not line.endswith(b"\n"):
            raise ContractError("invalid dataset line bound")
        item = _keys(parse_json_bytes(line[:-1], 128), ("id", "partition", "x", "target"), "dataset row")
        rows.append(item)
    if len(rows) != 8:
        raise ContractError("dataset must have eight rows")
    return rows


def _load_config(raw: bytes, dataset_raw: bytes, graph_raw: bytes) -> dict[str, Any]:
    config = _keys(
        _parse_canonical_json(raw, MAX_INPUT, "config"),
        ("format", "dataset_id", "dataset_sha256", "graph_sha256", "learning_rate", "epochs", "steps_per_epoch", "schedule_version", "acceptance"),
        "config",
    )
    _keys(config["acceptance"], ("test_accuracy", "minimum_accuracy_delta"), "acceptance")
    if (
        config["format"] != "NN59-config-v1"
        or config["dataset_id"] != DATASET_ID
        or config["dataset_sha256"] != _sha(dataset_raw)
        or config["graph_sha256"] != _sha(graph_raw)
        or type(config["learning_rate"]) is not float
        or config["learning_rate"] != 0.01
        or type(config["epochs"]) is not int
        or config["epochs"] != 100
        or type(config["steps_per_epoch"]) is not int
        or config["steps_per_epoch"] != 4
        or config["schedule_version"] != "train-order-v1"
        or type(config["acceptance"]["test_accuracy"]) is not float
        or config["acceptance"]["test_accuracy"] != 1.0
        or type(config["acceptance"]["minimum_accuracy_delta"]) is not float
        or config["acceptance"]["minimum_accuracy_delta"] != 0.25
    ):
        raise ContractError("unsupported configuration or digest mismatch")
    return config


def _load_graph(raw: bytes) -> tuple[MultiDirectedGraph[str], dict[str, Any]]:
    doc = _keys(_parse_canonical_json(raw, MAX_INPUT, "graph"), ("format", "nodes", "edges"), "graph")
    if doc["format"] != "NN58-graph-v1" or type(doc["nodes"]) is not list or type(doc["edges"]) is not list:
        raise ContractError("invalid graph header")
    expected_nodes = (
        ("x", {"nn.op": "input", "nn.input": "x"}),
        ("one", {"nn.op": "constant", "nn.value": 1.0}),
        ("affine", {"nn.op": "weighted_sum"}),
        ("y", {"nn.op": "output", "nn.output": "y"}),
    )
    if len(doc["nodes"]) != 4:
        raise ContractError("graph must have four nodes")
    graph: MultiDirectedGraph[str] = MultiDirectedGraph()
    graph.set_graph_property("nn.version", "0")
    for item, (node_id, node_annotations) in zip(doc["nodes"], expected_nodes, strict=True):
        _keys(item, ("id", "annotations"), "graph node")
        if item["id"] != node_id or compact_bytes(item["annotations"]) != compact_bytes(node_annotations):
            raise ContractError("graph node differs from admitted template")
        graph.add_node(node_id, node_annotations)
    expected_edges = (
        ("x", "affine", 0.0, {"nn.trainable": True, "nn.param": "weight"}),
        ("one", "affine", 0.0, {"nn.trainable": True, "nn.param": "bias"}),
        ("affine", "y", 1.0, {}),
    )
    if len(doc["edges"]) != 3:
        raise ContractError("graph must have three edges")
    for index, item in enumerate(doc["edges"]):
        _keys(item, ("from", "to", "weight", "annotations"), "graph edge")
        source, target, expected_weight, edge_annotations = expected_edges[index]
        if (
            item["from"] != source
            or item["to"] != target
            or type(item["weight"]) is not float
            or item["weight"] != expected_weight
            or compact_bytes(item["annotations"]) != compact_bytes(edge_annotations)
        ):
            raise ContractError("graph edge differs from admitted template")
        if index == 2 and item["weight"] != 1.0:
            raise ContractError("output edge must have unit weight")
        edge_id = ("00-weight", "01-bias", "02-output")[index]
        graph.add_edge(source, target, item["weight"], edge_annotations, edge_id)
    return graph, doc


def _trace(module: NeuralBytecodeModule) -> bytes:
    fields = (
        "op",
        "dst",
        "input_name",
        "output_name",
        "edge_id",
        "value",
        "left",
        "right",
        "inputs",
        "input",
        "activation",
        "source_node",
        "source_edge",
        "parameter_id",
    )
    fn = next(function for function in module.functions if function.kind == "training")
    document = {
        "format": "NN59-trace-v1",
        "executor_id": EXECUTOR_ID,
        "model_id": module.model_id,
        "parameter_ids": [binding.parameter_id for binding in module.parameter_bindings],
        "instruction_count": len(fn.instructions),
        "instructions": [{name: (getattr(instruction, name) if name != "op" else instruction.op) for name in fields} for instruction in fn.instructions],
    }
    return compact_bytes(document)


def _sequence_id(dataset_hash: str, config_hash: str) -> str:
    payload = b"NN59-sequence-v1\0" + bytes.fromhex(dataset_hash) + bytes.fromhex(config_hash) + b"train-order-v1"
    return "nn59-" + hashlib.sha256(payload).hexdigest()[:24]


def _scheduled_row(rows: tuple[tuple[str, int, int], ...], cursor: int) -> tuple[str, int, int]:
    if len(rows) != 4 or type(cursor) is not int or not 0 <= cursor < 400:
        raise ContractError("scheduler cursor or train partition is out of bounds")
    return rows[cursor % 4]


def _make_projection(
    module: NeuralBytecodeModule,
    state: NeuralTrainingState,
    *,
    vm_operations: VmOperations = DEFAULT_VM_OPERATIONS,
) -> NeuralBytecodeModule:
    # Parameter order is not parameter meaning. Resolve the admitted IDs/roles,
    # then copy values into a fresh forward-only graph. The original training
    # graph/model provenance stays separate from this derived module.
    params = state.parameters
    bindings = {binding.parameter_id: binding for binding in module.parameter_bindings}
    if set(bindings) != {"weight", "bias"} or bindings["weight"].role != "w" or bindings["bias"].role != "b":
        raise ContractError("training parameter roles are not the admitted affine roles")
    if set(params) != {"weight", "bias"} or any(type(value) is not float or not math.isfinite(value) for value in params.values()):
        raise ContractError("invalid restored parameter values")
    graph: MultiDirectedGraph[str] = MultiDirectedGraph()
    graph.set_graph_property("nn.version", "0")
    graph.add_node("x", {"nn.op": "input", "nn.input": "x"})
    graph.add_node("one", {"nn.op": "constant", "nn.value": 1.0})
    graph.add_node("affine", {"nn.op": "weighted_sum"})
    graph.add_node("y", {"nn.op": "output", "nn.output": "y"})
    graph.add_edge("x", "affine", params["weight"], {}, "00-weight")
    graph.add_edge("one", "affine", params["bias"], {}, "01-bias")
    graph.add_edge("affine", "y", 1.0, {}, "02-output")
    projection = vm_operations.compile_forward(graph)
    opcodes = [instruction.op for function in projection.functions for instruction in function.instructions]
    if opcodes != ["LOAD_CONST", "LOAD_INPUT", "LOAD_EDGE_WEIGHT", "MUL", "LOAD_EDGE_WEIGHT", "MUL", "ADD", "STORE_OUTPUT"]:
        raise ContractError("forward compiler returned an unexpected projection program")
    if projection.version != 0 or projection.model_id is not None or projection.training_version is not None:
        raise ContractError("forward projection must remain unbound forward-only bytecode")
    return projection


def _scores(
    module: NeuralBytecodeModule,
    state: NeuralTrainingState,
    rows: list[tuple[str, int, int]],
    *,
    vm_operations: VmOperations = DEFAULT_VM_OPERATIONS,
) -> list[float]:
    projection = _make_projection(module, state, vm_operations=vm_operations)
    results: list[float] = []
    for _, x, _ in rows:
        if type(x) is not int or x == 0 or not -4 <= x <= 4:
            raise ContractError("invalid inference input")
        output = vm_operations.forward(projection, {"x": float(x)})
        if type(output) is not dict or tuple(output) != ("y",) or type(output["y"]) is not float or not math.isfinite(output["y"]):
            raise ContractError("forward VM produced invalid output")
        results.append(output["y"])
    return results


def _metrics(rows: list[tuple[str, int, int]], scores: list[float]) -> dict[str, Any]:
    if len(rows) != len(scores) or not rows:
        raise ContractError("metric rows and scores differ")
    squared_sum = 0.0
    tn = fp = fn = tp = 0
    for (_, _, target), score in zip(rows, scores, strict=True):
        if type(score) is not float or not math.isfinite(score):
            raise ContractError("score is non-finite")
        try:
            squared_sum += (score - target) ** 2
        except OverflowError:
            raise ContractError("derived metric is non-finite") from None
        if not math.isfinite(squared_sum):
            raise ContractError("derived metric is non-finite")
        prediction = 1 if score >= 0.0 else -1
        if target == -1 and prediction == -1:
            tn += 1
        elif target == -1:
            fp += 1
        elif prediction == -1:
            fn += 1
        else:
            tp += 1
    count = len(rows)
    return {
        "row_count": count,
        "mean_squared_error": squared_sum / count,
        "accuracy": (tn + tp) / count,
        "true_negative": tn,
        "false_positive": fp,
        "false_negative": fn,
        "true_positive": tp,
    }


def _baseline(rows: list[tuple[str, int, int]]) -> tuple[int, dict[str, Any]]:
    positives = sum(target == 1 for _, _, target in rows)
    negatives = sum(target == -1 for _, _, target in rows)
    fitted = 1 if positives > negatives else -1
    metrics = {}
    for name, partition in (("train", TRAIN_ROWS), ("validation", VALIDATION_ROWS), ("test", TEST_ROWS)):
        metrics[name] = _metrics(list(partition), [float(fitted)] * len(partition))
    return fitted, {"fit_partition": "train", "fitted_class": fitted, **metrics}


@dataclass
class RunInputs:
    dataset_raw: bytes
    config_raw: bytes
    graph_raw: bytes
    context_raw: bytes


class TrainingRun:
    """Pure training lifecycle over supplied bytes and NN58 VM functions."""

    def __init__(
        self,
        inputs: RunInputs,
        checkpoint_raw: bytes | None = None,
        *,
        vm_operations: VmOperations = DEFAULT_VM_OPERATIONS,
    ) -> None:
        self.inputs = inputs
        self.vm_operations = vm_operations
        self.context = validate_context(inputs.context_raw)
        self.rows_doc = _load_dataset(inputs.dataset_raw)
        self.config = _load_config(inputs.config_raw, inputs.dataset_raw, inputs.graph_raw)
        self.graph, self.graph_doc = _load_graph(inputs.graph_raw)
        self.module = compile_neural_graph_to_training_bytecode(self.graph)
        self.trace_raw = _trace(self.module)
        if len(self.trace_raw) > 8192 or len(self.trace_raw) != 4439:
            raise ContractError("NN58 trace size differs from the measured template")
        self.dataset_sha = _sha(inputs.dataset_raw)
        self.config_sha = _sha(inputs.config_raw)
        self.graph_sha = _sha(inputs.graph_raw)
        self.sequence_id = _sequence_id(self.dataset_sha, self.config_sha)
        self.prefix: list[dict[str, Any]] = []
        self.partial: dict[str, Any] | None = None
        if checkpoint_raw is None:
            self.state = create_neural_training_state(
                self.module,
                learning_rate=0.01,
                sequence_id=self.sequence_id,
            )
        else:
            self._restore_checkpoint(checkpoint_raw)

    def _restore_checkpoint(self, raw: bytes) -> None:
        if len(raw) > MAX_CHECKPOINT:
            raise ContractError("checkpoint exceeds byte limit")
        checkpoint = _keys(
            _parse_canonical_json(raw, MAX_CHECKPOINT, "checkpoint"),
            (
                "format",
                "dataset_sha256",
                "config_sha256",
                "graph_sha256",
                "model_id",
                "sequence_id",
                "next_step",
                "completed_epoch_prefix",
                "partial_epoch_accumulator",
                "state_snapshot_utf8",
                "state_sha256",
            ),
            "checkpoint",
        )
        if checkpoint["format"] != "NN59-checkpoint-v1":
            raise ContractError("unsupported checkpoint format")
        for name, expected in (
            ("dataset_sha256", self.dataset_sha),
            ("config_sha256", self.config_sha),
            ("graph_sha256", self.graph_sha),
            ("model_id", self.module.model_id),
            ("sequence_id", self.sequence_id),
        ):
            if checkpoint[name] != expected:
                raise ContractError(f"checkpoint {name} mismatch")
        cursor = checkpoint["next_step"]
        if type(cursor) is not int or not 0 <= cursor <= 400:
            raise ContractError("checkpoint cursor invalid")
        snapshot = checkpoint["state_snapshot_utf8"]
        if type(snapshot) is not str or len(snapshot.encode("utf-8")) > 4096:
            raise ContractError("checkpoint state snapshot oversized")
        state_bytes = snapshot.encode("utf-8")
        _require_sha(checkpoint["state_sha256"], _sha(state_bytes))
        state = restore_neural_training_state(self.module, snapshot)
        if serialize_neural_training_state(self.module, state) != snapshot:
            raise ContractError("checkpoint snapshot is not canonical NN58 JSON")
        if state.next_sample_index != cursor or state.sequence_id != self.sequence_id or state.learning_rate != 0.01:
            raise ContractError("checkpoint inner state mismatch")
        prefix = checkpoint["completed_epoch_prefix"]
        if type(prefix) is not list or len(prefix) != cursor // 4:
            raise ContractError("checkpoint epoch prefix count mismatch")
        for expected_epoch, item in enumerate(prefix, 1):
            _keys(item, ("epoch", "squared_error_sum", "true_negative", "false_positive", "false_negative", "true_positive"), "prefix record")
            if type(item["epoch"]) is not int or item["epoch"] != expected_epoch:
                raise ContractError("checkpoint prefix epoch order mismatch")
            if type(item["squared_error_sum"]) is not float or not math.isfinite(item["squared_error_sum"]) or item["squared_error_sum"] < 0:
                raise ContractError("invalid checkpoint prefix loss")
            counts = [item[key] for key in ("true_negative", "false_positive", "false_negative", "true_positive")]
            if any(type(count) is not int or not 0 <= count <= 4 for count in counts) or sum(counts) != 4:
                raise ContractError("invalid checkpoint prefix counts")
        partial = checkpoint["partial_epoch_accumulator"]
        if cursor % 4 == 0:
            if partial is not None:
                raise ContractError("unexpected partial checkpoint epoch")
        else:
            _keys(
                partial, ("epoch", "sample_count", "squared_error_sum", "true_negative", "false_positive", "false_negative", "true_positive"), "partial record"
            )
            if (
                type(partial["epoch"]) is not int
                or type(partial["sample_count"]) is not int
                or partial["epoch"] != cursor // 4 + 1
                or partial["sample_count"] != cursor % 4
            ):
                raise ContractError("checkpoint partial cursor mismatch")
            if type(partial["squared_error_sum"]) is not float or not math.isfinite(partial["squared_error_sum"]) or partial["squared_error_sum"] < 0:
                raise ContractError("invalid partial loss")
            counts = [partial[key] for key in ("true_negative", "false_positive", "false_negative", "true_positive")]
            if any(type(count) is not int or not 0 <= count <= cursor % 4 for count in counts) or sum(counts) != cursor % 4:
                raise ContractError("invalid partial confusion counts")
        self.state = state
        self.prefix = prefix
        self.partial = partial

    def _checkpoint(self) -> bytes:
        state_text = serialize_neural_training_state(self.module, self.state)
        state_bytes = state_text.encode("utf-8")
        document = {
            "format": "NN59-checkpoint-v1",
            "dataset_sha256": self.dataset_sha,
            "config_sha256": self.config_sha,
            "graph_sha256": self.graph_sha,
            "model_id": self.module.model_id,
            "sequence_id": self.sequence_id,
            "next_step": self.state.next_sample_index,
            "completed_epoch_prefix": self.prefix,
            "partial_epoch_accumulator": self.partial,
            "state_snapshot_utf8": state_text,
            "state_sha256": _sha(state_bytes),
        }
        raw = compact_bytes(document)
        if len(raw) > MAX_CHECKPOINT:
            raise ContractError("checkpoint exceeds byte limit")
        return raw

    def run(self, stop_at: int = 400) -> dict[str, bytes]:
        cursor = self.state.next_sample_index
        if type(stop_at) is not int or not 0 <= stop_at <= 400 or stop_at < cursor:
            raise ContractError("invalid stop cursor")
        partial = self.partial
        # A cursor is the next global sample position, not the last completed
        # one. At137, restore keeps34 whole epochs plus one observed sample;
        # this loop resumes at137 without replaying or inventing that prefix.
        while cursor < stop_at:
            row = _scheduled_row(TRAIN_ROWS, cursor)
            row_id, x, target = row
            if row_id != self.rows_doc[cursor % 4]["id"] or x != self.rows_doc[cursor % 4]["x"] or target != self.rows_doc[cursor % 4]["target"]:
                raise ContractError("scheduler row does not match validated dataset order")
            result, self.state = self.vm_operations.training_step(
                self.module,
                self.state,
                x=float(x),
                target=float(target),
                sequence_id=self.sequence_id,
                sample_index=cursor,
            )
            if (
                type(result) is not dict
                or type(result.get("loss")) is not float
                or type(result.get("prediction")) is not float
                or not math.isfinite(result["loss"])
                or not math.isfinite(result["prediction"])
                or result["loss"] < 0
            ):
                raise ContractError("training VM returned invalid score or loss")
            loss = result["loss"]
            score = result["prediction"]
            prediction = 1 if score >= 0.0 else -1
            if partial is None:
                partial = {
                    "epoch": cursor // 4 + 1,
                    "sample_count": 0,
                    "squared_error_sum": 0.0,
                    "true_negative": 0,
                    "false_positive": 0,
                    "false_negative": 0,
                    "true_positive": 0,
                }
            partial["sample_count"] += 1
            partial["squared_error_sum"] += loss
            key = (
                "true_negative"
                if target == -1 and prediction == -1
                else "false_positive"
                if target == -1
                else "false_negative"
                if prediction == -1
                else "true_positive"
            )
            partial[key] += 1
            cursor += 1
            if cursor % 4 == 0:
                self.prefix.append(
                    {
                        "epoch": partial["epoch"],
                        "squared_error_sum": partial["squared_error_sum"],
                        "true_negative": partial["true_negative"],
                        "false_positive": partial["false_positive"],
                        "false_negative": partial["false_negative"],
                        "true_positive": partial["true_positive"],
                    }
                )
                partial = None
            self.partial = partial
        checkpoint = self._checkpoint()
        snapshot = serialize_neural_training_state(self.module, self.state).encode("utf-8")
        graph_raw = self.inputs.graph_raw
        inventory = compact_bytes(
            {
                "format": "NN59-inventory-v1",
                "files": [
                    {"name": "graph.json", "bytes": len(graph_raw), "sha256": _sha(graph_raw)},
                    {"name": "vm-state.json", "bytes": len(snapshot), "sha256": _sha(snapshot)},
                ],
            }
        )
        files = {
            "dataset.jsonl": self.inputs.dataset_raw,
            "run-config.json": self.inputs.config_raw,
            "graph.json": graph_raw,
            "resume-checkpoint.json": checkpoint,
            "instruction-trace.json": self.trace_raw,
            "vm-state.json": snapshot,
            "inventory.json": inventory,
        }
        if cursor < 400:
            return files
        scores = _scores(self.module, self.state, list(TRAIN_ROWS), vm_operations=self.vm_operations)
        train_metrics = _metrics(list(TRAIN_ROWS), scores)
        validation_metrics = _metrics(
            list(VALIDATION_ROWS),
            _scores(self.module, self.state, list(VALIDATION_ROWS), vm_operations=self.vm_operations),
        )
        test_metrics = _metrics(
            list(TEST_ROWS),
            _scores(self.module, self.state, list(TEST_ROWS), vm_operations=self.vm_operations),
        )
        _, baseline = _baseline(list(TRAIN_ROWS))
        test_correct = test_metrics["true_positive"] + test_metrics["true_negative"]
        base_test_correct = baseline["test"]["true_positive"] + baseline["test"]["true_negative"]
        passed = test_correct / 2 >= 1.0 and test_correct / 2 - base_test_correct / 2 >= 0.25
        curve = []
        for record in self.prefix:
            count = record["true_negative"] + record["false_positive"] + record["false_negative"] + record["true_positive"]
            curve.append(
                {
                    "epoch": record["epoch"],
                    "pre_update_metrics": {
                        "row_count": count,
                        "mean_squared_error": record["squared_error_sum"] / count,
                        "accuracy": (record["true_negative"] + record["true_positive"]) / count,
                        "true_negative": record["true_negative"],
                        "false_positive": record["false_positive"],
                        "false_negative": record["false_negative"],
                        "true_positive": record["true_positive"],
                    },
                }
            )
        source_files = {item["path"]: item["sha256"] for item in self.context["source_files"]}
        receipt = {
            "format": "NN59-receipt-v1",
            "status": "complete",
            "run_id": self.context["run_id"],
            "context": self.context,
            "context_sha256": _sha(self.inputs.context_raw),
            "dataset_id": DATASET_ID,
            "dataset_sha256": self.dataset_sha,
            "generator_id": GENERATOR_ID,
            "generator_source_sha256": source_files["code/datasets/scalar-threshold-v1/generate.py"],
            "partition_ids": {
                "train": [row[0] for row in TRAIN_ROWS],
                "validation": [row[0] for row in VALIDATION_ROWS],
                "test": [row[0] for row in TEST_ROWS],
            },
            "config_sha256": self.config_sha,
            "graph_sha256": self.graph_sha,
            "model_id": self.module.model_id,
            "parameter_ids": [binding.parameter_id for binding in self.module.parameter_bindings],
            "sequence_id": self.sequence_id,
            "schedule_version": "train-order-v1",
            "epochs": 100,
            "training_steps": 400,
            "next_step": 400,
            "instruction_trace_sha256": _sha(self.trace_raw),
            "instruction_count": 18,
            "vm_executor_id": EXECUTOR_ID,
            "vm_executor_source_sha256": source_files["code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py"],
            "training_curve": curve,
            "baseline": baseline,
            "train_metrics": train_metrics,
            "validation_metrics": validation_metrics,
            "test_metrics": test_metrics,
            "checkpoint_sha256": _sha(checkpoint),
            "inference_bundle_inventory_sha256": _sha(inventory),
            "acceptance": {"test_accuracy": 1.0, "minimum_accuracy_delta": 0.25, "passed": passed},
            "failure": None if passed else {"stage": "acceptance", "code": "both_acceptance_targets_missed"},
        }
        receipt_raw = compact_bytes(receipt)
        if len(receipt_raw) > MAX_RECEIPT:
            raise ContractError("receipt exceeds byte limit")
        inference_input = compact_bytes({"format": "NN59-inference-input-v1", "rows": [{"id": row_id, "x": x} for row_id, x, _ in TEST_ROWS]})
        infer_results = [
            {"id": row_id, "score": score, "prediction": 1 if score >= 0.0 else -1}
            for (row_id, _, _), score in zip(
                TEST_ROWS,
                _scores(self.module, self.state, list(TEST_ROWS), vm_operations=self.vm_operations),
                strict=True,
            )
        ]
        inference_output = compact_bytes({"format": "NN59-inference-output-v1", "results": infer_results})
        files["inference-input.json"] = inference_input
        files["inference-output.json"] = inference_output
        files["run_receipt.json"] = receipt_raw
        if sum(map(len, files.values())) > 102400:
            raise ContractError("complete run output exceeds 102400-byte limit")
        return files


def infer(
    bundle_files: dict[str, bytes],
    input_raw: bytes,
    expected_inventory_sha: str,
    *,
    vm_operations: VmOperations = DEFAULT_VM_OPERATIONS,
) -> bytes:
    if set(bundle_files) != {"graph.json", "vm-state.json", "inventory.json"}:
        raise ContractError("bundle must contain exactly graph, state, and inventory")
    if any(type(value) is not bytes or len(value) > MAX_INPUT for value in bundle_files.values()):
        raise ContractError("bundle member exceeds 4096 bytes")
    if sum(len(value) for value in bundle_files.values()) > MAX_BUNDLE:
        raise ContractError("bundle exceeds aggregate limit")
    _require_sha(expected_inventory_sha, _sha(bundle_files["inventory.json"]))
    inventory = _keys(_parse_canonical_json(bundle_files["inventory.json"], MAX_INPUT, "inventory"), ("format", "files"), "inventory")
    if inventory["format"] != "NN59-inventory-v1" or type(inventory["files"]) is not list or len(inventory["files"]) != 2:
        raise ContractError("invalid inventory")
    for item, name, payload in zip(
        inventory["files"], ("graph.json", "vm-state.json"), (bundle_files["graph.json"], bundle_files["vm-state.json"]), strict=True
    ):
        _keys(item, ("name", "bytes", "sha256"), "inventory entry")
        if item["name"] != name or type(item["bytes"]) is not int or item["bytes"] != len(payload) or item["sha256"] != _sha(payload):
            raise ContractError("bundle inventory mismatch")
    graph, _ = _load_graph(bundle_files["graph.json"])
    module = compile_neural_graph_to_training_bytecode(graph)
    state_text = bundle_files["vm-state.json"].decode("utf-8", errors="strict")
    state = restore_neural_training_state(module, state_text)
    if serialize_neural_training_state(module, state) != state_text:
        raise ContractError("inference state snapshot is not canonical NN58 JSON")
    if state.next_sample_index != 400 or state.learning_rate != 0.01 or any(state.gradient_buffers.values()):
        raise ContractError("inference state is not a frozen completed run")
    request = _keys(_parse_canonical_json(input_raw, MAX_INPUT, "inference input"), ("format", "rows"), "inference input")
    if request["format"] != "NN59-inference-input-v1" or type(request["rows"]) is not list or not 1 <= len(request["rows"]) <= 8:
        raise ContractError("invalid inference request")
    rows = []
    ids = set()
    for item in request["rows"]:
        _keys(item, ("id", "x"), "inference row")
        row_id, x = item["id"], item["x"]
        if type(row_id) is not str or not row_id.isascii() or len(row_id.encode()) > 32 or row_id in ids:
            raise ContractError("invalid inference row ID")
        if type(x) is not int or x == 0 or not -4 <= x <= 4:
            raise ContractError("invalid inference x")
        ids.add(row_id)
        rows.append((row_id, x, 0))
    scores = _scores(module, state, rows, vm_operations=vm_operations)
    result = compact_bytes(
        {
            "format": "NN59-inference-output-v1",
            "results": [{"id": row_id, "score": score, "prediction": 1 if score >= 0.0 else -1} for (row_id, _, _), score in zip(rows, scores, strict=True)],
        }
    )
    if len(result) > MAX_INPUT:
        raise ContractError("inference output exceeds bound")
    return result

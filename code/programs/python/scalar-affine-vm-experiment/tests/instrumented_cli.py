"""Test-only VM recorder passed to the public NN59 CLI entrypoint."""

from __future__ import annotations

import hashlib
import json
import os
import sys
from dataclasses import replace
from pathlib import Path
from typing import Any

from scalar_affine_vm_experiment.cli import main as cli_main
from scalar_affine_vm_experiment.lifecycle import DEFAULT_VM_OPERATIONS, VmOperations


def make_recording_vm_operations(
    *,
    mutate_first_target: bool = False,
    mutate_forward_weight: bool = False,
    mutate_first_update: bool = False,
) -> tuple[VmOperations, list[dict[str, Any]], list[dict[str, Any]], list[dict[str, Any]]]:
    """Build fresh operations and event lists for exactly one CLI invocation."""
    calls: list[dict[str, Any]] = []
    forwards: list[dict[str, Any]] = []
    compilations: list[dict[str, Any]] = []

    def record_step(*args: Any, **kwargs: Any) -> tuple[dict[str, float], object]:
        call_kwargs = dict(kwargs)
        if mutate_first_target and call_kwargs.get("sample_index") == 0:
            call_kwargs["target"] = 0.0
        previous_state = args[1]
        result, state = DEFAULT_VM_OPERATIONS.training_step(*args, **call_kwargs)
        if mutate_first_update and call_kwargs.get("sample_index") == 0:
            changed = dict(state.parameters)
            changed["weight"] += 0.125
            state = replace(state, parameters=changed)
        calls.append(
            {
                "sequence_id": call_kwargs.get("sequence_id"),
                "sample_index": call_kwargs.get("sample_index"),
                "x": call_kwargs.get("x"),
                "target": call_kwargs.get("target"),
                "prediction": result["prediction"],
                "loss": result["loss"],
                "before_next_sample_index": getattr(previous_state, "next_sample_index", None),
                "before_parameters": dict(getattr(previous_state, "parameters", {})),
                "after_next_sample_index": getattr(state, "next_sample_index", None),
                "after_parameters": dict(getattr(state, "parameters", {})),
            }
        )
        return result, state

    def record_compile(graph: object) -> object:
        module = DEFAULT_VM_OPERATIONS.compile_forward(graph)
        compilations.append(
            {
                "magic": getattr(module, "magic", None),
                "version": getattr(module, "version", None),
                "model_id": getattr(module, "model_id", None),
                "training_version": getattr(module, "training_version", None),
                "edges": [
                    {
                        "id": edge.id,
                        "from_node": edge.from_node,
                        "to_node": edge.to_node,
                        "weight": edge.weight,
                    }
                    for edge in getattr(module, "edges", [])
                ],
                "opcodes": [
                    instruction.op
                    for function in getattr(module, "functions", [])
                    for instruction in function.instructions
                ],
            }
        )
        return module

    def record_forward(module: object, inputs: dict[str, float]) -> dict[str, float]:
        executed_module = module
        if mutate_forward_weight:
            changed_edges = [
                replace(edge, weight=edge.weight + 0.5) if edge.id == "00-weight" else edge
                for edge in getattr(module, "edges", [])
            ]
            executed_module = replace(module, edges=changed_edges)
        outputs = DEFAULT_VM_OPERATIONS.forward(executed_module, inputs)
        forwards.append(
            {
                "model_id": getattr(executed_module, "model_id", None),
                "training_version": getattr(executed_module, "training_version", None),
                "inputs": dict(inputs),
                "outputs": dict(outputs),
                "edges": [{"id": edge.id, "weight": edge.weight} for edge in getattr(executed_module, "edges", [])],
                "opcodes": [
                    instruction.op
                    for function in getattr(executed_module, "functions", [])
                    for instruction in function.instructions
                ],
            }
        )
        return outputs

    operations = VmOperations(
        compile_forward=record_compile,
        training_step=record_step,
        forward=record_forward,
    )
    return operations, calls, forwards, compilations


def _write_invocation_logs(
    calls: list[dict[str, Any]],
    forwards: list[dict[str, Any]],
    compilations: list[dict[str, Any]],
    *,
    log_paths: dict[str, str] | None = None,
) -> None:
    selected_paths = log_paths if log_paths is not None else {
        name: os.environ.get(name, "")
        for name in (
            "NN59_TEST_ORIGIN_LOG",
            "NN59_TEST_STEP_LOG",
            "NN59_TEST_COMPILE_LOG",
            "NN59_TEST_FORWARD_LOG",
        )
    }
    origin_log = selected_paths.get("NN59_TEST_ORIGIN_LOG")
    if origin_log:
        names = ("scalar_affine_vm_experiment", "neural_graph_vm", "neural_network", "multi_directed_graph")
        origins = []
        for name, module in sorted(sys.modules.items()):
            if any(name == prefix or name.startswith(prefix + ".") for prefix in names):
                filename = getattr(module, "__file__", None)
                if filename is not None:
                    origins.append({"module": name, "file": filename, "sha256": hashlib.sha256(Path(filename).read_bytes()).hexdigest()})
        Path(origin_log).write_text(json.dumps(origins, separators=(",", ":")), encoding="utf-8")
    for variable, records in (
        ("NN59_TEST_STEP_LOG", calls),
        ("NN59_TEST_COMPILE_LOG", compilations),
        ("NN59_TEST_FORWARD_LOG", forwards),
    ):
        output_path = selected_paths.get(variable)
        if output_path:
            Path(output_path).write_text(json.dumps(records, separators=(",", ":"), allow_nan=False), encoding="utf-8")


def run_instrumented_cli(argv: list[str] | None = None, *, log_paths: dict[str, str] | None = None) -> int:
    """Run one CLI invocation with recorder state owned by this call."""
    vm_operations, calls, forwards, compilations = make_recording_vm_operations(
        mutate_first_target=os.environ.get("NN59_TEST_MUTATE_FIRST_TARGET") == "1",
        mutate_forward_weight=os.environ.get("NN59_TEST_MUTATE_FORWARD_WEIGHT") == "1",
        mutate_first_update=os.environ.get("NN59_TEST_MUTATE_FIRST_UPDATE") == "1",
    )
    try:
        return cli_main(sys.argv[1:] if argv is None else argv, vm_operations=vm_operations)
    except SystemExit as error:
        return error.code if type(error.code) is int else 0
    finally:
        _write_invocation_logs(calls, forwards, compilations, log_paths=log_paths)


if __name__ == "__main__":
    raise SystemExit(run_instrumented_cli())

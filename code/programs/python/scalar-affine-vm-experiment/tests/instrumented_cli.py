"""Test-only VM call recorder around the public NN59 command-line entrypoint."""

from __future__ import annotations

import hashlib
import json
import os
import runpy
import sys
from dataclasses import replace
from pathlib import Path

import neural_graph_vm

calls: list[dict[str, object]] = []
forwards: list[dict[str, object]] = []
compilations: list[dict[str, object]] = []
original_compile = neural_graph_vm.compile_neural_graph_to_bytecode
original_step = neural_graph_vm.run_neural_bytecode_training_step
original_forward = neural_graph_vm.run_neural_bytecode_forward
mutate_first_target = os.environ.get("NN59_TEST_MUTATE_FIRST_TARGET") == "1"
mutate_forward_weight = os.environ.get("NN59_TEST_MUTATE_FORWARD_WEIGHT") == "1"
mutate_first_update = os.environ.get("NN59_TEST_MUTATE_FIRST_UPDATE") == "1"


def record_step(*args: object, **kwargs: object) -> tuple[dict[str, float], object]:
    call_kwargs = dict(kwargs)
    if mutate_first_target and call_kwargs.get("sample_index") == 0:
        call_kwargs["target"] = 0.0
    previous_state = args[1]
    result, state = original_step(*args, **call_kwargs)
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
    module = original_compile(graph)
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
            "opcodes": [instruction.op for function in getattr(module, "functions", []) for instruction in function.instructions],
        }
    )
    return module


def record_forward(module: object, inputs: dict[str, float]) -> dict[str, float]:
    executed_module = module
    if mutate_forward_weight:
        changed_edges = [replace(edge, weight=edge.weight + 0.5) if edge.id == "00-weight" else edge for edge in getattr(module, "edges", [])]
        executed_module = replace(module, edges=changed_edges)
    outputs = original_forward(executed_module, inputs)
    forwards.append(
        {
            "model_id": getattr(executed_module, "model_id", None),
            "training_version": getattr(executed_module, "training_version", None),
            "inputs": dict(inputs),
            "outputs": dict(outputs),
            "edges": [{"id": edge.id, "weight": edge.weight} for edge in getattr(executed_module, "edges", [])],
            "opcodes": [instruction.op for function in getattr(executed_module, "functions", []) for instruction in function.instructions],
        }
    )
    return outputs


neural_graph_vm.compile_neural_graph_to_bytecode = record_compile
neural_graph_vm.run_neural_bytecode_training_step = record_step
neural_graph_vm.run_neural_bytecode_forward = record_forward

exit_code: int | None = 0
try:
    runpy.run_module("scalar_affine_vm_experiment", run_name="__main__", alter_sys=True)
except SystemExit as exc:
    exit_code = exc.code if isinstance(exc.code, int) else 0
finally:
    # Trusted test instrumentation records actual loaded paths and bytes. This
    # observes the selected process; it is not adversarial source attestation.
    origin_log = os.environ.get("NN59_TEST_ORIGIN_LOG")
    if origin_log:
        names = ("scalar_affine_vm_experiment", "neural_graph_vm", "neural_network", "multi_directed_graph")
        origins = []
        for name, module in sorted(sys.modules.items()):
            if any(name == prefix or name.startswith(prefix + ".") for prefix in names):
                filename = getattr(module, "__file__", None)
                if filename is not None:
                    origins.append({"module": name, "file": filename, "sha256": hashlib.sha256(Path(filename).read_bytes()).hexdigest()})
        Path(origin_log).write_text(json.dumps(origins, separators=(",", ":")), encoding="utf-8")
    step_log = os.environ.get("NN59_TEST_STEP_LOG")
    if step_log:
        Path(step_log).write_text(
            json.dumps(calls, separators=(",", ":"), allow_nan=False),
            encoding="utf-8",
        )
    compile_log = os.environ.get("NN59_TEST_COMPILE_LOG")
    if compile_log:
        Path(compile_log).write_text(
            json.dumps(compilations, separators=(",", ":"), allow_nan=False),
            encoding="utf-8",
        )
    forward_log = os.environ.get("NN59_TEST_FORWARD_LOG")
    if forward_log:
        Path(forward_log).write_text(
            json.dumps(forwards, separators=(",", ":"), allow_nan=False),
            encoding="utf-8",
        )

raise SystemExit(exit_code)

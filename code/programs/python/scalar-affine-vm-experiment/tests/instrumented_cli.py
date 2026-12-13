"""Test-only VM call recorder around the public NN59 command-line entrypoint."""

from __future__ import annotations

import json
import os
import runpy
from pathlib import Path

import neural_graph_vm

calls: list[dict[str, object]] = []
original_step = neural_graph_vm.run_neural_bytecode_training_step
mutate_first_target = os.environ.get("NN59_TEST_MUTATE_FIRST_TARGET") == "1"


def record_step(*args: object, **kwargs: object) -> tuple[dict[str, float], object]:
    call_kwargs = dict(kwargs)
    if mutate_first_target and call_kwargs.get("sample_index") == 0:
        call_kwargs["target"] = 0.0
    result, state = original_step(*args, **call_kwargs)
    calls.append(
        {
            "sequence_id": call_kwargs.get("sequence_id"),
            "sample_index": call_kwargs.get("sample_index"),
            "x": call_kwargs.get("x"),
            "target": call_kwargs.get("target"),
            "prediction": result["prediction"],
            "loss": result["loss"],
        }
    )
    return result, state


neural_graph_vm.run_neural_bytecode_training_step = record_step

exit_code: int | None = 0
try:
    runpy.run_module("scalar_affine_vm_experiment", run_name="__main__", alter_sys=True)
except SystemExit as exc:
    exit_code = exc.code if isinstance(exc.code, int) else 0
finally:
    log_path = os.environ.get("NN59_TEST_STEP_LOG")
    if log_path:
        Path(log_path).write_text(
            json.dumps(calls, separators=(",", ":"), allow_nan=False),
            encoding="utf-8",
        )

raise SystemExit(exit_code)

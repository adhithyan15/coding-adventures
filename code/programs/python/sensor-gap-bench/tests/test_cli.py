"""Exercise the public command with explicit in-memory host boundaries."""

from __future__ import annotations

import json

from sensor_gap_bench.cli import run


def _never_open(path):
    raise AssertionError(f"synthetic requested a file: {path}")


def test_native_synthetic_command_reports_frozen_comparison():
    output, errors = [], []
    status = run(
        ["synthetic"],
        open_member=_never_open,
        write_json=output.append,
        write_error=errors.append,
    )
    assert status == 0
    assert errors == []
    assert len(output) == 1
    data = output[0]
    doc = json.loads(data)
    assert doc["command"] == "synthetic"
    assert doc["schema_version"] == 1
    assert doc["manifest_version"] == 1
    assert doc["backend"] == "neural-framework/DenseNetwork/matrix/native"
    assert doc["source_identity"] == "sensor-gap-task/synthetic-v1/panel-v1"
    assert doc["coverage"]["target_steps"] == {
        "train": 153,
        "validation": 51,
        "test": 51,
    }
    assert {(x["candidate"], x["seed"]) for x in doc["attempts"]} == {
        (name, seed) for name in ("linear", "tanh4", "tanh8") for seed in (7, 17, 27)
    }
    assert doc["simple_comparison"]["family"] == doc["locks"]["simple_family"]
    assert (
        data
        == (
            json.dumps(doc, sort_keys=True, separators=(",", ":"), allow_nan=False)
            + "\n"
        ).encode()
    )
    assert len(data) <= 256 * 1024
    assert b"document_json" not in data
    assert b"bias_gradients" not in data

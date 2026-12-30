"""Public workload contract with real compile, train, restore and forward calls."""

from __future__ import annotations

from hashlib import sha256
from json import dumps, loads
from math import isclose

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from neural_vm_stress import FIT_COUNT, FORWARD_COUNT, run_fit, run_forward


def fit_matrix(_ctx: Ctx) -> HarnessVerdict:
    configs = set()
    weights = set()
    datasets = set()
    for index in range(FIT_COUNT):
        run = run_fit(index)
        config = run["config"]
        configs.add(dumps(config, sort_keys=True))
        weights.add(tuple(run["parameters"].values()))
        datasets.add(run["input_sha256"])
        expected_rows = {
            "train_cycle": tuple((x, config["target_weight"] * x + config["target_bias"])
                                 for x in config["train_inputs"]),
            "validation": tuple((x, config["target_weight"] * x + config["target_bias"])
                                for x in config["validation_inputs"]),
        }
        assert run["dataset"] == expected_rows
        assert set(config["train_inputs"]).isdisjoint(config["validation_inputs"])
        assert config["repeats"] * len(expected_rows["train_cycle"]) == 200
        assert run["status"] == "completed"
        assert run["run_id"] == f"nn58-affine-{index:03d}"
        assert run["updates"] == 200
        assert run["replay_updates"] == 200 - config["split_step"]
        assert [entry["update"] for entry in run["trace"]] == [
            1, 2, config["split_step"], config["split_step"] + 1, 200,
        ]
        initial_trace = run["trace"][0]
        assert initial_trace["result"]["current_gradients"] != (
            initial_trace["result"]["accumulated_gradients"]
        )
        for name in ("before", "after"):
            raw = run[f"checkpoint_{name}"]
            assert sha256(raw.encode()).hexdigest() == run["checkpoint_sha256"][name]
            expected_step = config["split_step"] if name == "before" else 200
            assert loads(raw)["next_sample_index"] == expected_step
        for x, prediction in zip(config["validation_inputs"], run["validation_predictions"], strict=True):
            assert isclose(
                prediction, config["target_weight"] * x + config["target_bias"],
                rel_tol=0, abs_tol=0.0003,
            )
        assert run["validation_mae"] < run["baseline_mae"]
    assert len(configs) == len(weights) == len(datasets) == FIT_COUNT == 200
    assert run_fit(0) == run_fit(0)
    return PASS


def forward_matrix(_ctx: Ctx) -> HarnessVerdict:
    topology = set()
    coverage = set()
    for index in range(FORWARD_COUNT):
        record = run_forward(index)
        assert record["case_id"] == f"nnvm-forward-{index:03d}"
        topology.add((record["activation"], record["depth"], record["width"]))
        coverage.update(record["opcodes"])
        assert len(record["probes"]) == 3
        for probe in record["probes"]:
            assert probe["predictions"]["empty"] == 0.0
            assert probe["predictions"].keys() == {"empty", "main", "skip"}
            assert all(abs(a - probe["oracle"][name]) <= 1e-12
                       for name, a in probe["predictions"].items())
    assert len(topology) == FORWARD_COUNT == 24
    assert {"ACTIVATE", "ADD", "MUL", "STORE_OUTPUT"}.issubset(coverage)
    return PASS


def malformed_cases(_ctx: Ctx) -> HarnessVerdict:
    for entry, count in ((run_fit, FIT_COUNT), (run_forward, FORWARD_COUNT)):
        for invalid in (-1, count, True, 0.0, "0"):
            try:
                entry(invalid)
            except ValueError:
                continue
            raise AssertionError(f"accepted invalid workload index {invalid!r}")
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add("fit-matrix", fit_matrix)
    suite.add("forward-matrix", forward_matrix)
    suite.add("malformed-indexes", malformed_cases)
    raise SystemExit(run_main(suite))

import json
import sys
import weakref

from adj_er_research.calibrate import main
from adj_er_research.pool import Pool
from adj_er_research.schema import GROUPS
from adj_er_research.selective import (
    calibrated,
    isotonic_table,
    predict_row,
    select_policy,
)


def export(root, *, overlay):
    root.mkdir()
    (root / "router.json").write_text(
        json.dumps(
            {
                expert: {
                    "threshold": 0.5,
                    "bias": float(expert in ("symptom", "measurement")),
                    "weight": 1.0,
                    "ngrams": {},
                }
                for expert in GROUPS
            }
        )
    )
    labels = {
        "symptom": "confusion:present",
        "measurement": "glucose:low",
        "neuro": "speech_change:present",
        "timeline": "sudden_onset:present",
    }
    for expert, label in labels.items():
        (root / f"{expert}.json").write_text(
            json.dumps(
                {label: {"threshold": 0.5, "bias": 1.0, "weight": 1.0, "ngrams": {}}}
            )
        )
    if overlay:
        (root / "selective.json").write_text(
            json.dumps(
                {
                    "version": 1,
                    "confidence_threshold": 0.5,
                    "margin_threshold": 0.1,
                    "calibration": {
                        label: {"upper": [1.0], "prob": [p]}
                        for label, p in zip(
                            labels.values(), (0.9, 0.7, 0.1, 0.1), strict=True
                        )
                    },
                }
            )
        )


def test_page_retention_and_baseline_compatibility(tmp_path):
    class Page(dict):
        pass

    class ObservedPool(Pool):
        def __init__(self, root):
            super().__init__(root, limit=1)
            self.watches = []

        def page(self, expert, events):
            new = Page(super().page(expert, events))
            self.resident[expert] = new
            assert all(reference() is None for reference in self.watches)
            self.watches.append(weakref.ref(new))
            return new

    export(tmp_path / "baseline", overlay=False)
    export(tmp_path / "selective", overlay=True)
    baseline = Pool(tmp_path / "baseline", limit=1).read("new confusion")
    assert len(baseline["facts"]) == 2
    reader = ObservedPool(tmp_path / "selective")
    result = reader.read("new confusion")
    assert result["facts"] == [
        {"field": "confusion", "value": "present", "span": [0, 13]}
    ]
    assert [event["event"] for event in result["cache_events"]] == [
        "load",
        "evict",
        "load",
    ]
    # Use a fresh pool for the forced route so its first page is cold.
    always = Pool(tmp_path / "selective").read("new confusion", always_all=True)
    assert len(always["routes"]) == 4
    assert always["facts"] == result["facts"]


def test_ties_consistent_and_weak_competition_abstains():
    table = isotonic_table([(0, 0), (0, 1), (0, 0), (1, 1)], bins=4)
    assert table["upper"] == [0.0, 1.0]
    assert calibrated(table, 0) == 1 / 3
    assert calibrated(table, 9) == 1
    other = {"upper": [1], "prob": [0.93]}
    row = {"span": [0, 5], "scores": {"confusion:present": 1, "glucose:low": 1}}
    assert (
        predict_row(row, {"confusion:present": table, "glucose:low": other}, 0.5, 0.1)
        is None
    )


def test_selects_dev_policy_subject_to_recall_floor():
    rows = [
        {"id": "a", "span": [0, 1], "scores": {"confusion:present": 1}},
        {"id": "b", "span": [0, 1], "scores": {"confusion:present": 0}},
    ]
    tables = {"confusion:present": isotonic_table([(0, 0), (1, 1)])}
    gold = {"a": [{"field": "confusion", "value": "present", "span": [0, 1]}], "b": []}
    selected, trials, floor = select_policy(
        rows, tables, gold, {"tp": 1}, candidate_count=2
    )
    assert floor == selected["tp"] == 1
    assert selected["fp"] == 0 and len(trials) == 441


def test_cli_copies_test_as_opaque_bytes_after_selection(tmp_path, capsys):
    assert sys.version_info >= (3, 12)
    export(tmp_path / "base", overlay=False)
    dev = tmp_path / "dev.jsonl"
    dev.write_text(
        json.dumps(
            {
                "id": "a",
                "input": "new confusion",
                "facts": [
                    {"field": "confusion", "value": "present", "span": [0, 13]},
                ],
            }
        )
        + "\n"
    )
    frozen = tmp_path / "test.jsonl"
    frozen.write_bytes(b"opaque bytes\n")
    out = tmp_path / "results"
    assert (
        main(
            [
                "--model-root",
                str(tmp_path / "base"),
                "--dev",
                str(dev),
                "--output-dir",
                str(out),
                "--test-to-copy",
                str(frozen),
            ]
        )
        == 0
    )
    assert json.loads(capsys.readouterr().out)["test_used_for_selection"] is False
    assert (out / "model/test.jsonl").read_bytes() == frozen.read_bytes()

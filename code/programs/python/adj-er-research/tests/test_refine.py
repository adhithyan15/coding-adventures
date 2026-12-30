import json
import os
from pathlib import Path

import pytest
from test_selective import export

from adj_er_research import refine
from adj_er_research.assertion_dev import compare as compare_guard
from adj_er_research.contrast import TARGETS, generate_contrasts
from adj_er_research.refine_dev import compare as compare_refit
from adj_er_research.train import encode


def test_contrasts_align_to_byte_candidates():
    records = list(generate_contrasts(24))
    assert records == list(generate_contrasts(24))
    assert len({row["id"] for row in records}) == 24
    labels = set()
    for record in records:
        rows, missing = encode(record)
        assert missing == 0 and len(rows) == 4
        assert sum(label is None for _, label in rows) == 1
        labels.update(label for _, label in rows if label)
    assert set(TARGETS) <= labels


def write_example(path, record_id):
    row = {
        "id": record_id,
        "input": "New confusion",
        "facts": [{"field": "confusion", "value": "present", "span": [0, 13]}],
    }
    path.write_text(json.dumps(row) + "\n")


def test_refit_keeps_untargeted_pages_identical(tmp_path, monkeypatch):
    base = tmp_path / "base"
    export(base, overlay=True)
    train, dev = tmp_path / "train.jsonl", tmp_path / "dev.jsonl"
    write_example(train, "train-0")
    write_example(dev, "dev-0")
    out = tmp_path / "refit"
    monkeypatch.setattr(refine, "generate_contrasts", lambda: generate_contrasts(24))
    monkeypatch.setattr(
        refine,
        "fit",
        lambda *args: {"weight": 1.0, "bias": 0.2, "ngrams": {}, "vm_steps": 4},
    )
    refine.refine(base, train, dev, out)
    for name in ("router", "neuro", "measurement", "timeline"):
        assert (base / f"{name}.json").read_bytes() == (
            out / "model" / f"{name}.json"
        ).read_bytes()
    policy = json.loads((out / "model" / "selective.json").read_bytes())
    assert set(TARGETS) <= policy["calibration"].keys()
    assert json.loads((out / "fit.json").read_bytes())["vm_steps"] == 12
    with pytest.raises(FileExistsError):
        refine.refine(base, train, dev, out)
    write_example(dev, "test-0")
    with pytest.raises(ValueError, match="DEV"):
        refine.refine(base, train, dev, tmp_path / "wrong")


def test_dev_comparisons_use_native_results(tmp_path):
    cli = os.environ.get("ADJ_LANG_CLI")
    if not cli:
        pytest.skip("Native CLI required")
    baseline, guard = tmp_path / "base", tmp_path / "guard"
    export(baseline, overlay=True)
    export(guard, overlay=True)
    policy = guard / "selective.json"
    data = json.loads(policy.read_bytes())
    policy.write_text(json.dumps(data | {"assertion_guard": 1}))
    dev = tmp_path / "dev.jsonl"
    write_example(dev, "dev-0")
    report = compare_guard(baseline, guard, dev, dev, Path(cli))
    assert report["dev"]["guard"]["all_queries_exact"] == 1
    assert report["stress"]["guard"]["target"]["tp"] == 1
    report = compare_refit(baseline, guard, dev, Path(cli))
    assert (
        report["baseline"]["expert_calls"] == report["candidate"]["expert_calls"] == 2
    )
    assert report["unique_adj_calls"] == 1
    write_example(dev, "test-0")
    with pytest.raises(ValueError, match="DEV"):
        compare_guard(baseline, guard, dev, dev, Path(cli))
    with pytest.raises(ValueError, match="DEV"):
        compare_refit(baseline, guard, dev, Path(cli))

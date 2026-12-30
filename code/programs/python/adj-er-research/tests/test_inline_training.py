"""Small CPU regression checks for the optional span reader trainer."""

import json
from hashlib import sha256

import pytest

from adj_er_research.schema import GROUPS


def _recipe(path, value="present"):
    text = "Équipe — The note reports chest pressure at arrival."
    raw = text.encode()
    start = raw.index(b"chest pressure")
    row = {
        "input": text,
        "facts": [
            {
                "field": "chest_pressure",
                "value": value,
                "span": [start, start + len(b"chest pressure")],
            }
        ],
        "suppressed": [],
        "alternatives": [],
    }
    path.write_text(json.dumps(row, ensure_ascii=False) + "\n", encoding="utf-8")


def test_inline_trainer_repeats_and_exports_readable_pages(tmp_path):
    pytest.importorskip("numpy")
    from adj_er_research.inline_overlay import load_expert
    from adj_er_research.train_inline import main

    train = tmp_path / "train.jsonl"
    _recipe(train)
    first, second = tmp_path / "first", tmp_path / "second"
    for out in (first, second):
        main(["--train", str(train), "--out", str(out), "--epochs", "1"])
    training = json.loads((first / "training.json").read_text(encoding="utf-8"))
    assert (first / "training.json").read_bytes() == (
        second / "training.json"
    ).read_bytes()
    package = tmp_path / "model"
    package.mkdir()
    first.rename(package / "inline-experts")
    expected = {
        f"{name}.npz": training["parameters"][name]["sha256"] for name in GROUPS
    }
    for name in GROUPS:
        filename = f"{name}.npz"
        trained = (package / "inline-experts" / filename).read_bytes()
        assert sha256(trained).hexdigest() == expected[filename]
        assert trained == (second / filename).read_bytes()
        assert set(load_expert(package, name, {"pages": expected})) == {
            "w",
            "b",
            "u",
            "c",
        }


def test_inline_training_rejects_unknown_finding_before_writing_pages(tmp_path):
    pytest.importorskip("numpy")
    from adj_er_research.train_inline import main

    train = tmp_path / "train.jsonl"
    _recipe(train, value="unexpected")
    destination = tmp_path / "out"
    with pytest.raises(ValueError, match="invalid training finding"):
        main(["--train", str(train), "--out", str(destination), "--epochs", "1"])
    assert not destination.exists()


def test_inline_training_rejects_a_corpus_without_candidates(tmp_path):
    pytest.importorskip("numpy")
    from adj_er_research.train_inline import main

    train = tmp_path / "train.jsonl"
    row = {"input": "  ", "facts": [], "alternatives": [], "suppressed": []}
    train.write_text(json.dumps(row) + "\n", encoding="utf-8")
    destination = tmp_path / "out"
    with pytest.raises(
        ValueError, match="TRAIN must contain text with candidate intervals"
    ):
        main(["--train", str(train), "--out", str(destination), "--epochs", "1"])
    assert not destination.exists()

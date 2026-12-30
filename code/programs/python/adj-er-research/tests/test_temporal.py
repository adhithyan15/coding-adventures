"""Verify correction semantics without importing any model artifacts."""

import os
from pathlib import Path

import pytest

from adj_er_research.temporal import compile_episode, execute_episode


def source(name, prefix, fragments):
    text = prefix
    facts = []
    for field, value, phrase in fragments:
        start = len(text.encode("utf-8"))
        text += phrase
        facts.append(
            {"field": field, "value": value, "span": [start, len(text.encode("utf-8"))]}
        )
        text += " | "
    return {"file": name, "input": text.removesuffix(" | "), "facts": facts}


def case():
    return {
        "id": "illustrative-glucose-correction",
        "sources": [
            source(
                "intake.txt",
                "🩺 ED: ",
                [
                    ("confusion", "present", "reports confusion"),
                    ("glucose", "low", "entry flagged low glucose"),
                ],
            ),
            source(
                "addendum.txt",
                "Correction: ",
                [
                    ("glucose", "not_low", "entry corrected to not low"),
                ],
            ),
        ],
        "supersedes": [{"prior": "intake.txt#f1", "replacement": "addendum.txt#f0"}],
    }


def test_rejects_unbound_cross_field_and_backwards_corrections():
    item = case()
    for prior, replacement in (
        ("no-source#f0", "addendum.txt#f0"),
        ("intake.txt#f0", "addendum.txt#f0"),
        ("addendum.txt#f0", "intake.txt#f1"),
    ):
        with pytest.raises(ValueError, match="correction"):
            compile_episode(
                {**item, "supersedes": [{"prior": prior, "replacement": replacement}]}
            )


@pytest.mark.skipif(not os.getenv("ADJ_LANG_CLI"), reason="native ADJ not configured")
def test_native_correction_proof_and_original_bytes(tmp_path):
    interpreter = Path(os.environ["ADJ_LANG_CLI"])
    item = case()
    before_item = {**item, "sources": item["sources"][:1], "supersedes": []}
    before = execute_episode(before_item, tmp_path / "before", interpreter)
    after = execute_episode(item, tmp_path / "after", interpreter)
    assert before["results"]["hypothesis"] == ["possible_hypoglycemia"]
    assert after["results"]["hypothesis"] == []
    assert before["model_calls"] == after["model_calls"] == 0
    assert after["superseded"] == ["intake.txt#f1"]
    for original in item["sources"]:
        path = tmp_path / "after" / original["file"]
        assert path.read_bytes() == original["input"].encode()
    citations = {
        citation["source"]
        for answer in after["proof"][-1]["answers"]
        for citation in answer["citations"]
    }
    assert citations == {"amendments.json", "intake.txt#f1", "addendum.txt#f0"}


@pytest.mark.skipif(not os.getenv("ADJ_LANG_CLI"), reason="native ADJ not configured")
def test_unlinked_conflict_stays_visible(tmp_path):
    report = execute_episode(
        {**case(), "supersedes": []}, tmp_path, Path(os.environ["ADJ_LANG_CLI"])
    )
    assert report["superseded"] == []
    assert "conflicting_glucose" in report["results"]["uncertainty"]

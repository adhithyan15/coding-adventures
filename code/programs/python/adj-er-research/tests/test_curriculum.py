from collections import Counter

import pytest

from adj_er_research.curriculum import generate_training
from adj_er_research.schema import VALUES, candidates


def test_curriculum_is_deterministic_and_byte_exact():
    rows = list(generate_training(144))
    assert rows == list(generate_training(144))
    assert len({note["id"] for note in rows}) == 144
    assert len({note["input"] for note in rows}) == 144
    assert Counter(note["family"] for note in rows).values()
    assert set(Counter(note["family"] for note in rows).values()) == {12}
    assert any(not note["facts"] for note in rows)
    for note in rows:
        raw = note["input"].encode("utf-8")
        spans = set(candidates(raw))
        for fact in note["facts"]:
            span = tuple(fact["span"])
            assert span in spans
            assert fact["value"] in VALUES[fact["field"]]
            assert raw[slice(*span)].decode()


def test_curriculum_size():
    assert list(generate_training(0)) == []
    with pytest.raises(ValueError):
        list(generate_training(-1))

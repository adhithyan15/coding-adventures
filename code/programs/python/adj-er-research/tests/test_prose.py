"""Synthetic shape, offset and residency checks for the prose reader."""

import json

from test_selective import export

from adj_er_research.compose_prose import compose
from adj_er_research.pool import Pool
from adj_er_research.prose import DIM, vector, windows
from adj_er_research.prose_router import BUCKETS
from adj_er_research.schema import GROUPS


def test_utf8_window_boundaries():
    raw = "🚪 We note chest pressure; a visitor mentions confusion.".encode()
    options = list(windows(raw))
    assert any(raw[i:j] == b"chest pressure" for i, j, _, _ in options)
    for i, j, buf, ctx in options:
        assert raw[i:j] == buf
        assert all(0 <= k < DIM for k, _ in vector(buf, ctx))
        if raw[i:j] == b"confusion":
            assert ctx[-1]


def test_span_reader_resident_limit(tmp_path):
    compact, prose, combined = (
        tmp_path / name for name in ("compact", "prose", "combined")
    )
    export(compact, overlay=True)
    prose.mkdir()
    routing = tmp_path / "prose-router.json"
    routing.write_text(
        json.dumps(
            {
                "experts": list(GROUPS),
                "embed": [[0.0]] * BUCKETS,
                "bias": [0.0],
                "heads": [[0.0] * 4],
                "offsets": [1.0] * 4,
                "thresholds": [0.5] * 4,
            }
        )
    )
    (prose / "prose.json").write_text(
        json.dumps({"threshold": 0.5, "require_cue": True})
    )
    for group, fields in GROUPS.items():
        page = {
            "w1": [[0.0] for _ in range(DIM)],
            "b1": [0.0],
            "w2": [[0.0, 0.0]],
            "b2": [0.0, 5.0],
            "labels": [fields[0] + (":low" if group == "measurement" else ":present")],
        }
        (prose / (group + ".json")).write_text(json.dumps({"_span_reader": page}))
    compose(compact, prose, routing, combined)
    regular = "new confusion"
    assert Pool(combined).read(regular) == Pool(compact).read(regular)
    text = "chest pressure. Family history of chest pressure."
    first = Pool(combined, limit=1)
    cold = first.read(text, always_all=True)
    fresh = first.read(text, always_all=True)
    warm = Pool(combined, limit=4).read(text, always_all=True)
    assert (
        cold["facts"]
        == fresh["facts"]
        == warm["facts"]
        == [{"field": "chest_pressure", "value": "present", "span": [0, 14]}]
    )
    assert cold["reader"] == "prose" and cold["routes"] == list(GROUPS)
    assert all(len(e["resident"]) <= 1 for e in cold["cache_events"])
    assert any(e["event"] == "reload" for e in fresh["cache_events"])


def test_prose_training_renderer_keeps_exact_bytes_and_split_prefixes(tmp_path):
    import pytest

    from adj_er_research.prose_data import augment, encode, read, targets

    row = {
        "id": "train-01",
        "input": "🗒 confusion. Low glucose.",
        "facts": [
            {"field": "confusion", "value": "present", "span": [5, 14]},
            {"field": "glucose", "value": "low", "span": [16, 27]},
        ],
    }
    source = tmp_path / "train.jsonl"
    source.write_text(json.dumps(row) + "\n")
    records = list(read(source, ("train-",)))
    with pytest.raises(ValueError, match="split"):
        list(read(source, ("dev-",)))
    rendered = list(augment(records, dev=False))
    assert rendered == list(augment(records, dev=False))
    assert rendered[0]["id"] == "long-train-01"
    assert targets(rendered[0]) == [1, 0, 1, 0]
    raw = rendered[0]["input"].encode()
    assert {raw[slice(*f["span"])] for f in rendered[0]["facts"]} == {
        b"confusion",
        b"Low glucose",
    }
    samples = encode(rendered)
    assert sum(samples.values()) > 2
    assert any(y == (0, 0, 0, 0) for _, y in samples)

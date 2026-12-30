"""Exercise the inline overlay through normal prose routing with generated weights."""

import json
import os
from hashlib import sha256
from weakref import ref

import numpy as np
import pytest
from test_selective import export

from adj_er_research.inline_overlay import (
    BATCH_SIZE,
    KEEP,
    LIMIT,
    Hit,
    InlineRequest,
    load_profile,
)
from adj_er_research.inline_spans import DIM as INLINE_DIM
from adj_er_research.pool import Pool
from adj_er_research.prose import DIM as PROSE_DIM
from adj_er_research.prose_router import BUCKETS
from adj_er_research.schema import GROUPS, VALUES

TEXT = "🚪 The meter shows low glucose. Patient reports chest pressure at triage."
LEARNED_ROUTES = ["symptom", "measurement"]
BASE_CHEST = "chest pressure at triage"


def write_json(path, value):
    path.write_text(json.dumps(value), encoding="utf-8")


def citation(field, value, phrase):
    encoded = phrase.encode("utf-8")
    start = TEXT.encode("utf-8").index(encoded)
    return {"field": field, "value": value, "span": [start, start + len(encoded)]}


def inline_weights(expert, target=None, *, text=TEXT):
    labels = [""] + [
        f"{field}:{value}" for field in GROUPS[expert] for value in VALUES[field]
    ]
    arrays = {
        "w": np.zeros((INLINE_DIM + 23, 64), dtype="<f4"),
        "b": np.zeros(64, dtype="<f4"),
        "u": np.zeros((64, len(labels)), dtype="<f4"),
        "c": np.zeros(len(labels), dtype="<f4"),
    }
    if target is not None:
        label, phrase = target
        start = text.index(phrase)
        end = start + len(phrase)
        # Four ReLU units give the distance from the target character boundaries.
        arrays["w"][-2, :2] = [1, -1]
        arrays["w"][-1, 2:4] = [1, -1]
        arrays["b"][:4] = np.array([-start, start, -end, end]) / len(text)
        index = labels.index(label)
        arrays["u"][:4, index] = -8 * len(text)
        arrays["c"][index] = 6
    return arrays


def write_inline_page(root, expert, arrays):
    path = root / "inline-experts" / f"{expert}.npz"
    np.savez(path, **arrays)
    profile_path = root / "inline.json"
    profile = json.loads(profile_path.read_text(encoding="utf-8"))
    profile["pages"][path.name] = sha256(path.read_bytes()).hexdigest()
    write_json(profile_path, profile)


@pytest.fixture
def model(tmp_path):
    root = tmp_path / "model"
    export(root, overlay=True)
    router_path = root / "router.json"
    router = json.loads(router_path.read_text(encoding="utf-8"))
    router["_prose_router"] = {
        "experts": list(GROUPS),
        "embed": [[0.0]] * BUCKETS,
        "bias": [0.0],
        "heads": [[0.0] * len(GROUPS)],
        "offsets": [float(expert in LEARNED_ROUTES) for expert in GROUPS],
        "thresholds": [0.5] * len(GROUPS),
    }
    write_json(router_path, router)
    selective_path = root / "selective.json"
    selective = json.loads(selective_path.read_text(encoding="utf-8"))
    selective["prose_reader"] = {"threshold": 0.5, "require_cue": True}
    write_json(selective_path, selective)
    for expert, fields in GROUPS.items():
        path = root / f"{expert}.json"
        page = json.loads(path.read_text(encoding="utf-8"))
        page["_span_reader"] = {
            "w1": [[0.0]] * PROSE_DIM,
            "b1": [0.0],
            "w2": [[0.0, 0.0]],
            "b2": [0.0, 5.0 if expert == "symptom" else -5.0],
            "labels": [f"{fields[0]}:{VALUES[fields[0]][0]}"],
        }
        write_json(path, page)

    (root / "inline-experts").mkdir()
    write_json(
        root / "inline.json",
        {"version": 1, "threshold": 2.0, "label_margin": 1.0, "pages": {}},
    )
    targets = {
        "symptom": ("chest_pressure:present", "chest pressure"),
        "measurement": ("glucose:low", "low glucose"),
    }
    for expert in GROUPS:
        write_inline_page(root, expert, inline_weights(expert, targets.get(expert)))
    return root


@pytest.mark.parametrize("limit", [1, 2])
def test_prose_routes_keep_one_entry_per_complete_expert(model, limit):
    pool = Pool(model, limit=limit)
    assert not pool.resident
    expected = [
        citation("chest_pressure", "present", "chest pressure"),
        citation("glucose", "low", "low glucose"),
    ]
    assert expected[0]["span"][0] > expected[1]["span"][0]
    assert expected[0]["span"][0] > TEXT.index("chest pressure")

    learned = pool.read(TEXT)
    assert learned["routes"] == LEARNED_ROUTES
    watched = [
        ref(array)
        for page in pool.resident.values()
        for array in page["_inline_reader"].values()
    ]
    assert len(watched) == 4 * limit

    forced = pool.read(TEXT, always_all=True)
    assert forced["routes"] == list(GROUPS)
    for result in (learned, forced):
        assert result["reader"] == "prose"
        assert result["facts"] == expected
        events = result["cache_events"]
        accessed = [event["expert"] for event in events if event["event"] != "evict"]
        assert accessed == result["routes"]
        assert all(len(event["resident"]) <= limit for event in events)
        assert max(len(event["resident"]) for event in events) == limit
    assert list(pool.resident) == list(GROUPS)[-limit:]
    for page in pool.resident.values():
        assert "_span_reader" in page
        assert set(page["_inline_reader"]) == {"w", "b", "u", "c"}
    assert all(pointer() is None for pointer in watched)


def test_locator_repair_preserves_original_state(model):
    write_inline_page(
        model,
        "symptom",
        inline_weights("symptom", ("chest_pressure:absent", "chest pressure")),
    )
    assert Pool(model).read(TEXT)["facts"] == [
        citation("chest_pressure", "present", BASE_CHEST),
        citation("glucose", "low", "low glucose"),
    ]

    # With the original finding silenced, the same page proves it proposed
    # a conflicting state on the shorter, otherwise valid locator.
    path = model / "symptom.json"
    page = json.loads(path.read_text(encoding="utf-8"))
    page["_span_reader"]["b2"] = [0.0, -5.0]
    write_json(path, page)
    assert Pool(model).read(TEXT)["facts"] == [
        citation("chest_pressure", "absent", "chest pressure"),
        citation("glucose", "low", "low glucose"),
    ]


def test_digest_checked_only_when_expert_is_routed(model):
    path = model / "inline-experts" / "neuro.npz"
    arrays = inline_weights("neuro")
    arrays["b"][0] = 1.0
    np.savez(path, **arrays)

    pool = Pool(model)
    assert pool.read(TEXT)["routes"] == LEARNED_ROUTES
    with pytest.raises(ValueError, match="digest"):
        pool.read(TEXT, always_all=True)
    assert "neuro" not in pool.resident


def test_digest_rechecked_after_eviction(model):
    path = model / "inline-experts" / "symptom.npz"
    original = path.read_bytes()
    pool = Pool(model, limit=1)
    assert pool.read(TEXT)["routes"] == LEARNED_ROUTES
    assert list(pool.resident) == ["measurement"]

    # A different valid archive for the same expert keeps shape and dtype.
    np.savez(path, **inline_weights("symptom"))
    with pytest.raises(ValueError, match="digest"):
        pool.read(TEXT)
    assert "symptom" not in pool.resident
    path.write_bytes(original)
    assert pool.read(TEXT)["facts"][0] == citation(
        "chest_pressure", "present", "chest pressure"
    )


@pytest.mark.parametrize("invalid", ["dtype", "shape"])
def test_invalid_inline_arrays_are_rejected_after_digest_verification(model, invalid):
    arrays = inline_weights("neuro")
    # Both bad layouts preserve the payload size so the header must be checked.
    arrays["b"] = (
        arrays["b"].astype("<i4") if invalid == "dtype" else arrays["b"].reshape(8, 8)
    )
    write_inline_page(model, "neuro", arrays)

    pool = Pool(model, limit=2)
    assert pool.read(TEXT)["routes"] == LEARNED_ROUTES
    with pytest.raises(ValueError, match="invalid inline array"):
        pool.read(TEXT, always_all=True)
    assert "neuro" not in pool.resident


def test_long_note_considers_late_spans_and_keeps_early_ties():
    text = "🩺 " + "review continued " * 90 + "late finding"
    cfg = {"threshold": 2.0, "label_margin": 1.0}
    request = InlineRequest(text, cfg)
    assert sum(1 for _ in request.note.proposals(LIMIT)) > BATCH_SIZE

    target = ("chest_pressure:present", "late finding")
    request.score_page("symptom", inline_weights("symptom", target, text=text))
    repaired = request.combine([])
    expected_start = text.encode().index(b"late finding")
    assert repaired == [
        {
            "field": "chest_pressure",
            "value": "present",
            "span": [expected_start, expected_start + len(b"late finding")],
        },
    ]

    tied = InlineRequest(text, cfg)
    page = inline_weights("symptom")
    page["c"][1] = 5.0
    tied.score_page("symptom", page)
    expected = [tied.note.byte_span(pair) for pair in tied.note.proposals(LIMIT)][:KEEP]
    assert [(hit.start, hit.end) for hit in tied.hits] == expected


@pytest.mark.skipif(not hasattr(os, "mkfifo"), reason="local FIFO requires Unix")
def test_profile_rejects_a_non_regular_file(tmp_path):
    profile = tmp_path / "inline.json"
    os.mkfifo(profile)
    with pytest.raises(ValueError, match="inline file must be regular"):
        load_profile(profile)


def test_duplicate_field_cannot_displace_a_compatible_locator():
    request = InlineRequest("aa  bb", {"threshold": 0.30})
    request.hits.extend(
        [
            Hit(0, 2, "dyspnea", "present", 0.81),
            Hit(4, 6, "dyspnea", "present", 0.90),
            Hit(0, 2, "confusion", "present", 0.79),
        ]
    )
    assert request.combine([]) == [
        {"field": "confusion", "value": "present", "span": [0, 2]},
        {"field": "dyspnea", "value": "present", "span": [4, 6]},
    ]


def test_unusable_repair_cannot_block_an_eligible_locator():
    request = InlineRequest("aa  bb", {"threshold": 0.30})
    request.hits.extend(
        [
            Hit(0, 2, "dyspnea", "present", 0.90),
            Hit(0, 2, "confusion", "present", 0.79),
        ]
    )
    existing = [{"field": "dyspnea", "value": "absent", "span": [4, 6]}]
    assert request.combine(existing) == [
        {"field": "confusion", "value": "present", "span": [0, 2]},
        *existing,
    ]

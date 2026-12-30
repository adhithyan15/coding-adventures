"""Check scope, exact UTF-8 spans and the lifetime of auxiliary matrices."""

import json
import weakref

from adj_er_research import enclosed, train_enclosed
from adj_er_research.pool import Pool
from adj_er_research.prose import DIM as SPAN_DIM
from adj_er_research.schema import GROUPS


def test_enclosed_scope_and_paging(tmp_path):
    current = "→ Current intake: “chest pressure” applies to the patient now."
    other = "→ An excerpt “chest pressure” is the caregiver's own symptom."
    a, b, evidence, _ = next(enclosed.quote_windows(current.encode()))
    assert evidence == b"chest pressure" == current.encode()[a:b]
    positive = enclosed.features(*enclosed.contexts(current.encode())[a, b])
    negative = enclosed.features(
        *next(iter(enclosed.contexts(other.encode()).values()))
    )
    weight = [0.0] * (enclosed.DIM + 2 * len(enclosed.CUE))
    weight[min(positive.keys() - negative.keys())] = 9.0
    scope = {"weight": weight, "bias": -3.0, "threshold": 0.9}
    assert enclosed.sigmoid(scope, positive) > 0.9
    assert enclosed.sigmoid(scope, negative) < 0.9

    def write(name, data):
        (tmp_path / f"{name}.json").write_text(json.dumps(data), encoding="utf-8")

    head = {"ngrams": {}, "weight": 0.0, "bias": 0.0, "threshold": -1.0}
    page = {
        "b1": [0.0],
        "w1": [[0.0]] * SPAN_DIM,
        "b2": [0.0, 9.0],
        "w2": [[0.0, 0.0]],
        "labels": ["chest_pressure:present"],
    }
    write("router", {group: head for group in GROUPS})
    for group in GROUPS:
        write(group, {"_enclosed_reader": page})
    policy = {"calibration": {}, "confidence_threshold": 0.6, "margin_threshold": 0.15}
    write("selective", policy)
    legacy = Pool(tmp_path, limit=1)
    write("selective", policy | {"enclosure": {"scope": scope, "confidence": 0.97}})

    class TrackedMatrix(list):
        pass

    class TrackedPool(Pool):
        reference = None

        def page(self, expert, events):
            page = super().page(expert, events)
            if expert == "symptom":
                weights = page["_enclosed_reader"]
                weights["w1"] = TrackedMatrix(weights["w1"])
                self.reference = weakref.ref(weights["w1"])
            elif self.reference is not None:
                assert self.reference() is None
            return page

    one, two = TrackedPool(tmp_path, limit=1), Pool(tmp_path, limit=2)
    expected = [{"field": "chest_pressure", "value": "present", "span": [a, b]}]
    other_expected = legacy.read(other)
    for pool in (one, two):
        other_actual = pool.read(other)
        assert other_actual["facts"] == other_expected["facts"]
        assert other_actual["routes"] == other_expected["routes"]
        # Compare routing from the same cache state only where relevant.
        learned = pool.read(current)
        assert learned["facts"] == expected
        assert len([e for e in learned["cache_events"] if e["event"] != "evict"]) == 4
        assert all(len(e["resident"]) <= pool.limit for e in learned["cache_events"])
        assert pool._enclosure_request is None
    assert one.reference is not None and one.reference() is None

    existing = [{"field": "chest_pressure", "value": "present", "span": [a - 1, b + 1]}]
    request = enclosed.EnclosureRequest(
        current.encode(), {"scope": scope, "confidence": 0.97}
    )
    request.score_page("symptom", {"_enclosed_reader": page})
    assert request.combine(existing) == expected


def test_matched_scope_training_and_selection_are_content_independent(tmp_path):
    training = [
        {
            "input": "chest pressure",
            "facts": [{"field": "chest_pressure", "value": "present", "span": [0, 14]}],
        }
    ]
    held = [
        {
            "input": "shortness of breath",
            "facts": [{"field": "dyspnea", "value": "present", "span": [0, 19]}],
        }
    ]
    model = train_enclosed._train_scope(training, held, tmp_path)
    assert len(model["weight"]) == enclosed.DIM + 2 * len(enclosed.CUE)
    assert (tmp_path / "scope-dev.json").is_file()
    synthetic = train_enclosed.render(
        [{"id": "train-1", **training[0]}], train_enclosed.EXPERT_FRAMES, 1
    )[0]
    raw = synthetic["input"].encode()
    assert all(raw[slice(*f["span"])] == b"chest pressure" for f in synthetic["facts"])

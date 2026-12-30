"""Runtime-only tests of sparse hash input and the bounded learned overlay."""

from math import isclose

from adj_er_research.assertion_mlp import DIM, adjust, predict, vector


def test_input_and_projection():
    x = vector("A patient’s question about sweating".encode())
    assert x == vector(" A   PATIENT’S question about sweating ".encode())
    assert all(0 <= i < DIM for i, _ in x)
    assert len({i for i, _ in x}) == len(x)
    model = {
        "b1": [1.0],
        "w1": [[0.0] for _ in range(DIM)],
        "b2": [0.0] * 4,
        "w2": [[0.0, 0.0, 0.0, 8.0]],
    }
    p = predict(model, b"sweating")
    assert isclose(sum(p), 1.0)
    assert p[3] > 0.99


def test_boundary_and_rejection():
    raw = "Triage → dyspnea uncertain".encode()
    i, j = raw.index(b"dyspnea"), len(raw)
    classifications = adjust([(i, j, 2, 0.99)], None, 0.9)
    assert len(classifications) == 1
    claim = classifications[0]
    assert raw[slice(*claim["span"])] == b"dyspnea uncertain"
    assert (claim["field"], claim["value"]) == ("dyspnea", "uncertain")
    assert adjust([(i, j, 0, 1.0)], None, 0.9) == []


def test_mlp_follows_symptom_page(tmp_path):
    """Probe lifetime of the nested matrix itself, independently of its owner."""
    import json
    import weakref

    from adj_er_research.pool import Pool
    from adj_er_research.schema import GROUPS

    class TrackedMatrix(list):
        pass

    class TrackingPool(Pool):
        def page(self, expert, events):
            page = super().page(expert, events)
            if expert == "symptom":
                weights = page["_assertion_mlp"]
                weights["w1"] = TrackedMatrix(weights["w1"])
                self.weight_ref = weakref.ref(weights["w1"])
            elif hasattr(self, "weight_ref"):
                assert self.weight_ref() is None, "evicted matrix retained by scorer"
            return page

    def write(name, data):
        (tmp_path / f"{name}.json").write_text(json.dumps(data), encoding="utf-8")

    # A deliberately tiny network with the same sparse input contract. Changing
    # the class bias on disk demonstrates a real reload, not an in-memory hit.
    def symptom(winner):
        weights = {
            "w1": [[0.0] for _ in range(DIM)],
            "b1": [0.0],
            "w2": [[0.0] * 4],
            "b2": [9.0 if i == winner else 0.0 for i in range(4)],
        }
        write("symptom", {"_assertion_mlp": weights})

    head = {"ngrams": {}, "weight": 0.0, "bias": 0.0, "threshold": -1.0}
    write("router", {group: head for group in GROUPS})
    for group in GROUPS:
        if group != "symptom":
            write(group, {})
    symptom(1)
    write(
        "selective",
        {
            "calibration": {},
            "confidence_threshold": 0.6,
            "margin_threshold": 0.15,
            "assertion_threshold": 0.9,
        },
    )
    pool = TrackingPool(tmp_path, limit=1)
    assert not pool.resident
    first = pool.read("new confusion")
    assert first["facts"][0]["field"] == "confusion"
    assert pool.weight_ref() is None
    symptom(3)
    second = pool.read("new confusion")
    assert second["facts"][0]["field"] == "sweating"
    assert pool.weight_ref() is None
    assert "symptom" not in pool.resident
    assert "assertion_mlp" not in pool.selective
    assert not hasattr(pool, "assertion_scorer")
    actions = [
        event["event"]
        for result in (first, second)
        for event in result["cache_events"]
        if event["expert"] == "symptom"
    ]
    assert actions == ["load", "evict", "reload", "evict"]

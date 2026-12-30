import json

from test_selective import export

from adj_er_research import train_prose, train_prose_router
from adj_er_research.prose_data import augment
from adj_er_research.prose_router import route
from adj_er_research.schema import GROUPS


def test_tiny_prose_fit_exports_readable_pages(tmp_path):
    base = tmp_path / "base"
    export(base, overlay=True)
    facts = (
        ("chest pressure", "chest_pressure", "present"),
        ("new slurred speech", "speech_change", "present"),
        ("blood glucose 45", "glucose", "low"),
        ("very sudden onset", "sudden_onset", "present"),
    )
    rows = []
    for i, (text, field, value) in enumerate(facts):
        rows.append(
            {
                "id": f"train-{i}",
                "input": text,
                "facts": [{"field": field, "value": value, "span": [0, len(text)]}],
            }
        )
    dev = [row | {"id": f"dev-{i}"} for i, row in enumerate(rows)]

    def write(name, data):
        path = tmp_path / f"{name}.jsonl"
        path.write_text("".join(json.dumps(row) + "\n" for row in data))
        return str(path)

    train, train_long = write("train", rows), write("train-long", augment(rows, False))
    dev_input, dev_long = write("dev", dev), write("dev-long", augment(dev, True))
    router = tmp_path / "router.json"
    train_prose_router.main(
        [
            "--train",
            train,
            "--train-long",
            train_long,
            "--dev",
            dev_input,
            "--dev-long",
            dev_long,
            "--output",
            str(router),
        ]
    )
    weights = json.loads(router.read_text())
    assert list(route("chest pressure. New slurred speech.", weights)[1]) == list(
        GROUPS
    )
    assert len(weights["embed"]) == 8192

    experts = tmp_path / "experts"
    train_prose.main(
        [
            "--train",
            train_long,
            "--base",
            str(base),
            "--out",
            str(experts),
            "--require-cue",
        ]
    )
    assert json.loads((experts / "model" / "prose.json").read_text())["require_cue"]
    for group in GROUPS:
        page = json.loads((experts / "model" / f"{group}.json").read_bytes())
        assert len(page["_span_reader"]["w1"]) == 280

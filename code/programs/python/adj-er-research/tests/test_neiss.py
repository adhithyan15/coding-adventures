from adj_er_research.neiss import _check_citations, _cue_counts, _reservoir


def test_citation_check_uses_utf8_byte_spans():
    text = "🩺 reports breathing change"
    start = len("🩺 reports ".encode())
    fact = {"span": [start, start + len(b"breathing")]}
    assert _check_citations(text, [fact]) == (1, 1)
    assert _check_citations(text, [{"span": [0, 2]}]) == (1, 0)


def test_reservoir_is_deterministic_and_unique(tmp_path):
    path = tmp_path / "mini.tsv"
    path.write_text(
        '"id"\t"Narrative_1"\n'
        + "".join(f'"{i}"\t"case {i} SOB"\n' for i in range(30)),
        encoding="utf-8",
    )
    a, _, _ = _reservoir(path, 1, seed=7, size=10)
    b, _, _ = _reservoir(path, 1, seed=7, size=10)
    assert a == b
    assert len({i for i, _ in a}) == 10


def test_cue_counts_are_aggregate_only():
    sample = [(0, "SOB and chest pain"), (1, "confused, clammy skin")]
    assert _cue_counts(sample) == {
        "chest_pressure": 1,
        "confusion": 1,
        "dyspnea": 1,
        "sweating": 1,
    }


def test_external_cli_aggregates_two_disjoint_cohorts(tmp_path, capsys, monkeypatch):
    import json

    from test_selective import export

    from adj_er_research import neiss

    path = tmp_path / "mini.tsv"
    entry = "synthetic-only-marker confusion SOB chest pressure sweating"
    path.write_text(
        '"Case"\t"Narrative_1"\n'
        + "".join(f'"record-{i}"\t"{entry} {i}"\n' for i in range(12))
    )
    monkeypatch.setattr(neiss, "SAMPLE_SIZE", 4)
    monkeypatch.setattr(neiss, "EXPECTED_TSV_SHA256", neiss.sha256(path))
    model = tmp_path / "reader"
    export(model, overlay=False)
    neiss.main(["--tsv", str(path), "--model", f"baseline={model}"])
    output = capsys.readouterr().out
    report = json.loads(output)
    assert report["sampling"]["cohorts_disjoint_by_record"]
    assert all(
        cohort["models"]["baseline"]["notes"] == 4
        for cohort in report["cohorts"].values()
    )
    assert "synthetic-only-marker" not in output and "record-0" not in output

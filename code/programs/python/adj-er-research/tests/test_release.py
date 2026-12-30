import json
import subprocess
import sys
import tarfile
from pathlib import Path

import pytest
from test_selective import export

from adj_er_research.release import build_release, sha256

PACKAGE = Path(__file__).resolve().parents[1] / "src" / "adj_er_research"


def write_json(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False) + "\n", encoding="utf-8")


def row(name, text, phrase):
    raw = text.encode()
    start = raw.index(phrase.encode())
    return {
        "id": name,
        "input": text,
        "facts": [
            {"field": "confusion", "value": "present", "span": [start, len(raw)]}
        ],
    }


def test_release_is_deterministic_and_runs_without_installed_package(tmp_path):
    baseline, model, challenge, audit = (
        tmp_path / name for name in ("baseline", "model", "challenge", "audit")
    )
    export(baseline, overlay=False)
    export(model, overlay=True)
    challenge.mkdir()
    audit.mkdir()
    for split in ("train", "dev", "test"):
        write_json(baseline / f"{split}.jsonl", row(split, "⚑ new confusion", "new"))
    write_json(baseline / "metrics.json", {})
    write_json(challenge / "challenge.jsonl", row("challenge", "⚑ confusion", "⚑"))
    write_json(challenge / "temporal.json", [])
    write_json(
        challenge / "manifest.json",
        {
            "sha256": sha256(challenge / "challenge.jsonl"),
            "temporal_sha256": sha256(challenge / "temporal.json"),
            "count": 1,
            "facts": 1,
        },
    )
    write_json(audit / "audit.jsonl", row("fresh", "é now mixed up", "now"))
    write_json(
        audit / "manifest.json",
        {"sha256": sha256(audit / "audit.jsonl"), "count": 1, "facts": 1},
    )
    original = (baseline / "train.jsonl").read_bytes()
    (model / "train.jsonl").write_bytes(
        original
        + (json.dumps(row("extra", "⚑ disoriented", "disoriented")) + "\n").encode()
    )
    metrics = tmp_path / "summary.json"
    write_json(
        metrics,
        {
            "exact_programs": 3,
            "program_file": "case.adj",
            "input": "example",
            "case-123": {"tp": 3},
            "fp": [4, 1],
        },
    )

    def build(out):
        return build_release(
            baseline,
            model,
            challenge,
            PACKAGE,
            out,
            [metrics],
            curriculum_run=model,
            audit_folder=audit,
        )

    with pytest.raises(ValueError, match="outside every source"):
        build(model / "nested")
    first = build(tmp_path / "first")
    second = build(tmp_path / "second")
    assert first["archive_sha256"] == second["archive_sha256"]
    assert first["augmented_train_count"] == 2
    with tarfile.open(first["archive"]) as archive:
        assert all(member.isfile() and member.mtime == 0 for member in archive)
    model_root = tmp_path / "first" / "huggingface" / "model"
    assert json.loads((model_root / "results.json").read_text())["files"][
        "summary"
    ] == {"exact_programs": 3}
    assert first["audit_count"] == 1
    report = tmp_path / "read.jsonl"
    subprocess.run(
        [
            sys.executable,
            "-I",
            "-S",
            "-B",
            str(model_root / "offline_replay.py"),
            "--model-dir",
            str(model_root),
            "--input",
            str(model_root / "examples.jsonl"),
            "--output",
            str(report),
        ],
        cwd=tmp_path,
        check=True,
    )
    result = json.loads(report.read_text())
    assert result["id"] == "challenge"
    assert result["routes"] == ["symptom", "measurement"]
    assert result["facts"]


def test_aggregate_preserves_only_schema_routing_totals():
    from adj_er_research.release import _aggregate

    value = {
        "routing_recall": {
            "symptom": [2, 3],
            "measurement": [5, 3],
            "record-0": [1, 1],
        },
        "record-0": {"notes": 2},
    }
    assert _aggregate(value) == {"routing_recall": {"symptom": [2, 3]}}

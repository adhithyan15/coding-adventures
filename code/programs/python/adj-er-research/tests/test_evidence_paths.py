"""Verify that evidence aliases are rejected before writing any case files."""

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from adj_er_research import adj, temporal
from adj_er_research.release import _offline_replay_script

PACKAGE = Path(__file__).resolve().parents[1] / "src" / "adj_er_research"


@pytest.mark.parametrize("names", [("Intake.txt", "intake.txt"), ("CASE.ADJ",), ("Evidence.JSON",)])
def test_single_case_rejects_filename_aliases(tmp_path, names):
    destination = tmp_path / "case"
    with pytest.raises(ValueError, match="source names"):
        adj.execute(destination, [(name, b"synthetic note", []) for name in names], None)
    assert not destination.exists()


def test_case_compiler_keeps_the_original_source_spelling():
    finding = {"field": "confusion", "value": "present", "span": [4, 13]}
    raw = "🧾confusion".encode()
    program, observations = adj.compile_case(
        [("Nurse.TXT", raw, [finding]), ("Measurement.txt", raw, [])]
    )
    assert observations == [{**finding, "source": "Nurse.TXT#f0", "quote": "confusion"}]
    assert 'source "Nurse.TXT#f0" locator "confusion=4:13"' in program


@pytest.mark.parametrize(
    "names", [("Intake.txt", "INTAKE.TXT"), ("ASSUMPTION.TXT",), ("EVIDENCE.JSON",)]
)
def test_sensitivity_checks_aliases_before_reading_sources(tmp_path, names):
    evidence = [{"file": name} for name in names]
    (tmp_path / "evidence.json").write_text(json.dumps(evidence))
    destination = tmp_path / "alternatives"
    with pytest.raises(ValueError, match="original evidence names"):
        adj.sensitivity(tmp_path, destination, None)
    assert not destination.exists()


def episode(identifier, names):
    return {
        "id": identifier,
        "sources": [
            {"file": name, "input": "synthetic note", "facts": []} for name in names
        ],
        "supersedes": [],
    }


def test_temporal_episode_reserves_its_annotation_file(tmp_path):
    destination = tmp_path / "result"
    with pytest.raises(ValueError, match="source names"):
        temporal.execute_episode(episode("one", ["Amendments.JSON"]), destination, None)
    assert not destination.exists()


@pytest.mark.parametrize(
    ("cases", "message"),
    [
        ([episode("One", ["note.txt"]), episode("one", ["note.txt"])], "episode names"),
        ([episode("one", ["note.txt"]), episode("two", ["Note.txt", "note.TXT"])], "source names"),
    ],
)
def test_temporal_checks_all_names_before_writing(tmp_path, cases, message):
    source = tmp_path / "cases.json"
    source.write_text(json.dumps(cases))
    destination = tmp_path / "result"
    with pytest.raises(ValueError, match=message):
        temporal.main(
            ["--cases", str(source), "--output", str(destination), "--adj-cli", "adj-lang-cli"]
        )
    assert not destination.exists()


@pytest.mark.parametrize("alias", ["hardlink", "report", "source"])
def test_offline_replay_refuses_output_aliases_before_inference(tmp_path, alias):
    script = tmp_path / "offline_replay.py"
    script.write_text(_offline_replay_script(), encoding="utf-8")
    evidence = tmp_path / "evidence"
    source = tmp_path / "notes.jsonl"
    report = tmp_path / "report.jsonl"
    native = []
    if alias == "source":
        source = evidence / "000000" / "intake.txt"
        source.parent.mkdir(parents=True)
    if alias == "report":
        report = evidence / "000000" / "Case.ADJ"
    if alias != "hardlink":
        native = ["--adj-cli", "adj-lang-cli", "--evidence-dir", str(evidence)]
    original = b'{"id":"one","input":"synthetic note"}\n'
    source.write_bytes(original)
    if alias == "hardlink":
        os.link(source, report)
    result = subprocess.run(
        [
            sys.executable, "-I", "-S", "-B", str(script),
            "--source-package", str(PACKAGE), "--model-dir", str(tmp_path / "absent-model"),
            "--input", str(source), "--output", str(report), *native,
        ],
        cwd=tmp_path, check=False, capture_output=True, text=True,
    )
    assert result.returncode == 2
    assert "input, output and generated evidence must be distinct paths" in result.stderr
    assert source.read_bytes() == original
    if alias == "hardlink":
        assert report.read_bytes() == original
    else:
        assert not report.exists()

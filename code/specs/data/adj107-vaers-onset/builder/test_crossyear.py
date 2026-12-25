"""Tests for the cross-year near-duplicate exclusion (README 19.3 item 2).

The narratives are short structural fixtures, never VAERS text (README 2.4).
"""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import crossyear  # noqa: E402

TEMPLATE = " ".join(f"word{i}" for i in range(60))
OTHER = " ".join(f"other{i}" for i in range(60))
THIRD = " ".join(f"third{i}" for i in range(60))


def rec(uid: str, split: str, text: str, numdays: int | None = 1, label: dict | None = None) -> dict:
    return {"id": uid, "split": split, "text": text, "numdays": numdays, "label": label,
            "vax_date_span": None, "onset_date_span": None}


def test_identical_and_near_identical_match_and_unrelated_does_not():
    near = TEMPLATE + " extra"            # one new shingle among 57: Jaccard about 0.98
    assert crossyear.matches([TEMPLATE, TEMPLATE.upper(), near, OTHER], [TEMPLATE]) == [True, True, True, False]


def test_a_half_shared_text_is_below_the_threshold():
    half = " ".join(TEMPLATE.split()[:30] + OTHER.split()[:30])
    assert crossyear.matches([half], [TEMPLATE]) == [False]


def test_the_match_may_be_any_reference_row():
    assert crossyear.matches([THIRD], [TEMPLATE, OTHER, THIRD]) == [True]


@pytest.mark.parametrize(("target", "reference"), [([], ["a"]), (["a"], [])])
def test_an_empty_side_is_refused(target, reference):
    with pytest.raises(crossyear.CrossYearError):
        crossyear.matches(target, reference)


def test_2019_test_rows_are_not_part_of_the_reference():
    old = [rec("1#", "train", OTHER), rec("2#", "dev", THIRD), rec("3#", "test", TEMPLATE)]
    ids, counts = crossyear.exclude([rec("9#", "test", TEMPLATE), rec("8#", "test", THIRD)], old)
    assert ids == ["8#"]
    assert counts["reference_rows_2019"] == 2


def test_counts_cover_each_population():
    label = {"byte_start": 0, "byte_end": 5}
    new = [rec("1#", "test", TEMPLATE, label=label), rec("2#", "test", OTHER, numdays=None),
           rec("3#", "train", TEMPLATE)]
    ids, counts = crossyear.exclude(new, [rec("7#", "train", TEMPLATE)])
    assert ids == ["1#", "3#"]
    test = counts["splits"]["test"]
    assert test["rows"] == {"total": 2, "excluded": 1}
    assert test["p_all"] == {"total": 1, "excluded": 1}
    assert test["labels"] == {"total": 1, "excluded": 1}
    assert test["phrase_answerable"] == {"total": 1, "excluded": 1}
    assert test["date_answerable"] == {"total": 0, "excluded": 0}
    assert counts["splits"]["train"]["rows"] == {"total": 1, "excluded": 1}


def test_duplicate_row_ids_are_refused():
    with pytest.raises(crossyear.CrossYearError):
        crossyear.exclude([rec("1#", "test", OTHER)] * 2, [rec("7#", "train", TEMPLATE)])


def write(path: Path, records: list[dict]) -> str:
    path.write_bytes("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in records).encode("utf-8"))
    return hashlib.sha256(path.read_bytes()).hexdigest()


def args(tmp_path: Path, h18: str, h19: str, out: Path) -> list[str]:
    return ["--reports-2018", str(tmp_path / "new.jsonl"), "--sha256-2018", h18,
            "--reports-2019", str(tmp_path / "old.jsonl"), "--sha256-2019", h19, "--out", str(out)]


def test_main_writes_private_ids_and_counts_without_ids_or_text(tmp_path, capsys):
    # U+2028 is a line break to str.splitlines() but not to the record format.
    h18 = write(tmp_path / "new.jsonl", [rec("12345#", "test", TEMPLATE + "\u2028")])
    h19 = write(tmp_path / "old.jsonl", [rec("7#", "train", TEMPLATE)])
    assert crossyear.main(args(tmp_path, h18, h19, tmp_path)) == 0
    ids = tmp_path / "crossyear-excluded.ids.json"
    assert json.loads(ids.read_text(encoding="utf-8")) == ["12345#"]
    assert ids.stat().st_mode & 0o777 == 0o600
    text = (tmp_path / "crossyear.json").read_text(encoding="utf-8")
    assert "12345" not in text and "word1" not in text
    assert json.loads(text)["excluded_ids_file_sha256"] == hashlib.sha256(ids.read_bytes()).hexdigest()
    assert "12345" not in capsys.readouterr().out


def test_main_refuses_a_wrong_digest(tmp_path):
    h18 = write(tmp_path / "new.jsonl", [rec("1#", "test", TEMPLATE)])
    write(tmp_path / "old.jsonl", [rec("7#", "train", TEMPLATE)])
    with pytest.raises(SystemExit, match="refused"):
        crossyear.main(args(tmp_path, h18, "0" * 64, tmp_path))
    assert not (tmp_path / "crossyear.json").exists()


def test_main_refuses_a_missing_or_in_repo_output(tmp_path):
    with pytest.raises(SystemExit, match="existing directory"):
        crossyear.main(args(tmp_path, "a", "b", tmp_path / "missing"))
    with pytest.raises(SystemExit, match="git working tree"):
        crossyear.main(args(tmp_path, "a", "b", Path(__file__).resolve().parent))

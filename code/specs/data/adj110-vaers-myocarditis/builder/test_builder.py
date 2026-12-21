"""Tests for the ADJ110 builder and seed screen. The zip is built in memory from short
structural fixture rows written for the tests. They are test inputs, not training data,
and not VAERS data.
"""

from __future__ import annotations

import csv
import hashlib
import io
import json
import os
import sys
import zipfile

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import build as B  # noqa: E402
import screen as S  # noqa: E402

DATA_COLS = ["VAERS_ID", "AGE_YRS", "SEX", "SYMPTOM_TEXT", "VAX_DATE", "ONSET_DATE", "NUMDAYS", "LAB_DATA",
             "CUR_ILL", "HISTORY", "ORDER"]
VAX_COLS = ["VAERS_ID", "VAX_TYPE", "VAX_MANU", "VAX_DOSE_SERIES", "ORDER"]


def csv_bytes(cols, rows) -> bytes:
    out = io.StringIO(newline="")
    w = csv.DictWriter(out, cols, lineterminator="\r\n")
    w.writeheader()
    for r in rows:
        w.writerow({k: r.get(k, "") for k in cols})
    return out.getvalue().encode("latin-1")


DATA_ROWS = [
    {"VAERS_ID": "1", "AGE_YRS": "17", "SEX": "M", "SYMPTOM_TEXT": "Chest pain, troponin elevated. Myocarditis.",
     "LAB_DATA": "troponin 2.1 ng/mL", "ORDER": "1"},
    {"VAERS_ID": "2", "AGE_YRS": "40", "SYMPTOM_TEXT": "Chest pain. ECG normal.", "ORDER": "1"},
    {"VAERS_ID": "3", "AGE_YRS": "30", "SYMPTOM_TEXT": "Chest pain only.", "LAB_DATA": "trop negative", "ORDER": "1"},
    {"VAERS_ID": "4", "AGE_YRS": "8", "SYMPTOM_TEXT": "Pericarditis diagnosed.", "HISTORY": "asthma", "ORDER": "1"},
    {"VAERS_ID": "5", "AGE_YRS": "", "SYMPTOM_TEXT": "Myocarditis after flu shot.", "ORDER": "1"},     # not mRNA
    {"VAERS_ID": "6", "AGE_YRS": "abc", "SYMPTOM_TEXT": "Perimyocarditis.", "NUMDAYS": "2", "ORDER": "1"},
]
VAX_ROWS = [
    {"VAERS_ID": "1", "VAX_TYPE": "COVID19", "VAX_MANU": "PFIZER\\BIONTECH", "VAX_DOSE_SERIES": "2"},
    {"VAERS_ID": "2", "VAX_TYPE": "COVID19", "VAX_MANU": "MODERNA", "VAX_DOSE_SERIES": "1"},
    {"VAERS_ID": "3", "VAX_TYPE": "COVID19", "VAX_MANU": "MODERNA"},
    {"VAERS_ID": "4", "VAX_TYPE": "COVID19", "VAX_MANU": "PFIZER\\BIONTECH", "VAX_DOSE_SERIES": "1"},
    {"VAERS_ID": "5", "VAX_TYPE": "FLU4", "VAX_MANU": "SANOFI PASTEUR"},
    {"VAERS_ID": "6", "VAX_TYPE": "COVID19", "VAX_MANU": "JANSSEN"},
    {"VAERS_ID": "6", "VAX_TYPE": "COVID19", "VAX_MANU": "MODERNA", "VAX_DOSE_SERIES": "3"},
]


def make_zip(data_rows=DATA_ROWS, extra: dict | None = None, tamper: str | None = None):
    members = {"2021VAERSData/2021VAERSDATA.csv": csv_bytes(DATA_COLS, data_rows),
               "2021VAERSData/2021VAERSVAX.csv": csv_bytes(VAX_COLS, VAX_ROWS),
               "2021VAERSData/2021VAERSSYMPTOMS.csv": b"VAERS_ID\r\n"}
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        zf.writestr("2021VAERSData/", b"")
        zf.writestr("__MACOSX/2021VAERSData/._2021VAERSDATA.csv", b"\x00\x05\x16\x07")
        for k, v in members.items():
            zf.writestr(k, v)
        for k, v in (extra or {}).items():
            zf.writestr(k, v)
    raw = buf.getvalue()
    ent = {"year": "2021", "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest(),
           "members": {k: len(v) + (1 if tamper == k else 0) for k, v in members.items()}}
    return raw, ent


def run(raw, ent):
    with zipfile.ZipFile(io.BytesIO(raw)) as zf:
        return B.build(zf, "2021VAERSData.zip", ent)


# ---------------------------------------------------------------------------------------
# The seed screen
# ---------------------------------------------------------------------------------------

@pytest.mark.parametrize("text,expected,passes", [
    ("Myocarditis confirmed.", {"myo"}, True),
    ("peri myocarditis", {"myo"}, True),
    ("Myopericarditis", {"myo"}, True),
    ("acute pericarditis", {"peri"}, True),
    ("chest pain and troponin 0.5", {"chest", "trop"}, True),
    ("chest tightness, ECG done", {"chest", "test"}, True),
    ("chest pain", {"chest"}, False),
    ("troponin and echo normal", {"trop", "test"}, False),
    ("TnI high, chest pressure", {"trop", "chest"}, True),
    ("echocardiography", set(), False),               # \\b(echo)\\b does not match inside a word
    ("", set(), False),
])
def test_seed_screen(text, expected, passes):
    h = S.hits(text)
    assert h == expected and S.passes(h) is passes


def test_screen_refuses_overlong_text():
    with pytest.raises(ValueError):
        S.hits("x" * (S.MAX_TEXT + 1))


@pytest.mark.parametrize("t,m,out", [("COVID19", "PFIZER\\BIONTECH", "pfizer"), ("COVID19 ", "MODERNA", "moderna"),
                                     ("COVID19", "JANSSEN", None), ("FLU4", "MODERNA", None), (None, None, None)])
def test_mrna_manufacturer(t, m, out):
    assert S.mrna_manufacturer(t, m) == out


# ---------------------------------------------------------------------------------------
# The builder
# ---------------------------------------------------------------------------------------

def test_build_screens_mrna_reports_and_keeps_fields():
    raw, ent = make_zip()
    kept, summary = run(raw, ent)
    ids = {k["vaers_id"] for k in kept}
    assert ids == {"1", "2", "4", "6"}             # 3: chest only; 5: not mRNA
    one = next(k for k in kept if k["vaers_id"] == "1")
    assert one["lab"] == "troponin 2.1 ng/mL" and one["age_yrs"] == 17.0 and one["manufacturer"] == ["pfizer"]
    assert one["dose_series"] == ["2"] and one["hits"] == ["chest", "myo", "trop"] and one["lab_hits"] == ["trop"]
    six = next(k for k in kept if k["vaers_id"] == "6")
    assert six["age_yrs"] is None and six["numdays"] == 2.0 and six["manufacturer"] == ["moderna"]
    c = summary["counts"]
    assert c["rows"] == 6 and c["rows_mrna"] == 5 and summary["screened"] == 4
    assert c["age_under_12"] == 1 and c["age_missing"] == 1 and c["nonempty_history"] == 1
    assert sum(c[f"split_{s}"] for s in ("train", "dev", "test") if f"split_{s}" in c) == 4
    assert "text" not in json.dumps(summary) or "SYMPTOM" not in json.dumps(summary)
    for k in kept:
        assert k["split"] == B.split_of(k["group"])


def test_summary_has_no_text_or_ids():
    raw, ent = make_zip()
    _, summary = run(raw, ent)
    blob = json.dumps(summary)
    for row in DATA_ROWS:
        assert row["SYMPTOM_TEXT"] not in blob
    assert "#1" not in blob


def test_troponin_only_in_lab_data_is_counted():
    rows = [{"VAERS_ID": "1", "SYMPTOM_TEXT": "Myocarditis.", "LAB_DATA": "Troponin I 3.0", "ORDER": "1"}]
    raw, ent = make_zip(rows)
    _, summary = run(raw, ent)
    assert summary["counts"]["troponin_only_in_lab_data"] == 1


def test_split_buckets_follow_the_salt():
    counts = {"train": 0, "dev": 0, "test": 0}
    for i in range(20000):
        counts[B.split_of(str(i))] += 1
    assert 0.68 < counts["train"] / 20000 < 0.72 and 0.13 < counts["dev"] / 20000 < 0.17
    assert B.split_of("123") == B.split_of("123")


def test_near_duplicates_share_a_group():
    text = "This spontaneous case was reported by a physician and describes myocarditis in a patient " * 3
    rows = [{"VAERS_ID": str(i), "SYMPTOM_TEXT": text + str(i), "ORDER": "1"} for i in (1, 2)]
    global VAX_ROWS
    saved = VAX_ROWS
    try:
        VAX_ROWS = [{"VAERS_ID": "1", "VAX_TYPE": "COVID19", "VAX_MANU": "MODERNA"},
                    {"VAERS_ID": "2", "VAX_TYPE": "COVID19", "VAX_MANU": "MODERNA"}]
        raw, ent = make_zip(rows)
        kept, _ = run(raw, ent)
    finally:
        VAX_ROWS = saved
    assert len({k["group"] for k in kept}) == 1 and len({k["split"] for k in kept}) == 1


def test_duplicate_row_ids_fail():
    rows = DATA_ROWS + [dict(DATA_ROWS[0])]
    raw, ent = make_zip(rows)
    with pytest.raises(B.BuildError):
        run(raw, ent)


def test_unexpected_members_fail_closed():
    raw, ent = make_zip(extra={"2021VAERSData/evil.py": b"print(1)"})
    with pytest.raises(B.BuildError, match="unexpected"):
        run(raw, ent)


def test_member_size_mismatch_fails():
    raw, ent = make_zip(tamper="2021VAERSData/2021VAERSDATA.csv")
    with pytest.raises(B.BuildError, match="size"):
        run(raw, ent)


def test_missing_member_fails():
    raw, ent = make_zip()
    ent["members"]["2021VAERSData/2021VAERSOTHER.csv"] = 5
    with pytest.raises(B.BuildError, match="missing"):
        run(raw, ent)


def test_manifest_entry_matches_digest_and_size():
    raw, ent = make_zip()
    manifest = {"zips": {"z.zip": ent}}
    assert B.manifest_entry(ent["sha256"], len(raw), manifest)[0] == "z.zip"
    with pytest.raises(B.BuildError):
        B.manifest_entry(ent["sha256"], len(raw) + 1, manifest)
    with pytest.raises(B.BuildError):
        B.manifest_entry("0" * 64, len(raw), manifest)


def test_sha256_fh_reads_from_the_start_and_rewinds():
    fh = io.BytesIO(b"abc")
    fh.seek(2)
    assert B.sha256_fh(fh) == (hashlib.sha256(b"abc").hexdigest(), 3) and fh.tell() == 0


def test_numbers():
    assert B._number("12.5") == 12.5 and B._number("") is None and B._number("nan") is None
    assert B._number("1e9") is None and B._number("x") is None


def test_main_writes_private_reports_and_refuses_repo_paths(tmp_path):
    raw, ent = make_zip()
    z = tmp_path / "z.zip"
    z.write_bytes(raw)
    m = tmp_path / "m.json"
    m.write_text(json.dumps({"zips": {"z.zip": ent}}))
    out = tmp_path / "out"
    out.mkdir()
    s = tmp_path / "s.json"
    assert B.main(["--zip", str(z), "--manifest", str(m), "--out", str(out), "--summary", str(s)]) == 0
    assert (out / "reports.jsonl").stat().st_mode & 0o777 == 0o600
    assert json.loads(s.read_text())["screened"] == 4
    with pytest.raises(SystemExit):
        B.main(["--zip", str(z), "--manifest", str(m), "--out", HERE, "--summary", str(s)])

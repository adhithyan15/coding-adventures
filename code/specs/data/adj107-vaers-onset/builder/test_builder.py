"""Tests for the ADJ107 phase-1 builder.

The narratives below are short *structural fixtures* written for these tests: each exists
to trip one rule. They are test inputs, never training data (README 2.4), and the dataset
builder never reads this file.
"""

from __future__ import annotations

import hashlib
import io
import json
import sys
import zipfile
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import audit  # noqa: E402
import build  # noqa: E402
import groups  # noqa: E402
import onset  # noqa: E402
import paths  # noqa: E402


def one(text: str) -> onset.Phrase:
    ps = onset.phrases(text)
    assert len(ps) == 1, ps
    return ps[0]


# --- grammar -------------------------------------------------------------------------------

@pytest.mark.parametrize("text,lo,hi,fam", [
    ("3 days after the shot", 3, 3, "days"),
    ("two days post vaccination", 2, 2, "days"),
    ("2 to 3 days post injection", 2, 3, "days"),
    ("1-3 days after the vaccine", 1, 3, "days"),
    ("less than a day after receiving it", 0, 1, "days"),
    ("under 2 days after the dose", 0, 2, "days"),
    ("the next day", 1, 1, "relative_day"),
    ("the following morning", 1, 1, "relative_day"),
    ("same evening", 0, 0, "relative_day"),
    ("within 10 minutes of", 0, 0, "within"),
    ("within 24 hours of", 0, 1, "within"),
    ("within a few hours of", 0, 1, "within"),
    ("5 minutes after", 0, 1, "sub_day"),
    ("12 hours after", 0, 1, "sub_day"),
    ("48 hours after", 1, 3, "sub_day"),
    ("24-48 hrs after", 0, 3, "sub_day"),
    ("less than 30 hours after", 0, 2, "sub_day"),
    ("less than 5 minutes after", 0, 1, "sub_day"),
    ("2 weeks later", 11, 17, "weeks"),
    ("a week after", 4, 10, "weeks"),
    ("less than a week after", 0, 7, "weeks"),
])
def test_stated_intervals(text, lo, hi, fam):
    m = onset.PHRASE.search(text)
    assert m is not None
    assert onset.stated(m) == (lo, hi)
    assert onset.family(m) == fam


def test_decimal_is_not_a_phrase():
    assert onset.PHRASE.search("stored for 3.5 hours from noon") is None


def test_overlap():
    assert onset.overlap((0, 1), (1, 3))
    assert not onset.overlap((0, 0), (1, 1))


# --- context filter ------------------------------------------------------------------------

@pytest.mark.parametrize("text,keep", [
    ("2 days after the vaccine she developed a rash", True),           # anchored + onset verb
    ("Chest pain 9 days post vaccination", True),                       # anchored, no cue
    ("Speech returned 2 minutes after passing out", False),             # R2: not anchored to vaccination
    ("Lasted about 2 hours from onset", False),                         # R2 / duration
    ("We kept him lying down for 15 minutes after injection", False),   # R3: duration
    ("Symptoms persisting at 25 hours after injection", False),         # persistence cue nearest
    ("The rash resolved the next day", False),                          # recovery
    ("The area was much better the next day", False),                   # recovery (v2 word)
    ("Symptoms went away within 10 minutes of vaccine", False),         # recovery (v2 words)
    ("On the same day, the patient also received another vaccine", False),  # co-administration
    ("On the same day the patient left the room", False),               # relative day, no onset verb
    ("On the same day, after vaccination, the patient developed redness", True),
    ("She took ibuprofen the same day", False),                          # drug cue
    ("Fever within 12 hours of vaccines", True),                         # within + vaccine word
    ("Fever within 12 hours", False),                                    # within, nothing else
    ("2 days later she noticed swelling", True),                         # later + onset verb
    ("2 days later the clinic called", False),                           # later, no onset verb
])
def test_context(text, keep):
    assert one(text).context is keep


def test_second_disagreeing_interval_in_sentence_drops_both():
    ps = onset.phrases("On the same day, 6 months and 18 days after vaccination, she developed allergies")
    assert [p.context for p in ps] == [False, False]


def test_started_on_is_a_drug_not_an_onset():
    assert one("On the same day she started on antibiotics").context is False


def test_sentence_bounds():
    t = "First sentence here. The next day she developed hives. Third"
    m = onset.PHRASE.search(t)
    lo, hi = onset.sentence_bounds(t, m.start(), m.end())
    assert t[lo:hi].strip() == "The next day she developed hives"


# --- NUMDAYS, labels, A0, scoring ----------------------------------------------------------

@pytest.mark.parametrize("nd,vax,ons,want", [
    ("2", "01/01/2019", "01/03/2019", 2),
    ("2.0", "01/01/2019", "01/03/2019", 2),
    ("3", "01/01/2019", "01/03/2019", None),      # disagrees with the dates
    ("-1", "01/02/2019", "01/01/2019", None),
    ("1.5", "01/01/2019", "01/03/2019", None),
    ("", "01/01/2019", "01/03/2019", None),
    (None, "01/01/2019", "01/03/2019", None),
    ("x", "01/01/2019", "01/03/2019", None),
    ("2", "", "01/03/2019", None),
    ("2", "2019-01-01", "01/03/2019", None),
])
def test_valid_numdays(nd, vax, ons, want):
    assert onset.valid_numdays(nd, vax, ons) == want


def test_label_reasons():
    assert onset.onset_label("anything", None) == (None, "no_numdays")
    assert onset.onset_label("rash on arm", 2) == (None, "no_phrase")
    assert onset.onset_label("2 days after the shot she developed a rash", 5) == (None, "none_agree")
    two = "2 days after the shot she developed a rash. 2 days after the vaccine she noticed hives"
    assert onset.onset_label(two, 2) == (None, "several_agree")
    assert onset.onset_label("The rash resolved the next day", 1) == (None, "context_filtered")
    lab, why = onset.onset_label("2 days after the shot she developed a rash", 2)
    assert why == "labelled" and (lab.lo, lab.hi, lab.family) == (2, 2, "days")


def test_label_bytes_are_utf8_offsets():
    text = "Brand\u00ae given. 2 days after the shot she developed a rash"
    lab, _ = onset.onset_label(text, 2)
    raw = text.encode("utf-8")
    assert raw[lab.byte_start:lab.byte_end] == b"2 days after"
    assert lab.byte_start == text.index("2 days") + 1        # the (R) sign is two UTF-8 bytes


def test_a0_answers_only_with_one_candidate():
    assert onset.a0_answer("2 days after the shot she developed a rash")[:2] == (2, 2)
    assert onset.a0_answer("no interval here") is None
    two = "2 days after the shot she developed a rash. 4 days after the vaccine she noticed hives"
    assert onset.a0_answer(two) is None


def test_score():
    assert onset.score(None, 3) == "abstain"
    assert onset.score((2, 4), 3) == "right"
    assert onset.score((0, 1), 3) == "wrong"


# --- dates ---------------------------------------------------------------------------------

def test_date_label():
    import datetime as dt
    d = dt.date(2019, 3, 15)
    t = "Vaccinated 3/15/2019 at the clinic"
    b0, b1 = onset.date_label(t, d)
    assert t.encode()[b0:b1] == b"3/15/2019"
    assert onset.date_label("On March 15th, 2019 she got it", d) is not None
    assert onset.date_label("3/15/2019 and again 3/15/19", d) is None          # twice
    assert onset.date_label("given 3/4/2019", dt.date(2019, 3, 4)) is None    # ambiguous order
    assert onset.date_label("given 3/3/2019", dt.date(2019, 3, 3)) is not None
    assert onset.date_label("anything", None) is None
    assert onset.parse_date("13/45/2019") is None and onset.parse_date(None) is None


# --- grouping and split --------------------------------------------------------------------

LONG = ("the patient received the vaccine in the left arm and later that week developed a large "
        "red swollen area around the site with warmth and pain that lasted several days")


def test_groups_identical_near_and_distinct():
    ids = ["0000003", "0000001", "0000002", "0000004"]
    texts = [LONG, LONG.upper(), LONG + " also mild fever", "completely different short note about dizziness"]
    keys = groups.group_keys(ids, texts)
    assert keys[0] == keys[1] == keys[2] == "0000001"
    assert keys[3] == "0000004"


def test_groups_versions_share_a_group_and_order_does_not_matter():
    ids = ["0000009#1", "0000009#2", "0000005#1"]
    bases = ["0000009", "0000009", "0000005"]
    texts = ["fever", "rash on the leg", "headache"]
    k1 = groups.group_keys(ids, texts, bases)
    assert k1 == ["0000009", "0000009", "0000005"]
    k2 = groups.group_keys(ids[::-1], texts[::-1], bases[::-1])
    assert k2 == k1[::-1]


def test_groups_errors_and_empty():
    with pytest.raises(ValueError):
        groups.group_keys(["a", "a"], ["x", "y"])
    with pytest.raises(ValueError):
        groups.group_keys(["a"], ["x"], ["a", "b"])
    assert groups.group_keys([], []) == []


def test_split_is_deterministic_and_roughly_80_10_10():
    from collections import Counter
    c = Counter(groups.split_of(f"{i:07d}") for i in range(5000))
    assert groups.split_of("0000001") == groups.split_of("0000001")
    assert 0.75 < c["train"] / 5000 < 0.85 and 0.07 < c["dev"] / 5000 < 0.13 and 0.07 < c["test"] / 5000 < 0.13


def test_shingles_short_text_is_one_shingle():
    assert len(groups.shingles("a b c")) == 1
    assert groups.normalise("  A\n b ") == "a b"


# --- build (in-memory zip) -----------------------------------------------------------------

HEAD = ("VAERS_ID,SYMPTOM_TEXT,VAX_DATE,ONSET_DATE,NUMDAYS,SPLTTYPE,ORDER\n")


def make_zip(rows: list[str], vax: str = "VAERS_ID,VAX_TYPE\n0000001,VARZOS\n") -> tuple[bytes, dict]:
    members = {
        "2019VAERSDATA.csv": (HEAD + "".join(rows)).encode("latin-1"),
        "2019VAERSSYMPTOMS.csv": b"VAERS_ID,SYMPTOM1\n",
        "2019VAERSVAX.csv": vax.encode("latin-1"),
    }
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        for n, b in members.items():
            zf.writestr(n, b)
    data = buf.getvalue()
    manifest = {"zips": {"2019VAERSData.zip": {"year": "2019", "bytes": len(data),
                                               "sha256": hashlib.sha256(data).hexdigest(),
                                               "members": {n: len(b) for n, b in members.items()}}}}
    return data, manifest


ROWS = [
    '0000001,"2 days after the shot she developed a rash",01/01/2019,01/03/2019,2,,1\n',
    '0000002,"rash on arm",01/01/2019,01/01/2019,0,MFR123,1\n',
    '0000002,"rash on arm, follow-up",01/01/2019,01/01/2019,0,MFR123,2\n',
    '0000003,"the next day she noticed hives",,,,,1\n',
]


def test_build_counts_and_records():
    data, manifest = make_zip(ROWS)
    recs, summary = build.build(data, manifest)
    assert len(recs) == 4 and summary["distinct_vaers_ids"] == 3
    r1 = recs[0]
    assert r1["label"]["lo"] == 2 and r1["reason"] == "labelled" and r1["varzos"] is True
    assert recs[1]["group"] == recs[2]["group"] == "0000002" and recs[1]["manufacturer"] is True
    assert recs[3]["reason"] == "no_numdays" and recs[3]["a0"]["lo"] == 1
    c = summary["counts"]
    assert c["rows"] == 4 and c["reason_labelled"] == 1
    assert not any(k.startswith(("a0_test", "a0_label_test")) for k in c)


def test_build_refuses_unknown_zip_and_size_mismatches():
    data, manifest = make_zip(ROWS)
    with pytest.raises(build.BuildError, match="not in the manifest"):
        build.build(data + b"x", manifest)
    bad = json.loads(json.dumps(manifest))
    bad["zips"]["2019VAERSData.zip"]["bytes"] += 1
    with pytest.raises(build.BuildError, match="size"):
        build.build(data, bad)
    bad = json.loads(json.dumps(manifest))
    bad["zips"]["2019VAERSData.zip"]["members"]["2019VAERSVAX.csv"] += 1
    with pytest.raises(build.BuildError, match="2019VAERSVAX.csv"):
        build.build(data, bad)
    bad = json.loads(json.dumps(manifest))
    bad["zips"]["2019VAERSData.zip"]["members"]["extra.csv"] = 1
    with pytest.raises(build.BuildError, match="members"):
        build.build(data, bad)


def test_build_refuses_duplicate_row_ids():
    data, manifest = make_zip(ROWS + [ROWS[0]])
    with pytest.raises(build.BuildError, match="duplicate"):
        build.build(data, manifest)


def test_main_writes_two_files_and_checks_out(tmp_path):
    data, manifest = make_zip(ROWS)
    z = tmp_path / "in.zip"
    z.write_bytes(data)
    m = tmp_path / "m.json"
    m.write_text(json.dumps(manifest))
    out = tmp_path / "out"
    out.mkdir()
    assert build.main(["--zip", str(z), "--manifest", str(m), "--out", str(out)]) == 0
    assert sorted(p.name for p in out.iterdir()) == ["reports.jsonl", "summary.json"]
    with pytest.raises(SystemExit):
        build.main(["--zip", str(z), "--manifest", str(m), "--out", str(tmp_path / "missing")])
    t = tmp_path / "tests"
    t.mkdir()
    with pytest.raises(SystemExit):
        build.main(["--zip", str(z), "--manifest", str(m), "--out", str(t)])
    z.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))          # same size, different digest
    with pytest.raises(SystemExit, match="refused"):
        build.main(["--zip", str(z), "--manifest", str(m), "--out", str(out)])


# --- audit helpers -------------------------------------------------------------------------

def test_wilson_and_allocate():
    lo, hi = audit.wilson(186, 200)
    assert 0.88 < lo < 0.89 and 0.95 < hi < 0.96
    assert audit.wilson(0, 0) == (0.0, 1.0)
    a = audit.allocate({("a",): 50, ("b",): 30, ("c",): 20}, 10)
    assert a == {("a",): 5, ("b",): 3, ("c",): 2}
    assert sum(audit.allocate({("a",): 1, ("b",): 1, ("c",): 1}, 2).values()) == 2
    assert audit.allocate({("a",): 0}, 5) == {("a",): 0}


def test_excerpt_marks_the_span():
    t = "Intro. 2 days after the shot she developed a rash. Outro"
    lab, _ = onset.onset_label(t, 2)
    assert "[[2 days after]]" in audit.excerpt(t, lab.byte_start, lab.byte_end)


def test_audit_cli_end_to_end(tmp_path, capsys):
    data, manifest = make_zip(ROWS)
    recs, _ = build.build(data, manifest)
    for r in recs:
        r["split"] = "train"
    rp = tmp_path / "reports.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in recs))
    assert audit.main(["sample", "--reports", str(rp), "--n", "5", "--out", str(tmp_path / "s.txt")]) == 0
    assert "[[2 days after]]" in (tmp_path / "s.txt").read_text()
    ids = tmp_path / "s.ids.json"
    assert json.loads(ids.read_text()) == ["0000001#1"]
    assert audit.main(["sample", "--reports", str(rp), "--round", "2", "--exclude", str(ids),
                       "--out", str(tmp_path / "s2.txt")]) == 0
    assert (tmp_path / "s2.txt").read_text().strip() == ""
    assert audit.main(["sample", "--reports", str(rp), "--only", str(ids), "--out", str(tmp_path / "s3.txt")]) == 0
    assert audit.main(["a0wrong", "--reports", str(rp), "--out", str(tmp_path / "w.txt")]) == 0
    v = tmp_path / "v.json"
    v.write_text(json.dumps({"verdicts": {"1": "clean", "2": "wrong"}}))
    assert audit.main(["tally", "--verdicts", str(v)]) == 0
    assert '"clean": 1' in capsys.readouterr().out
    v.write_text(json.dumps({"verdicts": {"1": "maybe"}}))
    with pytest.raises(SystemExit):
        audit.main(["tally", "--verdicts", str(v)])


# --- security-review regressions -----------------------------------------------------------

def test_long_dash_run_after_a_phrase_is_fast():
    import time
    t = time.time()
    onset.phrases("2 days after " + "-" * 30000)
    assert time.time() - t < 2.0


def test_too_many_phrases_is_a_typed_abstention():
    text = "the next day " * (onset.MAX_PHRASES + 1)
    assert onset.phrases(text) is None
    assert onset.onset_label(text, 1) == (None, "too_many_phrases")
    assert onset.a0_answer(text) is None
    assert onset.phrases("the next day " * onset.MAX_PHRASES) is not None


def test_outputs_inside_a_git_tree_are_refused(tmp_path):
    repo = tmp_path / "repo"
    (repo / ".git").mkdir(parents=True)
    inside = repo / "results"
    inside.mkdir()
    assert paths.inside_git_tree(inside) and not paths.inside_git_tree(tmp_path)
    data, manifest = make_zip(ROWS)
    z = tmp_path / "in.zip"
    z.write_bytes(data)
    m = tmp_path / "m.json"
    m.write_text(json.dumps(manifest))
    with pytest.raises(SystemExit, match="git working tree"):
        build.main(["--zip", str(z), "--manifest", str(m), "--out", str(inside)])
    rp = tmp_path / "r.jsonl"
    rp.write_text("")
    with pytest.raises(SystemExit, match="git working tree"):
        audit.main(["sample", "--reports", str(rp), "--out", str(inside / "s.txt")])


def test_zip_size_is_checked_before_reading(tmp_path):
    data, manifest = make_zip(ROWS)
    z = tmp_path / "in.zip"
    z.write_bytes(data + b"pad")
    m = tmp_path / "m.json"
    m.write_text(json.dumps(manifest))
    out = tmp_path / "out"
    out.mkdir()
    with pytest.raises(SystemExit, match="size matches no manifest entry"):
        build.main(["--zip", str(z), "--manifest", str(m), "--out", str(out)])


# -- open_private (security review round 2: symlinks) -----------------------------------
def test_open_private_refuses_a_symlink_and_creates_0600(tmp_path, monkeypatch):
    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    f = tmp_path / "out.jsonl"
    with paths.open_private(f, "--out") as fh:
        fh.write("a\n")
    with paths.open_private(f, "--out", "a") as fh:
        fh.write("b\n")
    assert f.read_text() == "a\nb\n" and (f.stat().st_mode & 0o777) == 0o600
    target = tmp_path / "target"
    target.write_text("keep")
    link = tmp_path / "link"
    link.symlink_to(target)
    with pytest.raises(SystemExit):
        paths.open_private(link, "--out")
    assert target.read_text() == "keep"
    with pytest.raises(ValueError):
        paths.open_private(f, "--out", "r")


def test_open_private_refuses_inside_a_repo(tmp_path):
    (tmp_path / ".git").mkdir()
    with pytest.raises(SystemExit):
        paths.open_private(tmp_path / "x.jsonl", "--out")


def test_a_huge_digit_run_does_not_raise():
    text = "Rash " + "9" * 5000 + " days after the vaccine."
    ps = onset.phrases(text)
    assert ps is not None and ps[0].lo >= onset.BIG - 1
    assert onset._num("12") == 12 and onset._num("1234567890") == onset.BIG


def test_open_private_refuses_a_hard_link_and_a_fifo_and_fixes_mode(tmp_path, monkeypatch):
    import os

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    tracked = tmp_path / "tracked.txt"
    tracked.write_text("keep")
    os.link(tracked, tmp_path / "hl.txt")
    with pytest.raises(SystemExit):
        paths.open_private(tmp_path / "hl.txt", "--out")
    assert tracked.read_text() == "keep"
    os.mkfifo(tmp_path / "fifo")
    with pytest.raises(SystemExit):
        paths.open_private(tmp_path / "fifo", "--out")
    f = tmp_path / "old.jsonl"
    f.write_text("old")
    f.chmod(0o644)
    with paths.open_private(f, "--out") as fh:
        fh.write("new")
    assert f.read_text() == "new" and (f.stat().st_mode & 0o777) == 0o600
    with paths.open_private(tmp_path / "b.bin", "--out", "wb") as fh:
        fh.write(b"\x00")


def test_excerpt_escapes_terminal_controls():
    t = "Fever \x1b[31m2 days after\x9b the shot."
    raw = t.encode()
    b0 = raw.index(b"2 days")
    out = audit.excerpt(t, b0, b0 + 12)
    assert "\x1b" not in out and "\\x1b" in out and "\\x9b" in out


def test_excerpt_escapes_bidi_controls():
    t = "Fever \u202e2 days after the shot."
    b0 = t.encode().index(b"2 days")
    assert "\\u202e" in audit.excerpt(t, b0, b0 + 12)

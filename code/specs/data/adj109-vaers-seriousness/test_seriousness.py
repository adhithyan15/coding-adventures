"""Tests for ADJ109 phase 1: lexicon, cues, facts, rulebook, builder join and evaluation.

Fixture strings are short structural sentences written for the tests. They are test
inputs, not training data.
"""

from __future__ import annotations

import json
import os
import sys

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
for sub in ("facts", "rulebook", "builder", ""):
    sys.path.insert(0, os.path.join(HERE, sub))

import build as B  # noqa: E402
import cues as C  # noqa: E402
import extract as X  # noqa: E402
import lexicon as LX  # noqa: E402
import seriousness as R  # noqa: E402

import evaluate as E  # noqa: E402


def kinds(t):
    return [k for k, _, _ in LX.mentions(t)]


# ---------------------------------------------------------------------------------------
# Lexicon.
# ---------------------------------------------------------------------------------------
@pytest.mark.parametrize("text, kind", [
    ("The patient died the next day.", "death"),
    ("He passed away at home.", "death"),
    ("Outcome was fatal.", "death"),
    ("The event was life-threatening.", "life_threatening"),
    ("She was hospitalized for 3 days.", "hospitalised"),
    ("He was admitted to the ICU.", "hospitalised"),
    ("Required hospital admission.", "hospitalised"),
    ("prolonged hospitalization followed", "hospital_prolonged"),
    ("She is now disabled.", "disability"),
    ("permanent damage to the nerve", "disability"),
    ("a birth defect was noted", "congenital_anomaly"),
    ("Seen in the ER and sent home.", "er_visit"),
    ("went to the emergency room", "er_visit"),
    ("kept overnight for observation", "observation"),
    ("seen at urgent care", "office_visit"),
])
def test_lexicon_finds_each_kind(text, kind):
    assert kind in kinds(text)


@pytest.mark.parametrize("text", [
    "An expired vaccine was administered.",          # expired product, not a death
    "She admitted she had a cold.",                  # conceded, not admission
    "The vaccine was administered after lunch.",     # ER/ED inside words
    "Her arm felt paralyzed for an hour.",           # bare paralysis is not disability
])
def test_lexicon_traps(text):
    assert not [k for k in kinds(text) if k in LX.CRITERIA + ("er_visit",)]


def test_prolonged_stay_is_also_a_hospitalisation():
    ks = kinds("prolonged hospitalization")
    assert "hospital_prolonged" in ks and "hospitalised" in ks


# ---------------------------------------------------------------------------------------
# Cues.
# ---------------------------------------------------------------------------------------
def attrs(text, word, kind="hospitalised", vax_year=2019):
    a = text.index(word)
    return C.attributes(text, a, a + len(word), kind, vax_year)


@pytest.mark.parametrize("text, word, pol", [
    ("He was not hospitalized.", "hospitalized", "negated"),
    ("No hospitalization was needed.", "hospitalization", "negated"),
    ("Hospitalization was not required.", "Hospitalization", "negated"),
    ("She had no maternal or paternal history with major birth defect.", "birth defect", "negated"),
    ("He may need to be hospitalized.", "hospitalized", "uncertain"),
    ("I felt like dying.", "dying", "uncertain"),
    ("No fever but was hospitalized.", "hospitalized", "affirmed"),
    ("She was hospitalized.", "hospitalized", "affirmed"),
])
def test_polarity(text, word, pol):
    assert attrs(text, word)["polarity"] == pol


def test_subject_other_and_reporting_verbs():
    assert attrs("Her mother died last week.", "died", "death")["subject"] == "other"
    assert attrs("Mother states he was hospitalized.", "hospitalized")["subject"] == "patient"
    assert attrs("Family history of birth defect.", "birth defect", "congenital_anomaly")["subject"] == "other"


def test_timing_history_and_years():
    assert attrs("History of hospitalization for asthma.", "hospitalization")["timing"] == "before_vaccination"
    assert attrs("He was hospitalized in 2015 for asthma.", "hospitalized")["timing"] == "before_vaccination"
    assert attrs("He was hospitalized in 2019 for fever.", "hospitalized")["timing"] == "unknown"
    assert attrs("He was hospitalized in 2015.", "hospitalized", vax_year=None)["timing"] == "unknown"
    assert attrs("Hospitalized 3 years ago.", "Hospitalized")["timing"] == "before_vaccination"


def test_setting_er_and_observation():
    assert attrs("He was admitted to the ER.", "was admitted")["setting"] == "er"
    assert attrs("She was admitted for observation.", "was admitted")["setting"] == "observation"
    assert attrs("Seen in ER then admitted to the hospital ward.", "admitted")["setting"] == "none"


def test_claim_is_recorded_but_stays_affirmed():
    t = "Damages including but not limited to costs of hospitalization."
    a = attrs(t, "hospitalization")
    assert a["polarity"] == "affirmed" and a["cues"]["claim"] == "including but not limited to"


def test_pseudo_negation_is_not_negation():
    assert attrs("Costs including but not limited to hospitalization.", "hospitalization")["polarity"] == "affirmed"
    assert attrs("He was not only hospitalized but intubated.", "hospitalized")["polarity"] == "affirmed"


def test_sentence_bounds():
    t = "First one. He died. Third."
    a = t.index("died")
    s0, s1 = C.sentence_bounds(t, a, a + 4)
    assert t[s0:s1] == "He died."


# ---------------------------------------------------------------------------------------
# Facts, spans and the cut.
# ---------------------------------------------------------------------------------------
def test_facts_spans_are_bytes():
    t = "Caf\u00e9 visit. She was hospitalized."
    fs = X.facts(t, 2019)
    f = next(f for f in fs if f["kind"] == "hospitalised")
    s, e = f["span"]
    assert t.encode()[s:e] == b"hospitalized"


def test_shown_cuts_on_a_character_boundary():
    t = "a" * 1999 + "\u00e9" + "tail"
    assert X.shown(t) == "a" * 1999
    assert X.shown("short") == "short"
    assert X.facts("x" * 2100 + " He died.", 2019) == []         # past the cut


def test_keyword_kinds():
    assert X.keyword_kinds("He was not hospitalized. Seen in ER.") == {"hospitalised"}


# ---------------------------------------------------------------------------------------
# Rulebook.
# ---------------------------------------------------------------------------------------
def F(kind, pol="affirmed", subj="patient", timing="unknown", setting="none", span=(0, 1)):
    return {"kind": kind, "polarity": pol, "subject": subj, "timing": timing, "setting": setting, "span": list(span)}


def test_rulebook_gates_in_order():
    assert R.gate_of(F("er_visit")) == "non_criterion"
    assert R.gate_of(F("death", pol="negated", subj="other")) == "negation"
    assert R.gate_of(F("death", pol="uncertain")) == "uncertainty"
    assert R.gate_of(F("death", subj="other")) == "subject"
    assert R.gate_of(F("hospitalised", timing="before_vaccination")) == "timing"
    assert R.gate_of(F("hospitalised", setting="er")) == "setting"
    assert R.gate_of(F("death", setting="er")) is None              # setting only gates admissions
    assert R.gate_of(F("death")) is None


def test_decide_outputs():
    d = R.decide([F("hospitalised", span=(5, 9)), F("er_visit"), F("death", pol="negated")])
    assert d["output"] == "serious" and d["criteria"] == {"hospitalised": [[5, 9]]}
    assert [g for _, _, g in d["rejected"]] == ["non_criterion", "negation"]
    assert R.decide([F("death", pol="uncertain")])["output"] == "insufficient_evidence"
    assert R.decide([F("er_visit"), F("death", subj="other")])["output"] == "not_serious"
    assert R.decide([])["output"] == "not_serious"


def test_ablation_lets_facts_through():
    fs = [F("death", pol="negated")]
    assert R.decide(fs)["output"] == "not_serious"
    assert R.decide(fs, frozenset({"negation"}))["output"] == "serious"
    assert R.decide([F("hospitalised", setting="observation")], frozenset({"setting"}))["output"] == "serious"


# ---------------------------------------------------------------------------------------
# Builder join.
# ---------------------------------------------------------------------------------------
CSV = ("VAERS_ID,ORDER,DIED,L_THREAT,HOSPITAL,X_STAY,DISABLE,BIRTH_DEFECT,ER_VISIT,ER_ED_VISIT,OFC_VISIT,VAX_DATE\n"
       "0000001,1,,,Y,,,,,Y,,01/15/2019\n"
       "0000002,1,,,,,,,,,Y,\n")


def rep(i, split="dev"):
    return json.dumps({"id": f"000000{i}#1", "group": str(i), "split": split, "text": "t", "manufacturer": False})


def test_parse_and_join():
    data = B.parse_data_csv(CSV)
    assert data["0000001#1"]["flags"]["hospital"] and data["0000001#1"]["flags"]["er"]
    assert data["0000001#1"]["vax_year"] == 2019 and data["0000002#1"]["vax_year"] is None
    rows, c = B.join([rep(1), rep(2), ""], data)
    assert [r["serious"] for r in rows] == [True, False]
    assert c["serious_dev"] == 1 and c["rows_dev"] == 2 and c["flag_office_dev"] == 1


def test_join_fails_closed():
    with pytest.raises(B.BuildError):
        B.parse_data_csv(CSV + "0000002,1,,,,,,,,,,\n")
    with pytest.raises(B.BuildError):
        B.join([rep(9)], B.parse_data_csv(CSV))


def test_vax_year():
    assert B.vax_year("12/31/2018") == 2018
    assert B.vax_year("") is None and B.vax_year("2018") is None


def test_build_main(tmp_path, monkeypatch):
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    csvp, repp = tmp_path / "d.csv", tmp_path / "r.jsonl"
    csvp.write_bytes(CSV.encode("latin-1"))
    repp.write_text(rep(1) + "\n" + rep(2) + "\n", encoding="utf-8")
    man = {"data_csv": {"2019": {"sha256": B.sha256_bytes(csvp.read_bytes())}},
           "adj107_reports": {"2019": {"sha256": B.sha256_bytes(repp.read_bytes())}}}
    mp = tmp_path / "m.json"
    mp.write_text(json.dumps(man))
    out = tmp_path / "out"
    out.mkdir()
    args = ["--data-csv", str(csvp), "--reports", str(repp), "--manifest", str(mp), "--year", "2019", "--out", str(out)]
    assert B.main(args) == 0
    assert len((out / "ser_reports.jsonl").read_text().splitlines()) == 2
    assert json.loads((out / "summary.json").read_text())["counts"]["serious_dev"] == 1
    man["data_csv"]["2019"]["sha256"] = "0" * 64
    mp.write_text(json.dumps(man))
    with pytest.raises(SystemExit):
        B.main(args)
    with pytest.raises(SystemExit):
        B.main(args[:-1] + [str(tmp_path / "missing")])


# ---------------------------------------------------------------------------------------
# Evaluation.
# ---------------------------------------------------------------------------------------
def row(i, text, serious, split="dev", **flags):
    fl = {k: False for k in B.FLAGS}
    fl.update(flags)
    return {"id": f"{i}#1", "group": str(i), "split": split, "text": text, "flags": fl, "serious": serious,
            "vax_year": 2019}


ROWS = [
    row(1, "She was hospitalized.", True, hospital=True),
    row(2, "He was not hospitalized.", False),
    row(3, "Her mother died.", False),
    row(4, "Nothing notable.", True, disable=True),
    row(5, "He may have died.", True, died=True),
    row(6, "He was hospitalized in 2015.", False),
]


def test_arms_and_metrics():
    dk = {r["id"]: E.arm_k(r) for r in ROWS}
    da = {r["id"]: E.arm_a0(r) for r in ROWS}
    ck, ca = E.confusion(ROWS, dk), E.confusion(ROWS, da)
    assert (ck["tp"], ck["fp"]) == (2, 3)          # K: rows 1, 5 right; 2, 3, 6 false alarms
    assert (ca["tp"], ca["fp"], ca["abstain_pos"]) == (1, 0, 1)
    assert ca["ppv"] == 1.0 and ca["f1"] is not None
    pc = E.per_criterion(ROWS, da)
    assert pc["hospitalised"]["tp"] == 1 and pc["death"]["tp"] == 0
    ans = E.answerable(ROWS, da)
    assert ans == {"1#1": {"hospitalised"}}
    b = E.bar(ROWS, da, ans)
    assert b["any"]["right"] == 1 and b["any"]["meets_bar"]
    bm = E.bar(ROWS, {r["id"]: E.arm_m(r) for r in ROWS}, ans)
    assert bm["hospitalised"]["wrong"] == 1 and not bm["hospitalised"]["meets_bar"]
    ab = E.bar(ROWS, {**da, "1#1": {"output": "insufficient_evidence", "criteria": {}}}, ans)
    assert ab["any"]["abstain"] == 1
    assert E.rejection_counts(ROWS, da)["negation_neg"] == 1


def test_wilson_and_rate():
    assert E.wilson(0, 0) == [0.0, 1.0]
    assert E.rate(1, 0) is None and E.rate(1, 4) == 0.25


def test_cmd_arms_and_audit(tmp_path, monkeypatch):
    import paths

    monkeypatch.setattr(paths, "inside_git_tree", lambda p: False)
    rp = tmp_path / "r.jsonl"
    rows = ROWS + [dict(r, id=f"9{r['id']}", split="train") for r in ROWS]
    rp.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
    out = tmp_path / "a.json"
    E.main(["arms", "--reports", str(rp), "--split", "dev", "--out", str(out)])
    d = json.loads(out.read_text())
    assert d["rows"] == 6 and "A0-no-negation" in d["arms"] and d["arms"]["A0"]["rejections"]
    sheet = tmp_path / "audit.txt"
    E.main(["audit", "--reports", str(rp), "--n", "5", "--out", str(sheet)])
    assert "[[hospitalized]]" in sheet.read_text()


def test_span_ok_and_digest():
    t = "Pt was hospitalized for 2 days."
    a = t.index("hospitalized")
    assert E.span_ok(t, "hospitalised", [a, a + len("hospitalized")])
    assert not E.span_ok(t, "death", [a, a + len("hospitalized")])
    assert not E.span_ok(t, "hospitalised", [5, 2]) and not E.span_ok(t, "hospitalised", [0, 999])
    u = "é died"  # byte 1 is inside the two-byte é
    assert not E.span_ok(u, "death", [1, 7])
    d = {r["id"]: E.arm_a0(r) for r in ROWS}
    assert E.decisions_digest(ROWS, d) == E.decisions_digest(ROWS, dict(d))
    assert E.decisions_digest(ROWS, d) != E.decisions_digest(ROWS, {**d, "1#1": E.arm_m(ROWS[0])})


def test_cmd_scale(tmp_path):
    rp = tmp_path / "r.jsonl"
    rp.write_text("".join(json.dumps(r) + "\n" for r in ROWS), encoding="utf-8")
    ticks = iter([1.0, 3.0])
    out = tmp_path / "s.json"
    E.cmd_scale(type("A", (), {"reports": str(rp), "out": str(out)}),
                clock=lambda: next(ticks), peak_rss_kb=lambda: 2048)
    d = json.loads(out.read_text())
    assert d["reports"] == len(ROWS) and d["seconds"] == 2.0 and d["peak_rss_mb"] == 2.0
    assert d["replay_identical"] and d["cited_spans"] == d["cited_spans_byte_ok"] >= 1
    assert sum(d["outputs"].values()) == len(ROWS)
    E.main(["scale", "--reports", str(rp), "--out", str(out)])
    assert json.loads(out.read_text())["replay_identical"]


def test_paths_guards(tmp_path):
    import paths

    repo = tmp_path / "repo"
    (repo / ".git").mkdir(parents=True)
    with pytest.raises(SystemExit):
        paths.open_private(repo / "x.jsonl", "--out")
    free = tmp_path / "free"
    free.mkdir()
    with pytest.raises(ValueError):
        paths.open_private(free / "x", "--out", mode="r")
    with paths.open_private(free / "a.txt", "--out") as fh:
        fh.write("one\n")
    with paths.open_private(free / "a.txt", "--out", mode="a") as fh:
        fh.write("two\n")
    assert (free / "a.txt").read_text() == "one\ntwo\n"
    assert oct((free / "a.txt").stat().st_mode & 0o777) == "0o600"
    with paths.open_private(free / "b.bin", "--out", mode="wb") as fh:
        fh.write(b"x")
    (free / "link").symlink_to(free / "a.txt")
    with pytest.raises(SystemExit):
        paths.open_private(free / "link", "--out")
    os.link(free / "a.txt", free / "hard")
    with pytest.raises(SystemExit):
        paths.open_private(free / "hard", "--out")

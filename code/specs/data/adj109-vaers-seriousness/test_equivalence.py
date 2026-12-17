"""Tests for rulebook/equivalence.py: case suites, program text, answer parsing, the
comparison and its negative control. The Adj-Lang engine is replaced by a fake runner
that reads the program text the harness writes and answers in adjrun's format; the
real engine is exercised by adjrun's own Rust tests and by the full run (README 14).
"""

from __future__ import annotations

import json
import os
import re
import sys

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "rulebook"))

import equivalence as Q  # noqa: E402
import seriousness as R  # noqa: E402

RULEBOOK = open(os.path.join(HERE, "rulebook", "seriousness.adj"), encoding="utf-8").read()
FACT = re.compile(r"relate fact\((c\d+), (f\d+), (\w+), (\w+), (\w+), (\w+), (\w+)\)")


def fake_adj(src: str) -> list[str]:
    """Answer like adjrun would: the timing gate tests whatever timing value the rulebook
    text names, so the broken control rulebook really is broken here too."""
    hist = "after_vaccination" if Q.BROKEN[1] in src else "before_vaccination"
    off = frozenset(re.findall(r"relate gate_off\((\w+)\)", src))
    cases: dict[str, list] = {c: [] for c in re.findall(r"relate case\((c\d+)\)", src)}
    for c, f, k, p, s, t, z in FACT.findall(src):
        cases[c].append({"kind": k, "polarity": p, "subject": s, "timing": "before_vaccination" if t == hist
                         else ("after_vaccination" if t == "before_vaccination" else t),
                         "setting": z, "span": [int(f[1:]), int(f[1:]) + 1]})
    out = []
    for c, fs in cases.items():
        d = R.decide(fs, off)
        out += [f"met({c}, {k}, f{sp[0]})" for k, spans in d["criteria"].items() for sp in spans]
        out += [f"rejected({c}, f{sp[0]}, {g})" for _, sp, g in d["rejected"]]
        out.append({"serious": f"serious({c})", "not_serious": f"not_serious({c})",
                    "insufficient_evidence": f"insufficient({c})"}[d["output"]])
    return sorted(out)


def test_suite_sizes():
    s = Q.suites(n_triples=7)
    assert len(Q.FACTS) == 729 and len(Q.OFF_SETS) == 32
    assert len(s["singles"]) == 729 * 32
    assert len(s["pairs"]) == 729 * 730 // 2
    assert len(s["triples"]) == 7 and all(len(f) == 3 for f, _ in s["triples"])
    assert Q.suites(5)["triples"] == Q.suites(5)["triples"]


def test_program_text():
    p = Q.program(RULEBOOK, [((Q.FACTS[0],), frozenset({"timing"})), ((), frozenset({"timing"}))])
    assert "relate gate_off(timing)" in p and "relate case(c1)" in p
    assert "relate fact(c0, f0, death, affirmed, patient, after_vaccination, none)" in p
    with pytest.raises(AssertionError):
        Q.program(RULEBOOK, [((), frozenset()), ((), frozenset({"timing"}))])


def test_parse_answers():
    got = Q.parse_answers(["met(c0, death, f1)", "rejected(c0, f0, negation)", "serious(c0)",
                           "insufficient(c1)", "not_serious(c2)"], 3)
    assert got[0] == ("serious", frozenset({("death", 1)}), frozenset({(0, "negation")}))
    assert got[1][0] == "insufficient_evidence" and got[2][0] == "not_serious"
    with pytest.raises(ValueError):
        Q.parse_answers(["serious(c0)", "not_serious(c0)"], 1)
    with pytest.raises(ValueError):
        Q.parse_answers(["surprise(c0)"], 1)


def test_python_decision_ids():
    f = ("hospitalised", "affirmed", "patient", "unknown", "er")
    g = ("death", "affirmed", "patient", "unknown", "none")
    assert Q.python_decision((f, g), frozenset()) == ("serious", frozenset({("death", 1)}),
                                                       frozenset({(0, "setting")}))


def test_compare_agrees_and_reports_mismatches():
    cases = Q.suites(50)["triples"]
    r = Q.compare(RULEBOOK, cases, fake_adj)
    assert r["cases"] == 50 and r["mismatch"] == 0 and r["examples"] == []
    bad = Q.compare(Q.break_rulebook(RULEBOOK), Q.suites()["singles"][:2000], fake_adj)
    assert bad["mismatch"] > 0 and len(bad["examples"]) == 5


def test_break_rulebook_needs_the_rule_once():
    assert Q.BROKEN[1] in Q.break_rulebook(RULEBOOK)
    with pytest.raises(ValueError):
        Q.break_rulebook("no rules here")


def test_run_and_main(tmp_path, monkeypatch):
    small = {k: v[:40] for k, v in Q.suites(20).items()}
    monkeypatch.setattr(Q, "suites", lambda n: small)
    out = Q.run(RULEBOOK, fake_adj, 20)
    assert out["equivalent"] and out["control_detected"]
    assert out["rulebook_sha256"] and set(out["suites"]) == {"singles", "pairs", "triples"}
    monkeypatch.setattr(Q, "subprocess_runner", lambda b: fake_adj)
    o = tmp_path / "e.json"
    assert Q.main(["--adjrun", "x", "--triples", "20", "--out", str(o)]) == 0
    assert json.loads(o.read_text())["equivalent"]


def test_subprocess_runner(tmp_path):
    ok = tmp_path / "ok.sh"
    ok.write_text("#!/bin/sh\ncat >/dev/null\necho 'serious(c0)'\n")
    ok.chmod(0o755)
    assert Q.subprocess_runner(str(ok))("x") == ["serious(c0)"]
    bad = tmp_path / "bad.sh"
    bad.write_text("#!/bin/sh\ncat >/dev/null\necho boom >&2\nexit 3\n")
    bad.chmod(0o755)
    with pytest.raises(RuntimeError, match="boom"):
        Q.subprocess_runner(str(bad))("x")

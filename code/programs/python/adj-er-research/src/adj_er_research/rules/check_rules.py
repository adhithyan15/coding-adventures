"""Run with Python 3 and the absolute path to the pinned Rust adj-lang-cli."""

import json
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parent
FIELDS = "chest_pressure dyspnea confusion sweating unilateral_weakness speech_change glucose ecg sudden_onset last_known_well".split()
POS = dict.fromkeys(FIELDS, "present")
POS.update(glucose="low", ecg="concerning")
NEG = dict.fromkeys(FIELDS, "absent")
NEG.update(glucose="not_low", ecg="nonconcerning")
H, S, A = "possible_hypoglycemia", "possible_stroke", "possible_acs"


def run(facts):
    lines = [
        f'relate finding({k}, {v}) source "test{i}" locator "row={i}" trust inferred'
        for i, (k, v) in enumerate(facts)
    ]
    with TemporaryDirectory() as directory:
        program = Path(directory) / "case.adj"
        program.write_text(
            "\n".join(
                [
                    (ROOT / "er.adj").read_text(),
                    *lines,
                    (ROOT / "queries.adj").read_text(),
                ]
            )
        )
        data = json.loads(subprocess.check_output([sys.argv[1], str(program)]))
    rows = data["recall"]
    assert [r["query"] for r in rows] == [
        "hypothesis(H)",
        "uncertainty(U)",
        "follow_up(F)",
    ]
    for answer in rows[0]["answers"]:
        assert len(answer["citations"]) == 2
        assert all(
            c["locator"] and c["trust"] == "inferred" for c in answer["citations"]
        )
    return tuple(
        {a["bindings"][key] for a in r["answers"]}
        for key, r in zip("HUF", rows, strict=False)
    )


if __name__ == "__main__":
    for facts, label in [
        ([(f, "uncertain") for f in FIELDS], "uncertain"),
        ([*POS.items(), *NEG.items()], "conflicting"),
        ([*POS.items(), *((f, "uncertain") for f in FIELDS)], "uncertain"),
    ]:
        assert run(facts) == (
            set(),
            {f"{label}_{f}" for f in FIELDS},
            {f"clarify_{f}" for f in FIELDS},
        )
    assert run([]) == (set(), set(), set())
    assert run(NEG.items()) == (set(), set(), set())
    assert run(POS.items()) == ({H, S, A}, set(), set())
    assert run([*POS.items(), ("glucose", "not_low")]) == (
        {S, A},
        {"conflicting_glucose"},
        {"clarify_glucose"},
    )
    assert run([("confusion", "present")]) == (
        set(),
        {"missing_glucose"},
        {"document_glucose"},
    )
    for f in FIELDS:
        assert not run([(f, POS[f])])[0]
        _, gaps, follow = run([(k, v) for k, v in POS.items() if k != f])
        assert (gaps, follow) == ({"missing_" + f}, {"document_" + f})
    for first, seconds, result in [
        ("glucose", ["confusion", "sweating"], H),
        ("sudden_onset", ["unilateral_weakness", "speech_change"], S),
        ("chest_pressure", ["dyspnea", "sweating", "ecg"], A),
    ]:
        for second in seconds:
            assert run([(first, POS[first]), (second, POS[second])])[0] == {result}
    print("35 synthetic ADJ cases passed")

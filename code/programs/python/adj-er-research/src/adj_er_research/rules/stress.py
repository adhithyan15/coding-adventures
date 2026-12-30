"""Offline semantic and provenance checks for the ER rulebook and a supplied CLI."""

import json
import subprocess
import sys
from collections import Counter
from pathlib import Path
from random import Random
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parent
CUES = {
    "chest_pressure": ["dyspnea", "sweating", "ecg"],
    "dyspnea": ["chest_pressure"],
    "ecg": ["chest_pressure"],
    "sweating": ["chest_pressure", "glucose"],
    "confusion": ["glucose"],
    "glucose": ["confusion", "sweating"],
    "speech_change": ["unilateral_weakness", "sudden_onset", "last_known_well"],
    "unilateral_weakness": ["speech_change", "sudden_onset", "last_known_well"],
    "sudden_onset": ["speech_change", "unilateral_weakness"],
    "last_known_well": [],
}
PATHS = {
    "chest_pressure": "possible_acs",
    "glucose": "possible_hypoglycemia",
    "sudden_onset": "possible_stroke",
}
VALUES = {f: ("present", "absent", "uncertain") for f in CUES}
VALUES.update(
    glucose=("low", "not_low", "uncertain"),
    ecg=("concerning", "nonconcerning", "uncertain"),
)


def cases():
    # Each mask selects a subset of positive, negative and uncertain values.
    for mask in range(8):
        yield dict.fromkeys(CUES, mask)
    for field in CUES:
        for mask in (0, 2, 3, 5):
            yield {**dict.fromkeys(CUES, 1), field: mask}
    rng = Random(20261230)
    for pool in ((0, 0, 0, 1, 1, 2, 4), range(8)):
        for _ in range(12):
            yield {f: rng.choice(pool) for f in CUES}


def facts(case):
    # Stable source IDs and actual UTF-8 offsets into a synthetic evidence list.
    note = bytearray()
    result = {}
    for field, mask in case.items():
        for bit, value in enumerate(VALUES[field]):
            if mask & (1 << bit):
                start = len(note)
                note.extend(f"{field}={value}".encode())
                result[field, bit] = (
                    f"f{len(result)}",
                    f"bytes={start}:{len(note)}",
                    "inferred",
                )
                note.extend(b"\n")
    return result


def expected(case, evidence):
    proofs = Counter()

    def emit(key, label, *support):
        proofs[key, label, tuple(sorted(evidence[s] for s in support))] += 1

    for f, mask in case.items():
        if mask & 4:
            emit("U", "uncertain_" + f, (f, 2))
            emit("F", "clarify_" + f, (f, 2))
        if mask & 3 == 3:
            emit("U", "conflicting_" + f, (f, 0), (f, 1))
            emit("F", "clarify_" + f, (f, 0), (f, 1))
        if mask == 1:
            for other in CUES[f]:
                if case[other] == 0:
                    emit("U", "missing_" + other, (f, 0))
                    emit("F", "document_" + other, (f, 0))
                elif case[other] == 1 and f in PATHS:
                    emit("H", PATHS[f], (f, 0), (other, 0))
    return proofs


def observed(cli, path, lines, goals):
    path.write_text(
        "\n".join(
            [(ROOT / "er.adj").read_text(), *lines, (ROOT / "queries.adj").read_text()]
        )
    )
    rows = json.loads(subprocess.check_output([cli, str(path)], timeout=15))["recall"]
    if [row["query"] for row in rows] != [
        "hypothesis(H)",
        "uncertainty(U)",
        "follow_up(F)",
    ]:
        raise ValueError("unexpected recall queries")
    proofs = Counter()
    for key, row in zip("HUF", rows, strict=False):
        for answer in row["answers"]:

            def refs(items):
                return tuple(
                    sorted((i["source"], i["locator"], i["trust"]) for i in items)
                )

            citations = refs(answer["citations"])
            steps = [s for s in answer["steps"] if s["kind"] == "fact"]
            for step in steps:
                if step["goal"] != goals[step["source"]]:
                    raise ValueError(f"source mapped to wrong finding: {step}")
            if refs(steps) != citations:
                raise ValueError(f"fact steps disagree with citations: {answer}")
            proofs[key, answer["bindings"][key], citations] += 1
    return proofs


def main(cli):
    counts = Counter()
    with TemporaryDirectory() as directory:
        path = Path(directory) / "case.adj"
        for index, case in enumerate(cases(), 1):
            evidence = facts(case)
            want = expected(case, evidence)
            goals = {
                ref[0]: f"finding({f}, {VALUES[f][bit]})"
                for (f, bit), ref in evidence.items()
            }
            lines = [
                f'relate finding({field}, {VALUES[field][bit]}) source "{src}" locator "{loc}" trust {trust}'
                for (field, bit), (src, loc, trust) in evidence.items()
            ]
            for order, inputs in (("forward", lines), ("reverse", lines[::-1])):
                got = observed(cli, path, inputs, goals)
                if got != want:
                    raise ValueError(
                        f"case {index} {order} {case}: missing={want - got}, extra={got - want}"
                    )
                for (key, _, _), n in got.items():
                    counts[key] += n
    print(
        json.dumps(
            {"cases": index, "runs": index * 2, "proofs": counts}, sort_keys=True
        )
    )


if __name__ == "__main__":
    main(sys.argv[1])

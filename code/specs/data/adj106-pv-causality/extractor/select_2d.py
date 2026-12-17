"""select_2d.py -- phase 2d's pre-registered selection and stop rule (README 13.3 / 13.4), on VALIDATION numbers only.

    python select_2d.py V2_SELECT.json OUT.json C1=C1_SELECT.json [C2=C2_SELECT.json ...]

Every input is the output of ``evaluate_silver.py select`` (one row per checkpoint, thresholds already tuned on the
validation splits).  This file only applies the rule written in README 13.3 before any run:

* **v2's reference** is v2 put through the same ``select`` command.  Its four validation numbers are pinned below
  (phase 2c computed them); a re-run that does not reproduce them stops the phase instead of moving the bar.
* **guard rails**, per checkpoint, against the unrounded v2 numbers::

      template item F1  >=  v2 - 0.02
      real item F1      >=  v2 - 0.02
      PHEE other F1     >=  v2 - 0.03

* a configuration's **candidate** is its guard-rail-passing checkpoint with the highest silver item F1 (ties: the
  higher mean of the four numbers, then the earlier step);
* it **passes** if the candidate's silver item F1 >= v2's + 0.05;
* if several pass, the highest candidate silver F1 is **selected** (ties: mean of four, then C1 < C2 < C3);
* if none passes the verdict is **negative** (README 13.4: no test, no dev diagnostic).

The output also names the configuration the 150-step replay is run for (README 13.6): the selected one, else the one
ranked first by the same order without the 0.05 bar, else (no checkpoint meets the guard rails anywhere) C1.

Pure functions of the JSON inputs, so the rule is unit-tested on hand-made rows (``test_silver2.py``).
"""

from __future__ import annotations

import json
import sys

#: v2 through ``evaluate_silver.py select`` (phase 2c, thresholds item 0.9 / other 0.5): README 13.3.
V2_REFERENCE = dict(template=0.9031620553359684, real=0.7692307692307692, phee=0.5174750830564784, silver=0.0)
#: How far below v2 each guard-railed number may fall, and the primary metric's required gain.
GUARD = dict(template=0.02, real=0.02, phee=0.03)
MARGIN = 0.05
#: ``evaluate_silver.select`` row field of each metric
FIELD = dict(template="val_item_f1_template", real="val_item_f1_real", phee="val_other_f1_phee",
             silver="val_item_f1_silver")
CONFIG_ORDER = ("C1", "C2", "C3")


def metrics(row: dict) -> dict:
    return {k: float(row[f]) for k, f in FIELD.items()}


def check_reference(v2_rows: list[dict]) -> dict:
    """The re-run of v2 must reproduce the pinned reference exactly (deterministic CPU decoding)."""
    if len(v2_rows) != 1:
        raise ValueError("the v2 reference select must hold exactly one checkpoint")
    got = metrics(v2_rows[0])
    if got != V2_REFERENCE:
        raise ValueError(f"v2 reference does not reproduce: {got} != {V2_REFERENCE}")
    return got


def guard_rails(m: dict, ref: dict = V2_REFERENCE) -> dict:
    return {k: m[k] >= ref[k] - GUARD[k] for k in GUARD}


def judge_rows(rows: list[dict], ref: dict = V2_REFERENCE) -> list[dict]:
    """One judged row per checkpoint (the replay-only step 150 is never in a select input)."""
    out = []
    for r in sorted(rows, key=lambda r: r["step"]):
        m = metrics(r)
        g = guard_rails(m, ref)
        out.append(dict(step=r["step"], thresholds=r["thresholds"], weights_sha256=r["weights_sha256"], **m,
                        mean4=sum(m.values()) / 4, guard=g, guard_ok=all(g.values()),
                        silver_gain=m["silver"] - ref["silver"]))
    return out


def rank_key(row: dict, config: str = "C1"):
    """Higher silver F1 first, then higher mean of four, then the earlier step, then the lower config number."""
    return (-row["silver"], -row["mean4"], row["step"], CONFIG_ORDER.index(config) if config in CONFIG_ORDER else 99)


def decide(v2_rows: list[dict], configs: dict[str, list[dict]]) -> dict:
    ref = check_reference(v2_rows)
    res = dict(rule="README 13.3/13.4", v2_reference=ref, guard_below_v2=GUARD, margin=MARGIN, configs={})
    for name in sorted(configs, key=lambda c: CONFIG_ORDER.index(c) if c in CONFIG_ORDER else 99):
        judged = judge_rows(configs[name], ref)
        ok = [r for r in judged if r["guard_ok"]]
        cand = min(ok, key=lambda r: rank_key(r, name)) if ok else None
        passes = cand is not None and cand["silver"] >= ref["silver"] + MARGIN
        res["configs"][name] = dict(rows=judged, candidate_step=cand["step"] if cand else None,
                                    candidate=cand, passes=passes)
    cands = [(n, c["candidate"]) for n, c in res["configs"].items() if c["candidate"] is not None]
    passing = [(n, c) for n, c in cands if res["configs"][n]["passes"]]
    if passing:
        name, row = min(passing, key=lambda t: rank_key(t[1], t[0]))
        res.update(verdict="positive", selected=dict(config=name, step=row["step"], thresholds=row["thresholds"],
                                                     weights_sha256=row["weights_sha256"]))
        res["replay_config"] = name
    else:
        res.update(verdict="negative", selected=None)
        res["replay_config"] = min(cands, key=lambda t: rank_key(t[1], t[0]))[0] if cands else "C1"
    return res


def main(argv: list[str]) -> None:
    if len(argv) < 3:
        raise SystemExit(__doc__)
    v2 = json.load(open(argv[0]))["rows"]
    configs = {}
    for spec in argv[2:]:
        name, path = spec.split("=", 1)
        configs[name] = json.load(open(path))["rows"]
    res = decide(v2, configs)
    with open(argv[1], "w") as fh:
        json.dump(res, fh, indent=1, sort_keys=True)
    for n, c in res["configs"].items():
        print(n, "candidate", c["candidate_step"], "passes", c["passes"])
    print("verdict", res["verdict"], "selected", res["selected"], "replay", res["replay_config"])


if __name__ == "__main__":
    main(sys.argv[1:])

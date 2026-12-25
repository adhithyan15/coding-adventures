"""e1_score.py -- recorded decisions in, counts and criteria out (README 19.6, 19.7).

No model, no file, no narrative leaves this module: every number is a count over decisions.
``score.py`` (frozen) does the outcome counting, the bar and the LLM parsing. What is added
here is what 19.7 needs, computed from *integer counts* -- ``score.tally`` rounds rates to
four places, and a rate of 2.004% must not round its way under a 2% bar.

Three scopes, because the arms were not run on the same rows::

    full         every P-all row of the population          our arms
    shared_400   400 groups drawn with "...|test-2018"      every arm
    extended     shared_400 plus every answerable row       every arm (19.4, 18.1)
"""

from __future__ import annotations

import math
import random
import statistics

import e1_pins as P
import evaluate as EV
import onset as G
import score as S

MET, NOT_MET, NOT_EVALUATED = "met", "not_met", "not_evaluated"


# ---------------------------------------------------------------------------------------
# Populations (19.4).
# ---------------------------------------------------------------------------------------
def shown_of(r: dict) -> str:
    return S.truncate(r["text"])[0]


def kinds_of(r: dict) -> set[str]:
    return S.answerable(r, len(shown_of(r).encode("utf-8")))


def shared_400(rows: list[dict], n: int = S.DEV_N, seed: str = P.SHARED_400_SEED) -> list[dict]:
    """``score.dev_sample``'s procedure with E1's seed string. ``rows`` is the test split."""
    by_group = S._one_per_group([r for r in rows if r["numdays"] is not None])
    keys = sorted(by_group, key=S._row_key)
    take = random.Random(seed).sample(keys, min(n, len(keys)))
    return sorted((by_group[k] for k in take), key=lambda r: S._row_key(r["id"]))


def scopes(rows: list[dict], n: int = S.DEV_N) -> dict[str, list[dict]]:
    """The three scopes of one population (with or without the cross-year rows)."""
    pall = sorted((r for r in rows if r["numdays"] is not None), key=lambda r: S._row_key(r["id"]))
    four = shared_400(rows, n)
    ext = {r["id"]: r for r in four}
    ext.update({r["id"]: r for r in pall if kinds_of(r)})
    return {"full": pall, "shared_400": four,
            "extended": sorted(ext.values(), key=lambda r: S._row_key(r["id"]))}


# ---------------------------------------------------------------------------------------
# One arm on one scope.
# ---------------------------------------------------------------------------------------
def outcome(d: dict, r: dict) -> str:
    return G.score(tuple(d["answer"]) if d["answer"] else None, r["numdays"])


def cited_ok(r: dict, d: dict) -> bool:
    """Strict byte check (6.2). An answer with no citation is not a valid citation."""
    cites = d.get("cites") or []
    return bool(cites) and EV.cites_valid(shown_of(r).encode("utf-8"), cites)


def arm_scope(rows: list[dict], dec: dict, terciles: tuple[int, int]) -> dict:
    outs = [outcome(dec[r["id"]], r) for r in rows]
    t = S.tally(outs)
    answered = t["right"] + t["wrong"]
    lo, hi = S.wilson(t["right"], answered)
    valid = sum(cited_ok(r, dec[r["id"]]) for r in rows if dec[r["id"]]["answer"] is not None)
    lo_c, hi_c = S.wilson(t["wrong"], answered)
    lo_v, hi_v = S.wilson(answered, t["n"])                        # 19.6: coverage too
    t.update(coverage_wilson=[round(lo_v, 4), round(hi_v, 4)], wrong_rate_wilson=[round(lo_c, 4), round(hi_c, 4)],
             selective_accuracy=round(t["right"] / answered, 4) if answered else None,
             selective_accuracy_wilson=[round(lo, 4), round(hi, 4)],
             citations_valid=valid, citation_validity=round(valid / answered, 4) if answered else None)
    by: dict[str, list[str]] = {}
    for r, o in zip(rows, outs, strict=True):
        for k, v in EV.strata(r, shown_of(r).encode("utf-8"), terciles).items():
            by.setdefault(f"{k}={v}", []).append(o)
    bar = S.bar([(kinds_of(r), o) for r, o in zip(rows, outs, strict=True)])
    for b in bar.values():       # score.bar compares a rounded wrong rate; use the exact criterion
        b["meets_bar"] = meets_bar(b) == MET if b["n"] else None
    pairs = [((r["label"]["byte_start"], r["label"]["byte_end"]),
              [(c["byte_start"], c["byte_end"]) for c in dec[r["id"]].get("cites") or []])
             for r in rows if EV.label_in_view(r, shown_of(r).encode("utf-8"))]
    return dict(p_all=t, bar=bar, span_metrics_p_label=EV.span_metrics(pairs),      # 6.2
                strata={k: S.tally(v) for k, v in sorted(by.items())})


def confidence_quantiles(items: list[tuple[float | None, str]]) -> dict:
    """18.2: the quantiles (min, 25%, 50%, 75%, max) of the confidence of right and of wrong
    answers, by the nearest rank."""
    out = {}
    for kind in ("right", "wrong"):
        v = sorted(c for c, o in items if o == kind and c is not None)
        out[kind] = dict(n=len(v), quantiles=[round(v[round(q * (len(v) - 1))], 6) for q in (0, .25, .5, .75, 1)]
                         if v else None)
    return out


# ---------------------------------------------------------------------------------------
# Risk-coverage (18.2, 19.6), on the shared 400.
# ---------------------------------------------------------------------------------------
def curve_from_confidence(items: list[tuple[float | None, str]]) -> list[tuple[float, float]]:
    """(confidence, outcome) per row -> [(coverage, risk)], equal confidences entering together.
    An answer with no confidence record cannot be ranked and is not on the curve."""
    n = len(items)
    ranked = sorted((c, o) for c, o in items if o != "abstain" and c is not None)[::-1]
    points, k, wrong = [], 0, 0
    for i, (c, o) in enumerate(ranked):
        k += 1
        wrong += o == "wrong"
        if i + 1 == len(ranked) or ranked[i + 1][0] != c:
            points.append((k / n, wrong / k))
    return points


def curve_from_tau(rows: list[dict], runner, dec: dict) -> list[tuple[float, float]]:
    """A+ (18.2): sweep tau over every recorded candidate score, D and clash as frozen."""
    taus = sorted({c["score"] for r in rows for c in dec[r["id"]]["cands"]} | {runner.entry["tau"]}, reverse=True)
    points = set()
    for tau in taus:
        outs = [outcome(runner.decide(shown_of(r), dec[r["id"]]["cands"], tau), r) for r in rows]
        t = S.tally(outs)
        if t["right"] + t["wrong"]:
            points.add(((t["right"] + t["wrong"]) / t["n"], t["wrong"] / (t["right"] + t["wrong"])))
    return sorted(points)


def risk_coverage(points: list[tuple[float, float]]) -> dict:
    """The curve, the area under it (a step integral of risk over coverage, divided by the
    largest coverage reached, so lower is better and arms with short curves are comparable
    only together with ``max_coverage``), and the coverage reachable at 5, 10 and 20%."""
    area, prev, best = 0.0, 0.0, {}
    for c, w in sorted(points):
        if c > prev:
            area += w * (c - prev)
            prev = c
    for limit in (0.05, 0.10, 0.20):
        best[f"{limit:.2f}"] = round(max((c for c, w in points if w <= limit), default=0.0), 4)
    return dict(points=[[round(c, 4), round(w, 4)] for c, w in sorted(points)],
                aurc=round(area / prev, 4) if prev else None, max_coverage=round(prev, 4),
                coverage_at_risk=best)


# ---------------------------------------------------------------------------------------
# The criteria (19.7), from counts.
# ---------------------------------------------------------------------------------------
def meets_bar(t: dict) -> str:
    """Abstention <= 2% and raw wrong <= 2% of answered, in exact integer arithmetic."""
    answered = t["right"] + t["wrong"]
    if not t["n"] or not answered:
        return NOT_MET
    return MET if 50 * t["abstain"] <= t["n"] and 50 * t["wrong"] <= answered else NOT_MET


def phrase_counts(rows: list[dict], dec: dict) -> dict:
    return S.tally([outcome(dec[r["id"]], r) for r in rows if "phrase" in kinds_of(r)])


def _wrong_rate(t: dict) -> float | None:
    a = t["right"] + t["wrong"]
    return t["wrong"] / a if a else None


def _validity(rows, dec) -> tuple[int, int]:
    ans = [r for r in rows if dec[r["id"]]["answer"] is not None]
    return sum(cited_ok(r, dec[r["id"]]) for r in ans), len(ans)


def combine_status(parts) -> str:
    parts = list(parts)
    if NOT_MET in parts:
        return NOT_MET
    return NOT_EVALUATED if NOT_EVALUATED in parts or not parts else MET


def criteria(sc: dict[str, list[dict]], decisions: dict[str, dict], replay: dict[str, bool]) -> dict:
    """``decisions`` is arm name -> {row id -> decision}; an arm that was not run is absent.
    A missing arm's part is ``not_evaluated``, never ``met``, and nothing stands in for it
    (19.15) -- in particular A+2019-retrained is never read here."""
    full, ext = sc["full"], sc["extended"]
    seeds = [f"A+2018/s{i}" for i in range(3)]

    def hard(name):
        if name not in decisions:
            return NOT_EVALUATED
        ok, n = _validity(full, decisions[name])
        return MET if n and ok == n and replay.get(name) is True else NOT_MET

    c1 = {name: hard(name) for name in ["A+frozen", *seeds]}
    c1["overall"] = combine_status(c1.values())

    c2 = meets_bar(phrase_counts(full, decisions["A+frozen"])) if "A+frozen" in decisions else NOT_EVALUATED

    per_seed = {s: meets_bar(phrase_counts(full, decisions[s])) if s in decisions else NOT_EVALUATED for s in seeds}
    c3 = dict(per_seed=per_seed, seeds_meeting=sum(v == MET for v in per_seed.values()),
              overall=combine_status(per_seed.values()))

    c4 = {}
    for llm in ("B1", "B2"):
        if "A+frozen" not in decisions or llm not in decisions:
            c4[llm] = NOT_EVALUATED
            continue
        ours = _wrong_rate(phrase_counts(ext, decisions["A+frozen"]))
        theirs = _wrong_rate(phrase_counts(ext, decisions[llm]))
        (ok_a, n_a), (ok_b, n_b) = _validity(ext, decisions["A+frozen"]), _validity(ext, decisions[llm])
        if ours is None or theirs is None or not n_a or not n_b:
            c4[llm] = NOT_EVALUATED
        else:       # strictly below on wrong rate AND strictly above on citation validity
            c4[llm] = MET if ours < theirs and ok_a * n_b > ok_b * n_a else NOT_MET
    c4["overall"] = combine_status(c4.values())

    c5 = dict(status=NOT_EVALUATED)
    encoder = [f"E/s{i}" for i in range(3)]
    if all(x in decisions for x in seeds + encoder):
        ours = [_wrong_rate(phrase_counts(full, decisions[s])) for s in seeds]
        theirs = [_wrong_rate(phrase_counts(full, decisions[s])) for s in encoder]
        if None not in ours + theirs:
            gap = statistics.fmean(ours) - statistics.fmean(theirs)
            c5 = dict(status=MET if gap <= 0.01 or math.isclose(gap, 0.01) else NOT_MET,
                      byte_minus_encoder_phrase_wrong=round(gap, 6))
    return {"1_citation_and_replay": c1, "2_transfer_A+frozen": c2, "3_recipe_A+2018": c3,
            "4_against_local_llms": c4, "5_against_encoder": c5}


def seed_summary(reports: dict, scope: str = "full") -> dict:
    """19.6: A+2018 per seed, with the mean and the range."""
    rows = [reports[f"A+2018/s{i}"][scope] for i in range(3) if f"A+2018/s{i}" in reports]
    out = {}
    for key, get in (("phrase_abstain_rate", lambda x: x["bar"]["phrase"]["abstain_rate"]),
                     ("phrase_wrong_rate", lambda x: x["bar"]["phrase"]["wrong_rate"]),
                     ("p_all_coverage", lambda x: x["p_all"]["coverage"]),
                     ("p_all_wrong_rate", lambda x: x["p_all"]["wrong_rate"])):
        v = [get(x) for x in rows if get(x) is not None]
        out[key] = dict(mean=round(statistics.fmean(v), 4), min=min(v), max=max(v)) if v else None
    return out

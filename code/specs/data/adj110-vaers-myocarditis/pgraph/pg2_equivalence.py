"""pg2_equivalence.py -- PG-2: the graph path gives ADJ109's decisions (spec 10).

    python3 -I pgraph/pg2_equivalence.py --reports PATH/ser_reports.jsonl \\
        --adjrun PATH/adjrun --out results/pg2_equivalence.json

ADJ109's arm A0 reads each narrative into flat facts and decides seriousness from them.
PG-2 sends the same facts the long way round and requires the same answer:

    flat facts ──decide()──────────────────────────────────────────▶ decision F
         │
         └─from_flat─▶ graph ─dumps─▶ PG-JSON ─verify─▶ Verified ─┬─view()──decide()──────▶ decision P
                                                                  └─lower + view rules
                                                                    + seriousness.adj ─adjrun─▶ decision A

and requires ``F == P == A`` for every dev report: the output, the set of (criterion,
fact) pairs met, and the set of (fact, gate) rejections. Every graph must pass V0-V10.

Two negative controls, one per path, must *fail*:

* Python: a view whose polarity map reads ``Denied`` as affirmed;
* Adj-Lang: the same break in ``adj109_view.adj`` (``pol_map(denied, negated)`` becomes
  ``pol_map(denied, affirmed)``).

A harness that cannot tell a broken view from a correct one proves nothing.

Cue spans
---------
ADJ109's cue rules record *which words* set an attribute ("mother", "history"), not
where. ``locate_cue`` finds them: the occurrence of the cue's words in the mention's
sentence nearest the mention. A found cue makes the attribute edge ``extracted`` with
that span; a cue not found makes it ``inferred``. The run reports both counts. Neither
changes a decision, because the view reads the edge, not its origin.

Privacy: only counts and digests are written. No narrative, id or per-report result
leaves this process. Host services (reading the reports, running adjrun) are bound in
``main``; everything else takes them as arguments.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
ADJ109 = os.path.join(HERE, "..", "..", "adj109-vaers-seriousness")
sys.path.insert(0, HERE)
for sub in ("facts", "rulebook"):
    sys.path.insert(0, os.path.join(ADJ109, sub))

import cues as C  # noqa: E402
import equivalence as Q  # noqa: E402
import extract as X  # noqa: E402
import seriousness as R  # noqa: E402

import adj109_view as A  # noqa: E402
import lower as L  # noqa: E402
import pg as P  # noqa: E402
import verify as V  # noqa: E402

BROKEN_VIEW_ADJ = ("relate pol_map(denied, negated)", "relate pol_map(denied, affirmed)")


# ---------------------------------------------------------------------------------------
# Building one report's graph
# ---------------------------------------------------------------------------------------

def char_offset(doc: bytes, byte_off: int) -> int:
    return len(doc[:byte_off].decode("utf-8"))


def byte_offset(text: str, char_off: int) -> int:
    return len(text[:char_off].encode("utf-8"))


def sentence_of_factory(text: str, doc: bytes):
    """ADJ109's own segmenter (``cues.sentence_bounds``), in byte offsets."""
    def sentence_of(span):
        a, b = char_offset(doc, span[0]), char_offset(doc, span[1])
        s, e = C.sentence_bounds(text, a, b)
        return (byte_offset(text, s), byte_offset(text, e))
    return sentence_of


_YEAR_CUE = re.compile(r"year (\d{4}) < \d{4}")
_SETTING_WORDS = {"er": r"er|ed|emergency", "observation": r"observation"}


def cue_pattern(fact: dict, field: str) -> str | None:
    """A regex for the words of ``fact``'s cue for ``field``, or None if there is none."""
    cue = fact.get("cues", {}).get(field)
    if not cue:
        return None
    if field == "timing":
        m = _YEAR_CUE.fullmatch(cue)
        if m:
            return m.group(1)
    if field == "setting":
        return _SETTING_WORDS.get(fact["setting"])
    words = re.findall(r"[a-z0-9']+", cue.lower())
    return r"\W+".join(re.escape(w) for w in words) if words else None


def locate_cue(text: str, doc: bytes, fact: dict, field: str, sentence_of) -> list[tuple[int, int]]:
    """The byte span of the cue's words nearest the mention, inside its sentence."""
    pat = cue_pattern(fact, field)
    if pat is None:
        return []
    s0, s1 = sentence_of(fact["span"])
    a, b = char_offset(doc, s0), char_offset(doc, s1)
    m0 = char_offset(doc, fact["span"][0])
    best = None
    for m in re.finditer(rf"(?<![A-Za-z0-9])(?:{pat})(?![A-Za-z0-9])", text[a:b], re.IGNORECASE):
        cs, ce = a + m.start(), a + m.end()
        d = abs(cs - m0)
        if best is None or d < best[0]:
            best = (d, cs, ce)
    if best is None:
        return []
    return [(byte_offset(text, best[1]), byte_offset(text, best[2]))]


def report_graph(text: str, vax_year) -> tuple[bytes, list[dict], P.Graph]:
    """A report's shown bytes, ADJ109's flat facts over them, and their graph."""
    shown = X.shown(text)
    doc = shown.encode("utf-8")
    facts = X.facts(text, vax_year)
    sentence_of = sentence_of_factory(shown, doc)
    g = A.from_flat(doc, facts, sentence_of,
                    lambda f, field: locate_cue(shown, doc, f, field, sentence_of))
    return doc, facts, g


# ---------------------------------------------------------------------------------------
# Comparable decisions
# ---------------------------------------------------------------------------------------

def decision(facts: list[dict]) -> tuple:
    d = R.decide([{k: f[k] for k in ("kind", "polarity", "subject", "timing", "setting", "span")} for f in facts],
                 frozenset())
    met = frozenset((k, tuple(s)) for k, spans in d["criteria"].items() for s in spans)
    rej = frozenset((tuple(s), g) for _, s, g in d["rejected"])
    return d["output"], met, rej


def adj_decisions(cases: list[tuple[V.Verified, dict[str, tuple]]], rulebook: str, view_rules: str, run_adj,
                  batch: int = 40) -> list[tuple]:
    """Run each verified graph through lower + view rules + the unchanged rulebook.
    ``cases[i] = (verified, id_to_span)``; answers come back keyed by node id."""
    out = []
    for i in range(0, len(cases), batch):
        chunk = cases[i:i + batch]
        lines = [rulebook, view_rules]
        for c, (v, _) in enumerate(chunk):
            lines += L.lower(v, f"c{c}")
        lines.append(Q.QUERIES)
        got = Q.parse_answers(run_adj("\n".join(lines)), len(chunk))
        for (_, ids), (output, met, rej) in zip(chunk, got):
            out.append((output, frozenset((k, ids[f"n{n}"]) for k, n in met),
                        frozenset((ids[f"n{n}"], g) for n, g in rej)))
    return out


def run(reports, run_adj, rulebook: str, view_rules: str) -> dict:
    """``reports`` yields dicts with ``text`` and ``vax_year`` (the dev split)."""
    n = n_facts = 0
    fails: Counter = Counter()
    origins: Counter = Counter()
    graph_shapes: Counter = Counter()
    unaccounted = total_bytes = 0
    py_agree = py_control_mismatch = 0
    cases, flat = [], []
    digests = hashlib.sha256()
    broken_pol = dict(A.POLARITY, Denied="affirmed")
    for r in reports:
        n += 1
        doc, facts, g = report_graph(r["text"], r.get("vax_year"))
        n_facts += len(facts)
        raw = P.dumps(g)
        rep = V.verify(raw, doc, A.SCHEMA)
        if not rep.ok:
            fails.update(f.check for f in rep.failures)
            continue
        v = rep.verified
        digests.update(v.digest.encode())
        unaccounted += v.unaccounted_bytes
        total_bytes += len(doc)
        for e in g.edges:
            if e.rel != "Contains":
                origins[f"{e.rel}:{e.origin}"] += 1
        graph_shapes["flat_tree" if all(e.rel == "Contains" for e in g.edges) else "with_attribute_edges"] += 1
        f_dec = decision(facts)
        viewed = A.view(v)
        if decision(viewed) == f_dec:
            py_agree += 1
        if decision([dict(x, polarity=broken_pol[next(k for k, val in A.POLARITY.items() if val == x["polarity"])])
                     for x in viewed]) != f_dec:
            py_control_mismatch += 1
        cases.append((v, {x["id"]: tuple(x["span"]) for x in viewed}))
        flat.append(f_dec)
    adj = adj_decisions(cases, rulebook, view_rules, run_adj)
    adj_agree = sum(a == f for a, f in zip(adj, flat))
    if view_rules.count(BROKEN_VIEW_ADJ[0]) != 1:
        raise ValueError("negative control: the polarity map line was not found exactly once")
    broken = adj_decisions(cases, rulebook, view_rules.replace(*BROKEN_VIEW_ADJ), run_adj)
    adj_control_mismatch = sum(a != f for a, f in zip(broken, flat))
    outputs = Counter(f[0] for f in flat)
    return {
        "reports": n, "facts": n_facts, "graphs_verified": len(cases), "verify_failures_by_check": dict(fails),
        "attribute_edges_by_rel_and_origin": dict(sorted(origins.items())), "graph_shapes": dict(graph_shapes),
        "unaccounted_bytes": unaccounted, "document_bytes": total_bytes,
        "flat_outputs": dict(sorted(outputs.items())),
        "python_view": {"agree": py_agree, "mismatch": len(cases) - py_agree},
        "adj_lang_view": {"agree": adj_agree, "mismatch": len(cases) - adj_agree},
        "control": {"python_broken_view_mismatches": py_control_mismatch,
                    "adj_lang_broken_view_mismatches": adj_control_mismatch},
        "graph_digests_sha256": digests.hexdigest(),
        "equivalent": len(cases) == n and py_agree == n and adj_agree == n,
        "control_detected": py_control_mismatch > 0 and adj_control_mismatch > 0,
    }


def subprocess_runner(binary: str):
    def run_adj(src: str) -> list[str]:
        p = subprocess.run([binary], input=src, capture_output=True, text=True, check=False)
        if p.returncode != 0:
            raise RuntimeError(f"adjrun failed ({p.returncode}): {p.stderr.strip()[:300]}")
        return p.stdout.splitlines()
    return run_adj


def dev_reports(path: str):
    with open(path, encoding="utf-8") as fh:
        for line in fh:
            r = json.loads(line)
            if r.get("split") == "dev":
                yield r


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--reports", required=True, help="ADJ109 ser_reports.jsonl (outside the repository)")
    ap.add_argument("--adjrun", required=True, help="path to the built adjrun binary")
    ap.add_argument("--out", required=True, help="counts-only JSON (safe to commit)")
    a = ap.parse_args(argv)
    rulebook_path = os.path.join(ADJ109, "rulebook", "seriousness.adj")
    with open(rulebook_path, encoding="utf-8") as fh:
        rulebook = fh.read()
    view_rules = A.view_rules()
    with open(a.adjrun, "rb") as fh:
        adjrun_sha = hashlib.sha256(fh.read()).hexdigest()
    out = run(dev_reports(a.reports), subprocess_runner(a.adjrun), rulebook, view_rules)
    out["rulebook_sha256"] = hashlib.sha256(rulebook.encode("utf-8")).hexdigest()
    out["view_rules_sha256"] = hashlib.sha256(view_rules.encode("utf-8")).hexdigest()
    out["adjrun_sha256"] = adjrun_sha
    with open(a.out, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(out, indent=1, sort_keys=True) + "\n")
    print(json.dumps({k: out[k] for k in ("reports", "graphs_verified", "equivalent", "control_detected")}))
    return 0 if out["equivalent"] and out["control_detected"] else 1


if __name__ == "__main__":
    sys.exit(main())

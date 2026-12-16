"""evaluate.py -- validation (threshold tuning, checkpoint selection) and held-out test scoring.

    python evaluate.py select CKPT_DIR_PREFIX OUT.json          # pick the checkpoint on validation
    python evaluate.py test WEIGHTS.npz META.json SELECT.json OUT.json [split]   # report (default split: test)
    python evaluate.py score RECORDS.jsonl.gz OUT.json [split]   # score records another arm produced (v1, an LLM arm)

Selection and thresholds use ONLY the ``validation`` splits.  The test splits are read once, by
``test``.  Nothing here reads the benchmark directory.
"""

from __future__ import annotations

import glob
import gzip
import json
import re
import resource
import sys
import time

import adj106_core as C
import metrics as M
import pipeline as P

TIERS = ("template", "phee", "real_naranjo")
GRID = [0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9]


def make_extractor(npz: str, thresholds: dict, meta: dict | None = None) -> P.PointerExtractor:
    p = C.load_weights(npz)
    return P.PointerExtractor(p, C.weights_sha256(p), thresholds, meta)


def admitted_facts(ex, rec: dict) -> list[dict]:
    raw = rec["text"].encode("utf-8")
    res = ex.extract(rec["text"])
    return P.gate(raw, res.facts)[0]


def _micro_overlap(ex, tiers_recs: list[list[dict]], group: str) -> dict:
    """Micro overlap-F1 over classes of one group, pooled over the given record lists."""
    gl, pl = [], []
    for recs in tiers_recs:
        for r in recs:
            kept = M.gold_of(r)["kept"]
            gl.append([f for f in kept if (f["_class"] < C.N_ITEM_CLASSES) == (group == "item")])
            pl.append([f for f in admitted_facts(ex, r) if (C.class_of_fact(f) < C.N_ITEM_CLASSES) == (group == "item")])
    return M.micro(M.span_scores(gl, pl, M.key_variant, "overlap"))


def tune(ex: P.PointerExtractor, val: dict) -> tuple[dict, dict]:
    """Best (item, other) thresholds on validation: each maximises the pooled micro overlap-F1 of
    its class group (item: template + real; other: template + phee).  The model is run once per
    document (cached), only the thresholding is repeated."""
    best, curves = {}, {}
    for group, tiers in (("item", ("template", "real_naranjo")), ("other", ("template", "phee"))):
        rows = []
        for tau in GRID:
            ex.thresholds = {"item": tau if group == "item" else 0.5, "other": tau if group == "other" else 0.5}
            f1 = _micro_overlap(ex, [val[t] for t in tiers], group)["f1"] or 0.0
            rows.append((f1, tau))
        curves[group] = [dict(tau=t, f1=f) for f, t in rows]
        best[group] = max(rows, key=lambda r: (r[0], -r[1]))[1]
    return dict(item=best["item"], other=best["other"]), curves


def load_val() -> dict:
    return {t: C.load_split(t, "validation") for t in TIERS}


def select(prefix: str, outp: str):
    val = load_val()
    rows = []
    for npz in sorted(glob.glob(prefix + ".step*.npz"), key=lambda s: int(re.search(r"step(\d+)", s).group(1))):
        ex = make_extractor(npz, {"item": 0.5, "other": 0.5})
        thr, curves = tune(ex, val)
        ex.thresholds = thr
        f_t = _micro_overlap(ex, [val["template"]], "item")["f1"] or 0.0
        f_r = _micro_overlap(ex, [val["real_naranjo"]], "item")["f1"] or 0.0
        f_p = _micro_overlap(ex, [val["phee"]], "other")["f1"] or 0.0
        score = (f_t + f_r + f_p) / 3
        rows.append(dict(weights=npz, step=int(re.search(r"step(\d+)", npz).group(1)), thresholds=thr,
                         val_item_f1_template=f_t, val_item_f1_real=f_r, val_other_f1_phee=f_p, val_score=score,
                         weights_sha256=ex.weights_sha256))
        print(rows[-1], flush=True)
    best = max(rows, key=lambda r: (r["val_score"], -r["step"]))
    json.dump(dict(rows=rows, selected=best, rule="max mean(item F1 overlap on template val, item F1 on real val, "
                   "other F1 on phee val), thresholds tuned per checkpoint on validation"),
              open(outp, "w"), indent=1, sort_keys=True)
    print("selected", best["step"], best["val_score"])


# ---------------------------------------------------------------------------- test
def narrative_only(text: str) -> str:
    """Delete every table line (table caption lines and ``a | b | c`` rows).  What is left is
    the prose of the article, which is what the benchmark would show."""
    return "\n".join(ln for ln in text.split("\n") if " | " not in ln and not ln.startswith("Table:"))


def eval_tier(ex, tier: str, recs: list[dict], tag: str = "") -> dict:
    t0 = time.perf_counter()
    out_recs = [P.run_case(ex, r["text"]) for r in recs]
    res = score_tier(tier, recs, out_recs, tag)
    res["cpu"] = dict(ms_per_doc_incl_record=1000 * (time.perf_counter() - t0) / len(recs))
    return res


def score_tier(tier: str, recs: list[dict], out_recs: list[dict], tag: str = "") -> dict:
    """Every metric of one tier from the documents and the records an arm produced for them (any producer: the
    records only need the record/1 fields).  Gold is the layered gold of ``metrics.gold_of`` (README 10.3)."""
    for r, o in zip(recs, out_recs, strict=True):
        if o["input"]["sha256"] != C.sha_bytes(r["text"].encode("utf-8")):
            raise ValueError(f"record for {r['id']} was made from other input bytes")
    golds = [M.gold_of(r) for r in recs]
    # Each tier annotates only some predicates, so span metrics are scored on the classes the tier
    # labels: template = all, phee = everything except the Naranjo items, real = Naranjo items only.
    def in_scope(f):
        is_item = f["predicate"] in C.ITEM_PREDS
        return True if tier == "template" else (not is_item if tier == "phee" else is_item)
    preds = [[f for f in o["facts"] if in_scope(f)] for o in out_recs]
    gk = [[f for f in g["kept"] if in_scope(f)] for g in golds]
    res: dict = dict(tier=tier + tag, n_docs=len(recs), gold_facts_resolved=sum(len(k) for k in gk),
                     gold_facts_dropped_overlap=sum(g["dropped"] for g in golds),
                     scope={"template": "all predicates", "phee": "all but Naranjo items",
                            "real_naranjo": "Naranjo items only"}[tier])
    res["span_exact"] = M.span_scores(gk, preds, M.key_variant, "exact")
    res["span_overlap"] = M.span_scores(gk, preds, M.key_variant, "overlap")
    res["predicate_exact"] = M.span_scores(gk, preds, M.key_predicate, "exact")
    res["predicate_overlap"] = M.span_scores(gk, preds, M.key_predicate, "overlap")
    res["micro_exact"] = M.micro(res["span_exact"])
    res["micro_overlap"] = M.micro(res["span_overlap"])
    items = M.micro(res["span_overlap"], {k for k in res["span_overlap"] if k.split("=")[0] in C.ITEM_PREDS})
    res["item_micro_overlap"] = items
    # citation validity, over everything the extractor emitted (before the gate)
    n_cand = n_ok = 0
    for r, o in zip(recs, out_recs):
        raw = r["text"].encode()
        for f in o["extraction"]["candidates"]:
            n_cand += 1
            n_ok += P.COMMON.verify_span(raw, f.get("byte_start"), f.get("byte_end"), f.get("quote"))
    res["citation_validity"] = dict(candidates=n_cand, valid=n_ok, rate=n_ok / n_cand if n_cand else None)
    res["gate_rejected"] = sum(len(o["gate"]["rejected"]) for o in out_recs)
    if tier != "phee":
        ga = [g["answers"] for g in golds]
        pa = [{int(n): a for n, a in o["rulebook"]["naranjo"]["answers"].items()} for o in out_recs]
        res["item_answers"] = M.item_confusion(ga, pa)
        outs = [M.category_outcome(o, g) for o, g in zip(out_recs, golds)]
        res["category"] = M.category_tally(outs)
        res["abstain_reasons"] = {k: sum(o["decision"]["abstain"] == k for o in out_recs) for k in P.ABSTAIN_REASONS}
        res["gold_abstain_reasons"] = {str(k): sum(g["abstain"] == k for g in golds)
                                       for k in {g["abstain"] for g in golds}}
        res["failure_modes"] = {}
        for o, g in zip(out_recs, golds):
            w = M.explain_failure(o, g)
            if w:
                res["failure_modes"][w] = res["failure_modes"].get(w, 0) + 1
        res["risk_coverage"] = M.risk_coverage(out_recs, golds, [0.0, 0.3, 0.5, 0.6, 0.7, 0.8, 0.9, 0.95, 0.99])
        # the ceiling: the rulebook on GOLD facts, against the gold category it defines
        gold_cat = [g["category"] for g in golds]
        res["rulebook_ceiling"] = dict(answers=sum(c is not None for c in gold_cat), n=len(golds),
                                       note="rulebook(gold facts) = gold category by definition; the ceiling is its "
                                            "answer rate")
        if tier == "real_naranjo":
            res["rulebook_vs_authors"] = dict(
                answered=sum(c is not None for c in gold_cat),
                agree=sum(g["category"] == g["stated_category"] for g in golds if g["category"] is not None),
                forced_agree=sum(g["forced"] == g["stated_category"] for g in golds), n=len(golds))
            res["category_vs_authors_stated"] = M.category_tally(
                ["abstain" if o["decision"]["category"] is None else
                 "right" if o["decision"]["category"] == g["stated_category"] else "wrong"
                 for o, g in zip(out_recs, golds)])
    res["record_hashes"] = [o["record_sha256"] for o in out_recs]
    return res


def timing(ex_factory, recs_by_tier: dict) -> dict:
    """Cold-cache inference time per document (model + decode + gate + rulebook), after a
    warm-up call (JIT compile excluded)."""
    ex = ex_factory()
    ex.extract(recs_by_tier["template"][0]["text"])
    out = {}
    for tier, recs in recs_by_tier.items():
        ex = ex_factory()
        t0 = time.perf_counter()
        for r in recs:
            P.run_case(ex, r["text"])
        el = time.perf_counter() - t0
        raw = sum(len(r["text"].encode()) for r in recs)
        out[tier] = dict(n_docs=len(recs), ms_per_doc=1000 * el / len(recs), mean_bytes=raw / len(recs),
                         ms_per_kb=1000 * el / (raw / 1024))
    return out


def test(npz: str, metap: str, thrp: str, outp: str, split: str = "test"):
    meta = json.load(open(metap))
    thr = json.load(open(thrp))
    thr = thr["selected"]["thresholds"]
    mk = lambda: make_extractor(npz, thr, meta)  # noqa: E731
    ex = mk()
    tests = {t: C.load_split(t, split) for t in TIERS}
    res = dict(split=split, weights_sha256=ex.weights_sha256, thresholds=thr, param_count=C.param_count(ex.p),
               code_sha256=C.code_sha256(), pipeline_sha256=P.pipeline_sha256(), rulebook_sha256=P.rulebook_sha256(),
               tiers={})
    for t in TIERS:
        res["tiers"][t] = eval_tier(ex, t, tests[t])
        print(t, "micro overlap", res["tiers"][t]["micro_overlap"], flush=True)
    real_narr = [dict(r, text=narrative_only(r["text"])) for r in tests["real_naranjo"]]
    res["tiers"]["real_narrative_only"] = eval_tier(ex, "real_naranjo", real_narr, tag="_narrative_only")
    # replay: a second inference from a fresh extractor (no cache) must give identical record hashes
    ex2 = mk()
    again = {t: [P.run_case(ex2, r["text"])["record_sha256"] for r in tests[t]] for t in ("template", "real_naranjo")}
    ex3 = mk()
    again["phee"] = [P.run_case(ex3, r["text"])["record_sha256"] for r in tests["phee"][:300]]
    res["replay"] = {t: dict(n=len(h), identical=all(a == b for a, b in zip(h, res["tiers"][t]["record_hashes"])))
                     for t, h in again.items()}
    res["timing"] = timing(mk, {t: tests[t][: (200 if t == "phee" else None)] for t in TIERS})
    res["peak_rss_mb"] = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024
    json.dump(res, open(outp, "w"), indent=1, sort_keys=True)
    print("wrote", outp)


def score(recp: str, outp: str, split: str = "test"):
    """Score records produced elsewhere (lines ``{"tier", "doc_id", "record"}``; tier ``real_narrative_only`` = the real
    documents with their tables deleted) with exactly this file's metrics and gold: the v1-versus-v2 comparison."""
    by_tier: dict = {}
    with gzip.open(recp, "rt", encoding="utf-8") as fh:
        for ln in fh:
            x = json.loads(ln)
            by_tier.setdefault(x["tier"], {})[x["doc_id"]] = x["record"]
    tests = {t: C.load_split(t, split) for t in TIERS}
    tests["real_narrative_only"] = [dict(r, text=narrative_only(r["text"])) for r in tests["real_naranjo"]]
    res = dict(split=split, records=recp, records_sha256=C.file_sha256(recp), tiers={})
    for t, docs in tests.items():
        if t not in by_tier:
            continue
        got = by_tier[t]
        if set(got) != {r["id"] for r in docs}:
            raise ValueError(f"{t}: the records do not cover exactly the {split} documents")
        base = "real_naranjo" if t == "real_narrative_only" else t
        res["tiers"][t] = score_tier(base, docs, [got[r["id"]] for r in docs], "_narrative_only" if base != t else "")
        print(t, "micro overlap", res["tiers"][t]["micro_overlap"], flush=True)
    json.dump(res, open(outp, "w"), indent=1, sort_keys=True)
    print("wrote", outp)


if __name__ == "__main__":
    if sys.argv[1] == "select":
        select(sys.argv[2], sys.argv[3])
    elif sys.argv[1] == "test":
        test(*sys.argv[2:7])
    elif sys.argv[1] == "score":
        score(*sys.argv[2:5])
    else:
        raise SystemExit(__doc__)

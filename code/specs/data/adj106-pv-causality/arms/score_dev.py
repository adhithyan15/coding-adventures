"""score_dev.py -- deterministic scoring of every phase-3 arm on the DEV split.

    PY=<python with jax 0.12 / optax 0.2 / numpy>   (the extractor's environment)
    taskset -c 1-3 nice -n 10 $PY score_dev.py --xml-dir BENCH_XML --runs RUNS.jsonl [RUNS2.jsonl ...] \\
        [--expect-prompts SHA] --outdir results/ --scratch SCRATCH_DIR

``--expect-prompts`` defaults to the bundle recorded in ``prompts/FROZEN.json``.  Run records made with
any other prompt bundle are left out (and counted on stdout); the check cannot be switched off.

Nothing here calls a model.  The LLM arms are recomputed from their RECORDED raw outputs
(``run_arms.py``): that is the replay contract of ADJ-CPU-FIRST -- the model is the recorded edge,
everything from the raw completion to the category is recomputed and must give identical bytes.
The extractor arm (ours, v2) is run here, because it is deterministic CPU code; v1 comes in through
``--v1`` (v1_dev.py, its own process, because v2's code cannot load v1's weights).

Arms and how each becomes right / wrong / abstain::

    majority      always "probable" (the dev majority class)              never abstains
    v2 (primary)  PointerExtractor -> gate -> rulebook                    typed abstentions
                  (extractor/weights/extractor_v2_step4000.npz, thresholds item 0.9 / other 0.5)
    v1 (reference) the same pipeline with v1's code and weights, run by v1_dev.py (item 0.9 / other 0.2)
    <model>-A     parse.decide_a(option log-probs) via pipeline.run_direct
                  abstains when "abstain" is the arg-max option (or the record is malformed)
    <model>-B     parse.parse_b(raw) -> QuoteJsonExtractor -> gate -> rulebook
                  abstains as malformed_output when parse_b refuses the completion,
                  otherwise with the rulebook's typed reason

The output is ``phase3_dev.json`` (every number) and ``phase3_dev.md`` (tables), plus per-case
decisions.  Raw completions are never committed (they quote benchmark text; see
code/specs/data/BENCHMARK-CONTENT-POLICY.md): the committed raw file holds their sha256, token counts
and timings, and the full raw lines are written to ``--scratch``.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import resource
import sys
import time

import devset as D
import llm_arms as L
import parse as PA

EXTRACTOR_DIR = os.path.join(D.ROOT, "extractor")
sys.path.insert(0, EXTRACTOR_DIR)

import adj106_core as C  # noqa: E402
import numpy as np  # noqa: E402
import pipeline as P  # noqa: E402

# Our primary arm: extractor v2 (two label layers, README section 10), thresholds from its validation
# selection (extractor/results/thresholds.json).  v1 is a reference row computed by v1_dev.py.
V2_WEIGHTS = os.path.join(EXTRACTOR_DIR, "weights", "extractor_v2_step4000.npz")
V2_META = os.path.join(EXTRACTOR_DIR, "results", "train_meta.json")
V2_THRESHOLDS_FILE = os.path.join(EXTRACTOR_DIR, "results", "thresholds.json")
V2_THRESHOLDS = {"item": 0.9, "other": 0.5}
CATS = ("definite", "probable", "possible", "doubtful")
MAJORITY = "probable"
BOOT = 10_000
BOOT_SEED = 106


# ---------------------------------------------------------------------------
# Statistics.
# ---------------------------------------------------------------------------
def wilson(k: int, n: int, z: float = 1.959964) -> list | None:
    """95 % Wilson score interval for k successes in n (None when n == 0)."""
    if n == 0:
        return None
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return [round(max(0.0, c - h), 4), round(min(1.0, c + h), 4)]


def paired_boot(a: list[int], b: list[int], seed: int = BOOT_SEED, reps: int = BOOT) -> list:
    """95 % percentile bootstrap CI of mean(a) - mean(b), resampling cases (paired)."""
    a, b = np.asarray(a, float), np.asarray(b, float)
    rng = np.random.default_rng(seed)
    idx = rng.integers(0, len(a), size=(reps, len(a)))
    d = a[idx].mean(1) - b[idx].mean(1)
    return [round(float(np.percentile(d, 2.5)), 4), round(float(np.percentile(d, 97.5)), 4)]


def risk_coverage(rows: list[dict]) -> list[dict]:
    """Answered cases sorted by confidence (high first); one point per distinct threshold."""
    ans = sorted((r for r in rows if r["category"] is not None and r.get("confidence") is not None),
                 key=lambda r: -r["confidence"])
    n, out, wrong, maj_wrong = len(rows), [], 0, 0
    for i, r in enumerate(ans, 1):
        wrong += r["category"] != r["gold"]
        maj_wrong += r["gold"] != MAJORITY          # the majority baseline's risk on the SAME answered cases
        if i == len(ans) or ans[i]["confidence"] != r["confidence"]:
            out.append(dict(threshold=round(r["confidence"], 6), coverage=round(i / n, 4), risk=round(wrong / i, 4),
                            majority_risk_same_cases=round(maj_wrong / i, 4), answered=i))
    return out


def summarize(rows: list[dict], baseline: list[dict] | None) -> dict:
    n = len(rows)
    right = sum(r["category"] == r["gold"] for r in rows if r["category"] is not None)
    answered = sum(r["category"] is not None for r in rows)
    wrong = answered - right
    per = {}
    for g in CATS:
        rs = [r for r in rows if r["gold"] == g]
        if not rs:
            continue
        per[g] = dict(n=len(rs), right=sum(r["category"] == g for r in rs),
                      wrong=sum(r["category"] not in (None, g) for r in rs),
                      abstain=sum(r["category"] is None for r in rs),
                      recall=round(sum(r["category"] == g for r in rs) / len(rs), 4),
                      recall_ci=wilson(sum(r["category"] == g for r in rs), len(rs)))
    pred = {}
    for r in rows:
        k = r["category"] or "abstain"
        pred[k] = pred.get(k, 0) + 1
    confusion = {g: {p: sum(1 for r in rows if r["gold"] == g and (r["category"] or "abstain") == p)
                     for p in (*CATS, "abstain")} for g in per}
    reasons = {}
    for r in rows:
        if r["category"] is None:
            reasons[r["abstain"]] = reasons.get(r["abstain"], 0) + 1
    out = dict(n=n, right=right, wrong=wrong, abstain=n - answered,
               coverage=round(answered / n, 4) if n else None, coverage_ci=wilson(answered, n),
               selective_accuracy=round(right / answered, 4) if answered else None,
               selective_accuracy_ci=wilson(right, answered),
               accuracy_all=round(right / n, 4) if n else None, accuracy_all_ci=wilson(right, n),
               balanced_recall=round(sum(v["recall"] for v in per.values()) / len(per), 4) if per else None,
               per_category=per, predicted=pred, confusion=confusion, abstain_reasons=reasons)
    if baseline is not None:
        bmap = {b["pmcid"]: b for b in baseline}
        a = [int(r["category"] == r["gold"]) for r in rows]
        b = [int(bmap[r["pmcid"]]["category"] == r["gold"]) for r in rows]
        out["vs_majority_accuracy_all_diff"] = round((sum(a) - sum(b)) / n, 4) if n else None
        out["vs_majority_accuracy_all_diff_ci"] = paired_boot(a, b) if n else None
        ans = [i for i, r in enumerate(rows) if r["category"] is not None]
        if ans:
            out["majority_on_answered_selective_accuracy"] = round(sum(b[i] for i in ans) / len(ans), 4)
    if any(r.get("confidence") is not None for r in rows):
        out["risk_coverage"] = risk_coverage(rows)
    if any("forced" in r for r in rows):
        # post-hoc diagnostic (README 11.13): the rulebook's category with abstention switched off
        fr = [r for r in rows if r.get("forced") is not None]
        out["forced_category"] = dict(n=len(fr), right=sum(r["forced"] == r["gold"] for r in fr),
                                      accuracy=round(sum(r["forced"] == r["gold"] for r in fr) / len(fr), 4) if fr else None,
                                      accuracy_ci=wilson(sum(r["forced"] == r["gold"] for r in fr), len(fr)),
                                      predicted={c: sum(r["forced"] == c for r in fr) for c in CATS})
    errs = [abs(r["score"] - r["gold_total"]) for r in rows if r.get("score") is not None and r.get("gold_total") is not None]
    if errs:
        out["score_abs_error"] = dict(n=len(errs), mean=round(sum(errs) / len(errs), 3),
                                      median=float(np.median(errs)), exact=sum(e == 0 for e in errs))
    return out


# ---------------------------------------------------------------------------
# Arms.
# ---------------------------------------------------------------------------
class RecordedDirect:
    """DirectAnswerer over a recorded mode-A output (the model is not called)."""

    kind = "llm-direct-recorded"

    def __init__(self, rec: dict):
        self.rec = rec
        self.last = None

    def answer(self, text: str) -> dict:
        self.last = PA.decide_a(self.rec["output"].get("option_logprobs"))
        return {"category": self.last["category"], "abstain": self.last["abstain"]}


def score_a(case: D.DevCase, rec: dict) -> dict:
    da = RecordedDirect(rec)
    d = P.run_direct(da, case.text)
    return dict(category=d["category"], abstain=d["abstain"], confidence=da.last["confidence"],
                probs=da.last["probs"], score=None)


def locate_first(facts: list[dict], raw: bytes) -> list[dict]:
    """Sensitivity variant (pre-registered, secondary): an ambiguous quote is pinned to its FIRST
    occurrence instead of being rejected.  Absent quotes are still rejected by the gate."""
    out = []
    for f in facts:
        f = dict(f)
        q = f.get("quote")
        if isinstance(q, str) and q:
            at = raw.find(q.encode("utf-8"))
            if at != -1:
                f["byte_start"], f["byte_end"] = at, at + len(q.encode("utf-8"))
        out.append(f)
    return out


def score_b(case: D.DevCase, rec: dict, first_occurrence: bool = False) -> tuple[dict, dict, dict]:
    raw_out = rec["output"].get("raw")
    pr = PA.parse_b(raw_out)
    cite = dict(emitted=0, admitted=0, reasons={})
    if not pr.ok:
        return (dict(category=None, abstain="malformed_output", confidence=None, score=None, parse_error=pr.error),
                cite, {})
    facts = PA.to_candidate_facts(pr.data)
    if first_occurrence:
        facts = locate_first(facts, case.text.encode("utf-8"))
    payload = json.dumps({"facts": facts}, ensure_ascii=False)
    ex = P.QuoteJsonExtractor(lambda _t: payload, model_id=f"{rec['model']}:{rec['provenance']['model_sha256']}")
    r = P.run_case(ex, case.text)
    cite["emitted"] = len(facts)
    cite["admitted"] = len(r["facts"])
    for w in r["extraction"]["withheld"]:
        cite["reasons"][w["reason"]] = cite["reasons"].get(w["reason"], 0) + 1
    for g in r["gate"]["rejected"]:
        cite["reasons"][g["reason"]] = cite["reasons"].get(g["reason"], 0) + 1
    dec = r["decision"]
    return (dict(category=dec["category"], abstain=dec["abstain"], confidence=None, forced=dec["category_if_forced"],
                 score=r["rulebook"]["naranjo"]["score"], answers=r["rulebook"]["naranjo"]["answers"]), cite, r)


def run_v2(cases: list[D.DevCase]) -> tuple[dict, dict, dict]:
    with open(V2_THRESHOLDS_FILE, encoding="utf-8") as fh:
        if json.load(fh) != V2_THRESHOLDS:
            raise ValueError("extractor/results/thresholds.json differs from the frozen v2 thresholds")
    with open(V2_META, encoding="utf-8") as fh:
        meta = json.load(fh)
    p = C.load_weights(V2_WEIGHTS)
    ex = P.PointerExtractor(p, C.weights_sha256(p), V2_THRESHOLDS, meta)
    ex.extract("warm-up text.")                      # JIT compile outside the timed loop
    ex._cache.clear()
    out, recs, times = {}, {}, []
    for c in cases:
        t0 = time.process_time()
        w0 = time.time()
        r = P.run_case(ex, c.text)
        times.append((time.process_time() - t0, time.time() - w0))
        d = r["decision"]
        out[c.pmcid] = dict(category=d["category"], abstain=d["abstain"], confidence=d["confidence"],
                            forced=d["category_if_forced"], score=r["rulebook"]["naranjo"]["score"],
                            answers=r["rulebook"]["naranjo"]["answers"])
        recs[c.pmcid] = r
    cost = dict(param_count=C.param_count(p), weights_sha256=C.weights_sha256(p),
                weights_file_sha256=C.file_sha256(V2_WEIGHTS), thresholds=V2_THRESHOLDS, code_sha256=C.code_sha256(),
                cpu_s_per_doc_mean=round(sum(t for t, _ in times) / len(times), 3),
                wall_s_per_doc_mean=round(sum(w for _, w in times) / len(times), 3),
                peak_rss_mb=round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024, 1))
    return out, recs, cost


def load_runs(paths: list[str], bundle: str, skipped: dict | None = None) -> dict[tuple, dict]:
    """(pmcid, model, mode) -> record; only dev PMCIDs; only records made with prompt ``bundle``.
    A later line for the same key replaces an earlier one (a re-run after a crash).  Records of any
    other bundle are counted in ``skipped`` (bundle -> lines) so the caller can report them."""
    if not isinstance(bundle, str) or not bundle:
        raise ValueError("an expected prompt bundle is required")
    out = {}
    for p in paths:
        with open(p, encoding="utf-8") as fh:
            for line in fh:
                try:
                    r = json.loads(line)
                    key = (r["pmcid"], r["model"], r["mode"])
                    b = r["provenance"]["prompts"]["bundle"]
                except (ValueError, KeyError, TypeError):
                    continue
                if not D.is_dev(D.CANON.checked_pmcid(r["pmcid"])):
                    raise D.SplitViolation("a run record names a non-dev PMCID")
                if b != bundle:
                    if skipped is not None:
                        skipped[b] = skipped.get(b, 0) + 1
                    continue
                out[key] = r
    return out


def cost_of(recs: list[dict]) -> dict:
    o = [r["output"] for r in recs]
    if not o:
        return {}
    w = [x["wall_s"] for x in o]
    return dict(n=len(o), wall_s_total=round(sum(w), 1), wall_s_per_doc_mean=round(sum(w) / len(w), 2),
                wall_s_per_doc_median=round(float(np.median(w)), 2),
                prompt_tokens_mean=round(sum(x["prompt_tokens"] for x in o) / len(o), 1),
                prompt_tokens_evaluated_mean=round(sum(x["prompt_tokens_evaluated"] for x in o) / len(o), 1),
                gen_tokens_mean=round(sum(x["gen_tokens"] for x in o) / len(o), 1),
                gen_tokens_max=max(x["gen_tokens"] for x in o),
                truncated=sum(bool(r["truncated"]) for r in recs))


def main(argv=None) -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--xml-dir", required=True)
    ap.add_argument("--runs", nargs="*", default=[])
    ap.add_argument("--expect-prompts", default=None,
                    help="prompt bundle sha256 the run records must carry (default: prompts/FROZEN.json)")
    ap.add_argument("--outdir", required=True)
    ap.add_argument("--scratch", required=True, help="where full per-case pipeline records are written")
    ap.add_argument("--v1", default=None, help="v1_dev.py output: the v1 extractor as a reference row")
    a = ap.parse_args(argv)
    os.makedirs(a.outdir, exist_ok=True)
    os.makedirs(a.scratch, exist_ok=True)
    cases = D.load_dev_cases(D.xml_dir_reader(a.xml_dir))
    gold = D.load_dev_gold()
    redistributable = D.redistributable_dev()
    byid = {c.pmcid: c for c in cases}
    expected = a.expect_prompts if a.expect_prompts is not None else L.frozen_bundle()
    skipped: dict[str, int] = {}
    runs = load_runs(a.runs, expected, skipped)
    print(f"prompt bundle enforced: {expected}; run lines with another bundle left out: {skipped or 'none'}",
          flush=True)

    arms: dict[str, dict[str, dict]] = {"majority": {c.pmcid: dict(category=MAJORITY, abstain=None, confidence=None,
                                                                    score=None) for c in cases}}
    v2, v2_recs, v2_cost = run_v2(cases)
    arms["v2"] = v2
    citations, costs, full = {}, {"v2": v2_cost}, {"v2": v2_recs}
    if a.v1:
        with open(a.v1, encoding="utf-8") as fh:
            v1 = json.load(fh)
        if sorted(v1["decisions"]) != sorted(byid) or any(
                v1["decisions"][pm]["input_sha256"] != byid[pm].text_sha256 for pm in byid):
            raise ValueError("v1 decisions are not on the same dev inputs")
        arms["v1"] = {pm: {k: d[k] for k in ("category", "abstain", "confidence", "forced", "score", "answers")}
                      for pm, d in v1["decisions"].items()}
        costs["v1"] = v1["cost"]
    for model in sorted({k[1] for k in runs}):
        for mode in ("A", "B"):
            keys = [k for k in runs if k[1] == model and k[2] == mode]
            if not keys:
                continue
            name = f"{model}-{mode}"
            arms[name], full[name] = {}, {}
            if mode == "B":
                arms[name + "-firstocc"] = {}
                tot = dict(emitted=0, admitted=0, reasons={}, cases_parse_error=0)
            for pm in sorted(k[0] for k in keys):
                rec = runs[(pm, model, mode)]
                if rec["input_sha256"] != byid[pm].text_sha256:
                    raise ValueError(f"{pm}: run record was made on different input bytes")
                if mode == "A":
                    arms[name][pm] = score_a(byid[pm], rec)
                else:
                    d, cite, r = score_b(byid[pm], rec)
                    arms[name][pm] = d
                    if r:                              # malformed output: no pipeline record exists
                        full[name][pm] = r
                    tot["emitted"] += cite["emitted"]
                    tot["admitted"] += cite["admitted"]
                    tot["cases_parse_error"] += d["abstain"] == "malformed_output"
                    for k2, v in cite["reasons"].items():
                        tot["reasons"][k2] = tot["reasons"].get(k2, 0) + v
                    arms[name + "-firstocc"][pm] = score_b(byid[pm], rec, first_occurrence=True)[0]
            if mode == "B":
                tot["validity"] = round(tot["admitted"] / tot["emitted"], 4) if tot["emitted"] else None
                tot["validity_ci"] = wilson(tot["admitted"], tot["emitted"])
                citations[name] = tot
            costs[name] = cost_of([runs[k] for k in keys])

    def rows_for(arm: str, ids: list[str]) -> list[dict]:
        return [dict(pmcid=pm, gold=gold[pm].category, gold_total=gold[pm].total, **arms[arm][pm]) for pm in ids]

    all_ids = [c.pmcid for c in cases]
    common = [pm for pm in all_ids if all(pm in arms[x] for x in arms)]
    res = dict(schema="adj106.phase3.dev/1", n_dev=len(cases), common_n=len(common),
               gold_distribution={g: sum(1 for pm in all_ids if gold[pm].category == g) for g in CATS},
               arms={}, arms_common={}, citations=citations, cost=costs,
               provenance=dict(prompts=(next(iter(runs.values()))["provenance"]["prompts"] if runs else None),
                               v2_thresholds=V2_THRESHOLDS, pipeline_sha256=P.pipeline_sha256(),
                               rulebook_sha256=P.rulebook_sha256(), extractor_code_sha256=C.code_sha256(),
                               run_files=[os.path.basename(x) for x in a.runs]))
    for arm in arms:
        ids = [pm for pm in all_ids if pm in arms[arm]]
        res["arms"][arm] = summarize(rows_for(arm, ids), rows_for("majority", ids))
        res["arms_common"][arm] = summarize(rows_for(arm, common), rows_for("majority", common))

    # per-case decisions (dev only) and a replay digest of them
    dec_lines = []
    for arm in arms:
        for pm in all_ids:
            if pm in arms[arm]:
                d = arms[arm][pm]
                dec_lines.append(C.canon(dict(arm=arm, pmcid=pm, category=d["category"], abstain=d["abstain"],
                                              confidence=d.get("confidence"), score=d.get("score"),
                                              answers=d.get("answers"), parse_error=d.get("parse_error"),
                                              gold=gold[pm].category)))
    dec_blob = ("\n".join(dec_lines) + "\n").encode()
    res["decisions_sha256"] = C.sha_bytes(dec_blob)
    with open(os.path.join(a.outdir, "phase3_dev_decisions.jsonl"), "wb") as fh:
        fh.write(dec_blob)
    # full records -> scratch; their hashes -> results
    rec_hashes = {}
    for arm, recs in full.items():
        with open(os.path.join(a.scratch, f"records_{arm}.jsonl"), "w", encoding="utf-8") as fh:
            for pm in sorted(recs):
                fh.write(C.canon(recs[pm]) + "\n")
                rec_hashes.setdefault(arm, {})[pm] = recs[pm]["record_sha256"]
    res["pipeline_record_sha256"] = rec_hashes
    # raw outputs: full for redistributable licences, hashes only otherwise
    raw_lines, full_raw = [], []
    for (pm, model, mode), r in sorted(runs.items()):
        o = dict(r["output"])
        rawtxt = o.pop("raw", None)
        line = dict(pmcid=pm, model=model, mode=mode, input_sha256=r["input_sha256"], truncated=r["truncated"],
                    prompt_tokens_sha256=r["prompt_sha256"], output=o, finished_utc=r["finished_utc"])
        if rawtxt is not None:
            line["raw_sha256"] = C.sha_bytes(rawtxt.encode("utf-8"))
            line["raw_licence"] = "redistributable" if redistributable.get(pm) else "cc by-nc-nd"
        raw_lines.append(C.canon(line))
        if rawtxt is not None:
            full_raw.append(C.canon(dict(line, raw=rawtxt)))
    # committed: hashes, token counts and timings only (a raw completion quotes benchmark text, which
    # the repository's benchmark content policy keeps out of git); the raw text stays in --scratch
    with open(os.path.join(a.outdir, "phase3_dev_raw.jsonl"), "w", encoding="utf-8") as fh:
        fh.write("\n".join(raw_lines) + ("\n" if raw_lines else ""))
    with open(os.path.join(a.scratch, "phase3_dev_raw_full.jsonl"), "w", encoding="utf-8") as fh:
        fh.write("\n".join(full_raw) + ("\n" if full_raw else ""))
    if runs:
        res["run_provenance"] = {m: next(r["provenance"] for k, r in runs.items() if k[1] == m)
                                 for m in sorted({k[1] for k in runs})}
    with open(os.path.join(a.outdir, "phase3_dev.json"), "w", encoding="utf-8") as fh:
        json.dump(res, fh, indent=1, sort_keys=True, ensure_ascii=False)
        fh.write("\n")
    print(json.dumps({k: {x: v.get(x) for x in ("n", "right", "wrong", "abstain", "coverage", "selective_accuracy",
                                                 "accuracy_all")} for k, v in res["arms"].items()}, indent=1))
    print("decisions_sha256", res["decisions_sha256"])


if __name__ == "__main__":
    sys.exit(main())

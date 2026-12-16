"""run_arms.py -- resumable phase-3 runner for the local-LLM arms, on the DEV split only.

    taskset -c 1-3 nice -n 10 VENV/python run_arms.py --model phi --modes A,B \\
        --xml-dir BENCH_XML --model-dir MODELS --out RUNS.jsonl [--cases all|pilot|subset:N] \\
        [--expect-prompts SHA]

``--expect-prompts`` defaults to the bundle recorded in ``prompts/FROZEN.json``; the runner always
compares the live prompt bundle with it and refuses to run on a mismatch (there is no way to skip
the check: an explicit SHA only replaces the expected value).

One JSON line per (case, model, mode) is appended and fsync-ed as soon as it exists, so a killed
run resumes where it stopped: a line whose (pmcid, model, mode, prompts bundle sha, model sha) is
already in ``--out`` is skipped.  Each line carries everything needed to recompute the decision
without a model: the raw completion (mode B) or the option log-probabilities (mode A), the token
counts and timings, the report sha256 and whether it was truncated, and the provenance block
(model sha256, prompt shas, decoding parameters, llama.cpp version string).

Case sets (all are subsets of dev; the split guard in ``devset.py`` runs first):

* ``all``       the 52 dev cases in manifest order;
* ``pilot``     the first 5 of the seeded dev ordering (sha256("adj106-phase3-order:" + PMCID));
* ``subset:N``  the first N of that same ordering (README 11.7, scope cut (b)).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
import time

import devset as D
import llm_arms as L

ORDER_SALT = "adj106-phase3-order:"


def seeded_order(pmcids: list[str]) -> list[str]:
    return sorted(pmcids, key=lambda p: hashlib.sha256((ORDER_SALT + p).encode()).hexdigest())


def select(cases: list[D.DevCase], which: str) -> list[D.DevCase]:
    if which == "all":
        return cases
    order = seeded_order([c.pmcid for c in cases])
    if which == "pilot":
        keep = order[:5]
    elif which.startswith("subset:"):
        keep = order[: int(which.split(":", 1)[1])]
    else:
        raise SystemExit(f"unknown case set {which!r}")
    pos = {p: i for i, p in enumerate(keep)}
    return sorted((c for c in cases if c.pmcid in pos), key=lambda c: pos[c.pmcid])


def done_keys(path: str) -> set[tuple]:
    out = set()
    if not os.path.exists(path):
        return out
    with open(path, encoding="utf-8") as fh:
        for line in fh:
            try:
                r = json.loads(line)
                out.add((r["pmcid"], r["model"], r["mode"], r["provenance"]["prompts"]["bundle"],
                         r["provenance"]["model_sha256"]))
            except (ValueError, KeyError, TypeError):
                continue                       # a torn last line from a kill: ignored, case re-run
    return out


def append(path: str, rec: dict) -> None:
    with open(path, "a", encoding="utf-8") as fh:
        fh.write(json.dumps(rec, ensure_ascii=False, sort_keys=True) + "\n")
        fh.flush()
        os.fsync(fh.fileno())


def main(argv=None) -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", required=True, choices=sorted(L.MODELS))
    ap.add_argument("--modes", default="A,B")
    ap.add_argument("--xml-dir", required=True)
    ap.add_argument("--model-dir", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--cases", default="all")
    ap.add_argument("--expect-prompts", default=None,
                    help="expected prompt bundle sha256 (default: prompts/FROZEN.json); a mismatch is refused")
    a = ap.parse_args(argv)
    modes = [m for m in a.modes.split(",") if m]
    if not set(modes) <= {"A", "B"}:
        raise SystemExit("modes are A and/or B")
    expected = a.expect_prompts if a.expect_prompts is not None else L.frozen_bundle()
    shas = L.prompt_shas()
    if shas["bundle"] != expected:
        raise SystemExit(f"prompt bundle {shas['bundle']} != expected {expected}: prompts changed after freeze")
    prompts = L.load_prompts()
    spec = L.MODELS[a.model]
    cases = select(D.load_dev_cases(D.xml_dir_reader(a.xml_dir)), a.cases)
    done = done_keys(a.out)
    todo = [(c, m) for c in cases for m in modes if (c.pmcid, a.model, m, shas["bundle"], spec.sha256) not in done]
    print(f"{a.model}: {len(cases)} dev cases x {modes}: {len(todo)} to run", flush=True)
    if not todo:
        return
    t_load = time.time()
    lm = L.LocalModel(spec, a.model_dir).load()
    load_s = round(time.time() - t_load, 1)
    prov = dict(model_tag=spec.tag, family=spec.family, repo=spec.repo, revision=spec.revision, file=spec.filename,
                license=spec.license, model_sha256=spec.sha256, chat_format=spec.chat, prompts=shas,
                decoding=L.decoding_params(), runtime=L.runtime_versions(), bos=lm.bos, load_s=load_s,
                affinity=sorted(os.sched_getaffinity(0)), nice=os.nice(0))
    pending = {(c.pmcid, m) for c, m in todo}
    for c in cases:
        want = [m for m in modes if (c.pmcid, m) in pending]
        if not want:
            continue
        report, trunc, n_b = L.fit_report(lm.tok, prompts, spec.chat, c.suspect_drug, c.adverse_event, c.text, lm.bos)
        for m in want:
            toks = lm.tok(L.segments(prompts, spec.chat, c.suspect_drug, c.adverse_event, report, m), lm.bos)
            out = lm.run_a(toks) if m == "A" else lm.run_b(toks)
            rec = dict(pmcid=c.pmcid, model=a.model, mode=m, input_sha256=c.text_sha256,
                       shown_sha256=L.sha256_hex(report.encode()), truncated=trunc, prompt_sha256=L.sha256_hex(
                           json.dumps(toks).encode()), provenance=prov, output=out,
                       finished_utc=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
            append(a.out, rec)
            print(f"{c.pmcid} {a.model} {m}: {out['wall_s']:.1f}s prompt_eval={out['prompt_tokens_evaluated']} "
                  f"gen={out['gen_tokens']}", flush=True)


if __name__ == "__main__":
    sys.exit(main())

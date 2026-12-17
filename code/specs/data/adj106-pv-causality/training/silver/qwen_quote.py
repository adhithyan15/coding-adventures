"""qwen_quote.py -- the nondeterministic edge of the silver tier: a local model points at evidence (README 12.4).

    taskset -c 1-3 nice -n 10 VENV/python silver/qwen_quote.py --xml-dir XML --plan PLAN.json \\
        --model-dir MODELS --out RUNS.jsonl [--first N] [--skip M] [--expect-bundle SHA]

For each planned document (in the plan's seeded order), the model reads the silver text (no tables)
and, for each Naranjo item whose answer the authors' table gives, is asked to copy the sentence(s)
that support that answer.  Output: one fsync-ed JSON line per document with the raw completion,
token counts, timings and every hash needed to bind it (text, asked items, prompt tokens, model,
prompt bundle).  A killed run resumes: a PMCID already in ``--out`` with the same bundle is skipped.

Only Qwen3-8B Q4_K_M, pinned by sha256 (``build_silver.MODEL``), runs here; no network, no cloud
model.  Greedy decoding under a JSON-schema grammar; the completion is recorded verbatim and judged
later, with no model, by ``build_silver.build_facts``.  The model's words never become training text.

Control tokens appear only in the chat wrapper: every other segment (instructions, report) is
tokenized with ``special=False``, so a report that contains ``<|im_end|>`` cannot inject one.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import build_silver as B  # noqa: E402
from common import sha256_hex  # noqa: E402


def tokenize(llm, segs: list[tuple[str, bool]]) -> list[int]:
    toks = [llm.token_bos()] if llm._model.add_bos_token() else []
    for text, control in segs:
        if text:
            toks.extend(llm.tokenize(text.encode("utf-8"), add_bos=False, special=control))
    return toks


def fit(llm, prompts: dict, report: str, asked: list[list]) -> tuple[str, bool, list[int]]:
    """The longest head of ``report`` (cut at whitespace, marker appended) whose prompt fits the context with the
    output budget and a margin.  Returns (report as shown, truncated?, prompt tokens)."""
    dec = B.DECODING
    limit = dec["n_ctx"] - dec["max_tokens"] - dec["ctx_margin"]
    toks = tokenize(llm, B.segments(prompts, report, asked))
    if len(toks) <= limit:
        return report, False, toks
    cuts = [i for i, ch in enumerate(report) if ch.isspace()] or [len(report) // 2]
    lo, hi, best = 0, len(cuts) - 1, None
    while lo <= hi:
        mid = (lo + hi) // 2
        cand = report[: cuts[mid]].rstrip() + dec["trunc_mark"]
        t = tokenize(llm, B.segments(prompts, cand, asked))
        if len(t) <= limit:
            best, lo = (cand, t), mid + 1
        else:
            hi = mid - 1
    if best is None:
        raise ValueError("prompt does not fit even with an empty report")
    return best[0], True, best[1]


def done(path: Path, bundle: str) -> set[str]:
    out: set[str] = set()
    if path.exists():
        for ln in path.read_text(encoding="utf-8").splitlines():
            try:
                d = json.loads(ln)
                if d["prompt_bundle_sha256"] == bundle:
                    out.add(d["pmcid"])
            except (ValueError, KeyError, TypeError):
                continue
    return out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--xml-dir", required=True)
    ap.add_argument("--plan", required=True)
    ap.add_argument("--model-dir", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--first", type=int, default=None, help="only the first N planned documents (seeded order)")
    ap.add_argument("--expect-bundle", default=None)
    a = ap.parse_args()
    import llama_cpp
    from llama_cpp import Llama, LlamaGrammar

    bundle = B.prompt_bundle()["bundle"]
    if a.expect_bundle and a.expect_bundle != bundle:
        raise SystemExit(f"prompt bundle {bundle} is not the expected {a.expect_bundle}")
    model_path = Path(a.model_dir) / B.MODEL["file"]
    if B.file_sha256(model_path) != B.MODEL["sha256"]:
        raise SystemExit("model sha256 differs from the pin")
    dec = B.DECODING
    llm = Llama(model_path=str(model_path), n_ctx=dec["n_ctx"], n_threads=dec["n_threads"], n_threads_batch=dec["n_threads"],
                n_batch=dec["n_batch"], n_ubatch=dec["n_batch"], seed=dec["seed"], verbose=False)
    runtime = {"llama_cpp_python": llama_cpp.__version__,
               "system_info": llama_cpp.llama_cpp.llama_print_system_info().decode().strip(),
               "affinity": sorted(os.sched_getaffinity(0)), "nice": os.nice(0)}
    prompts = B.load_prompts()
    docs = B.read_index(Path(a.xml_dir))
    plan = json.loads(Path(a.plan).read_text())["eligible"]
    if a.first is not None:
        plan = plan[: a.first]
    out = Path(a.out)
    skip = done(out, bundle)
    import collections

    for k, e in enumerate(plan):
        pm = e["pmcid"]
        if pm in skip:
            continue
        xml = (Path(a.xml_dir) / f"{pm}.xml").read_bytes()
        gold = B.gold_of(pm, xml, docs[pm], collections.Counter())
        if gold is None:
            raise SystemExit(f"{pm}: planned but has no gold now")
        text = B.silver_text(xml)
        asked = B.asked_items(gold["meta"]["item_answers"])
        shown, truncated, toks = fit(llm, prompts, text, asked)
        grammar = LlamaGrammar.from_json_schema(json.dumps(B.schema_for([B.key_of(n) for n, _, _ in asked])), verbose=False)
        cached = list(llm.input_ids[: llm.n_tokens])
        lcp = 0
        for x, y in zip(cached, toks[:-1]):
            if x != y:
                break
            lcp += 1
        t0 = time.time()
        t_first = None
        pieces, finish = [], None
        for ch in llm.create_completion(prompt=toks, max_tokens=dec["max_tokens"], temperature=dec["temperature"],
                                        top_k=dec["top_k"], top_p=dec["top_p"], min_p=dec["min_p"],
                                        repeat_penalty=dec["repeat_penalty"], seed=dec["seed"], grammar=grammar,
                                        stream=True):
            if t_first is None:
                t_first = time.time()
            c = ch["choices"][0]
            pieces.append(c.get("text") or "")
            finish = c.get("finish_reason") or finish
        t2 = time.time()
        line = {"pmcid": pm, "text_sha256": sha256_hex(text.encode("utf-8")), "asked": asked, "raw": "".join(pieces),
                "finish_reason": finish, "truncated": truncated, "shown_chars": len(shown), "prompt_tokens": len(toks),
                "prompt_tokens_sha256": sha256_hex(json.dumps(toks).encode()), "prompt_tokens_evaluated": len(toks) - lcp,
                "gen_tokens": max(0, llm.n_tokens - len(toks)), "prompt_s": round((t_first or t2) - t0, 3),
                "gen_s": round(t2 - (t_first or t2), 3), "wall_s": round(t2 - t0, 3), "model_sha256": B.MODEL["sha256"],
                "prompt_bundle_sha256": bundle, "runtime": runtime}
        with open(out, "a", encoding="utf-8") as fh:
            fh.write(json.dumps(line, ensure_ascii=False, sort_keys=True) + "\n")
            fh.flush()
            os.fsync(fh.fileno())
        print(f"{k} {pm} asked={len(asked)} tok={len(toks)} eval={len(toks) - lcp} gen={line['gen_tokens']} "
              f"wall={line['wall_s']}s trunc={truncated}", flush=True)


if __name__ == "__main__":
    main()

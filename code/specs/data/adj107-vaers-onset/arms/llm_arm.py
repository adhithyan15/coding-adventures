"""llm_arm.py -- arms B1 (Qwen3-8B) and B2 (Phi-4-mini): local open-weights models, CPU only.

This module only PRODUCES raw completions (the nondeterministic edge) and records them with
their timings.  ``score.py`` turns completions into answers deterministically.  Nothing here
talks to the network; the weights are local GGUF files pinned by sha256, and inference runs
in-process through ``llama-cpp-python``.

Prompt layout (ADJ106's segment rule)
-------------------------------------
::

    [chat: system open] [system.txt] [chat: system close, user open]   <- identical for every row
    [user.txt with the narrative]  [chat: user close, assistant open]

Chat-template control tokens are tokenized with ``special=True``; the instructions and the
narrative with ``special=False``, so a narrative that contains the text ``<|im_end|>`` cannot
inject a control token.  The system segment is the same for every row, so llama.cpp's KV cache
keeps it and each row evaluates only its own narrative.

Decoding: greedy (temperature 0, top_k 1, no repetition penalty) under the JSON-schema grammar
from ``score.schema()``, at most 160 new tokens, seed 107.  Qwen3 runs in its documented
non-thinking rendering (an empty think block opens the assistant turn).

Confidence recording (README 18.2, added after the single test run)
------------------------------------------------------------------
``run --steps`` also records, for every generated token, its length in bytes and its log
probability under the model's RAW next-token distribution (before the JSON grammar masks
it).  A logits processor sees each step's full logits, keeps them, and hands them back
unchanged, so greedy decoding picks exactly the token it would pick without the recorder::

    step i:  logits z (one per vocabulary entry)  ->  log p(t) = z[t] - logsumexp(z)
             the grammar then masks z and greedy takes the best allowed token t_i
    record:  [len(bytes(t_i)), log p(t_i)]

``score.llm_confidence`` turns these steps into one confidence per answer, with no model in
the loop.  The recorder needs no ``logits_all`` (which would score every prompt token and
cost seconds per row).

The freeze
----------
``python llm_arm.py freeze`` writes ``prompts/FROZEN.json``: the sha256 of each prompt file,
the schema, the chat wrappers and the decoding parameters, and one combined ``bundle``
digest.  ``run`` refuses to start unless the live bundle equals the committed one, so the
prompts cannot drift between the pilot, the dev run and the single test run.

Usage::

    python -I llm_arm.py freeze
    python -I llm_arm.py run --model qwen --which test-ext --steps ...
    python -I llm_arm.py run --model qwen --which pilot --reports R.jsonl --models-dir M --out OUT.jsonl
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
import time
from dataclasses import dataclass
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "builder"))

import paths  # noqa: E402
import score as S  # noqa: E402

PROMPT_DIR = os.path.join(HERE, "prompts")
PROMPT_FILES = ("system.txt", "user.txt")
FROZEN = os.path.join(PROMPT_DIR, "FROZEN.json")

SEED = 107
N_CTX = 4096                 # system ~350 tokens + at most 2,000 bytes of narrative + 160 out
N_THREADS = 3                # cores 1-3; core 0 runs arm A
N_BATCH = 512
MAX_TOKENS = 160


def sha256_hex(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256_file(path: str, chunk: int = 1 << 20) -> str:
    """sha256 of a file read in 1 MiB chunks (a GGUF is several GB)."""
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        while b := fh.read(chunk):
            h.update(b)
    return h.hexdigest()


def canon_json(o) -> str:
    return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


# ---------------------------------------------------------------------------------------
# Models: the same pinned files as ADJ105/ADJ106.
# ---------------------------------------------------------------------------------------
@dataclass(frozen=True)
class ModelSpec:
    tag: str
    family: str
    filename: str
    license: str
    sha256: str
    chat: str


MODELS = {
    "qwen": ModelSpec("qwen", "Qwen3-8B (Q4_K_M)", "Qwen3-8B-Q4_K_M.gguf", "Apache-2.0",
                      "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785", "qwen3_nothink"),
    "phi": ModelSpec("phi", "Phi-4-mini-instruct (Q4_K_M)", "Phi-4-mini-instruct-Q4_K_M.gguf", "MIT",
                     "88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a", "phi4"),
}

#: Chat wrappers, transcribed from each GGUF's ``tokenizer.chat_template`` (as ADJ106).
CHAT_FORMATS = {
    "phi4": {"sys_open": "<|system|>", "sys_close_user_open": "<|end|><|user|>",
             "user_close_asst_open": "<|end|><|assistant|>"},
    "qwen3_nothink": {"sys_open": "<|im_start|>system\n", "sys_close_user_open": "<|im_end|>\n<|im_start|>user\n",
                      "user_close_asst_open": "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"},
}


def decoding_params() -> dict:
    return {"seed": SEED, "n_ctx": N_CTX, "n_threads": N_THREADS, "n_batch": N_BATCH, "temperature": 0.0,
            "top_k": 1, "top_p": 1.0, "min_p": 0.0, "repeat_penalty": 1.0, "max_tokens": MAX_TOKENS,
            "max_narrative_bytes": S.MAX_BYTES}


# ---------------------------------------------------------------------------------------
# Prompts and the freeze.
# ---------------------------------------------------------------------------------------
def load_prompts(prompt_dir: str = PROMPT_DIR) -> dict[str, str]:
    out = {}
    for f in PROMPT_FILES:
        with open(os.path.join(prompt_dir, f), encoding="utf-8") as fh:
            out[f] = fh.read()
    return out


def prompt_shas(prompt_dir: str = PROMPT_DIR) -> dict[str, str]:
    """sha256 of every artefact that shapes a completion, and their combined ``bundle``."""
    shas = {f: sha256_file(os.path.join(prompt_dir, f)) for f in PROMPT_FILES}
    shas["schema.json"] = sha256_hex(canon_json(S.schema()).encode())
    shas["chat_formats.json"] = sha256_hex(canon_json(CHAT_FORMATS).encode())
    shas["decoding.json"] = sha256_hex(canon_json(decoding_params()).encode())
    shas["bundle"] = sha256_hex(canon_json(shas).encode())
    return shas


def frozen_bundle(path: str = FROZEN) -> str:
    with open(path, encoding="utf-8") as fh:
        b = json.load(fh)["shas"]["bundle"]
    if not (isinstance(b, str) and len(b) == 64 and all(c in "0123456789abcdef" for c in b)):
        raise ValueError(f"{path}: shas.bundle is not a sha256 hex digest")
    return b


def segments(prompts: dict, chat: str, narrative: str) -> list[tuple[str, bool]]:
    """The prompt as (text, is_control) segments.  ``str.replace`` substitutes the narrative
    exactly once and last, so braces inside a narrative are never expanded."""
    cf = CHAT_FORMATS[chat]
    user = prompts["user.txt"].replace("{report}", narrative, 1)
    return [(cf["sys_open"], True), (prompts["system.txt"], False), (cf["sys_close_user_open"], True),
            (user, False), (cf["user_close_asst_open"], True)]


def tokenize(llm, segs: list[tuple[str, bool]], bos: bool) -> list[int]:
    toks: list[int] = [llm.token_bos()] if bos else []
    for text, control in segs:
        if text:
            toks.extend(llm.tokenize(text.encode("utf-8"), add_bos=False, special=control))
    return toks


# ---------------------------------------------------------------------------------------
# The runtime.
# ---------------------------------------------------------------------------------------
class StepRecorder:
    """A llama.cpp logits processor that records, for each generation step, the raw log-prob
    of the token that step chose, and returns the logits untouched (so decoding is unchanged).

    Memory is O(1) in the number of steps. A step's logits (a float64 copy, one value per
    vocabulary entry: about 1.2 MB for Qwen3) are kept only until the NEXT call, whose
    ``input_ids`` ends with the token the previous step chose; that one value is recorded
    and the array dropped. The last step has no next call, so its logits stay until
    ``token_steps`` reads the final generated id. (The first version kept every step's
    full logits; on the 948-row run its memory grew by about 40 MB per row on top of a 10 GB
    baseline, and the 16 GB container ran out of memory every 20-60 rows, README 18.5.)

    Numbers are unchanged from that version: ``z[t] - logsumexp(z)`` in float64, for the same
    ``z`` and the same ``t``.
    """

    def __init__(self):
        self.chosen = []        # [(token, raw log-prob)] for every step whose token is known
        self._prev = None       # (logits, logsumexp) of the latest step, awaiting its token

    def __call__(self, input_ids, scores):
        import numpy as np

        z = np.array(scores, dtype=np.float64)
        if self._prev is not None:
            t = int(input_ids[-1])
            zp, lse = self._prev
            self.chosen.append((t, float(zp[t]) - lse))
        m = float(z.max())
        self._prev = (z, m + float(np.log(np.exp(z - m).sum())))
        return scores

    def token_steps(self, llm, ids) -> list[list]:
        """[[n_bytes, logprob], ...] for the generated ids, one per recorded step. Empty if the
        recorded tokens disagree with ``ids`` (then ``steps_ok`` is false: no confidence)."""
        vals = list(self.chosen)
        if self._prev is not None and len(ids) > len(vals):
            t = int(ids[len(vals)])
            zp, lse = self._prev
            vals.append((t, float(zp[t]) - lse))
        out = []
        for (t, lp), i in zip(vals, ids):
            if t != int(i):
                return []
            out.append([len(llm.detokenize([t])), lp])
        return out


class LocalModel:
    """One pinned GGUF in llama.cpp.  ``load`` refuses a file whose sha256 differs from the pin."""

    def __init__(self, spec: ModelSpec, model_dir: str):
        self.spec = spec
        self.path = os.path.join(model_dir, spec.filename)

    def load(self) -> LocalModel:
        from llama_cpp import Llama, LlamaGrammar

        if sha256_file(self.path) != self.spec.sha256:
            raise RuntimeError(f"sha256 mismatch for {self.spec.filename}")
        self.llm = Llama(model_path=self.path, n_ctx=N_CTX, n_threads=N_THREADS, n_threads_batch=N_THREADS,
                         n_batch=N_BATCH, seed=SEED, verbose=False)
        self.grammar = LlamaGrammar.from_json_schema(json.dumps(S.schema()), verbose=False)
        self.bos = bool(self.llm._model.add_bos_token())
        return self

    def run(self, toks: list[int], record: bool = False) -> dict:
        t0 = time.time()
        rec = StepRecorder() if record else None
        t_first = None
        pieces = []
        finish = None
        stream = self.llm.create_completion(prompt=toks, max_tokens=MAX_TOKENS, temperature=0.0, top_k=1,
                                            top_p=1.0, min_p=0.0, repeat_penalty=1.0, seed=SEED,
                                            grammar=self.grammar, stream=True,
                                            logits_processor=[rec] if rec else None)
        for ch in stream:
            if t_first is None:
                t_first = time.time()
            c = ch["choices"][0]
            pieces.append(c.get("text") or "")
            finish = c.get("finish_reason") or finish
        t2 = time.time()
        res = {"raw": "".join(pieces), "finish_reason": finish, "prompt_tokens": len(toks),
               "gen_tokens": max(0, self.llm.n_tokens - len(toks)),
               "prompt_s": round((t_first or t2) - t0, 3), "wall_s": round(t2 - t0, 3)}
        if rec is not None:
            ids = list(self.llm.input_ids[len(toks):self.llm.n_tokens])
            res["steps"] = rec.token_steps(self.llm, ids)
            # The record is usable only if the tokens' bytes add up to the completion.
            res["steps_ok"] = sum(n for n, _ in res["steps"]) == len(res["raw"].encode("utf-8"))
        return res


def read_reports(path: str) -> list[dict]:
    """reports.jsonl, split on "\\n" only (narratives contain U+2028 and U+0085)."""
    with open(path, encoding="utf-8") as fh:
        return [json.loads(x) for x in fh.read().split("\n") if x]


def cmd_freeze(_args) -> None:
    rec = {"note": "LLM-arm prompt artefacts, frozen before any model call (README 12.4). "
                   "llm_arm.py run refuses any other bundle.",
           "shas": prompt_shas()}
    with open(FROZEN, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(rec, indent=1, sort_keys=True) + "\n")
    print(rec["shas"]["bundle"])


def cmd_run(args) -> None:
    out = Path(args.out)
    paths.refuse_inside_repo(out.parent, "--out directory")
    live = prompt_shas()["bundle"]
    if live != frozen_bundle():
        raise SystemExit(f"prompt bundle {live} differs from prompts/FROZEN.json; refusing to run")
    recs = read_reports(args.reports)
    if args.which == "pilot":
        rows = S.pilot_sample(recs)
    elif args.which == "test-ext":
        rows = S.extended_sample(recs, "test")
    else:
        rows = S.dev_sample(recs, args.which)
    if args.limit:
        rows = rows[: args.limit]
    done = set()
    if out.exists():
        with open(out, encoding="utf-8") as fh:
            done = {json.loads(x)["id"] for x in fh.read().split("\n") if x}
    spec = MODELS[args.model]
    m = LocalModel(spec, args.models_dir).load()
    prompts = load_prompts()
    with paths.open_private(out, "--out", "a") as fh:
        for i, r in enumerate(rows):
            if r["id"] in done:
                continue
            shown, cut = S.truncate(r["text"])
            res = m.run(tokenize(m.llm, segments(prompts, spec.chat, shown), m.bos), record=args.steps)
            res.update(id=r["id"], model=spec.tag, which=args.which, bundle=live, truncated=cut)
            fh.write(json.dumps(res, sort_keys=True, ensure_ascii=False) + "\n")
            fh.flush()
            print(f"[{spec.tag}] {i + 1}/{len(rows)} {res['wall_s']}s prompt={res['prompt_tokens']} "
                  f"gen={res['gen_tokens']}", flush=True)


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("freeze")
    r = sub.add_parser("run")
    r.add_argument("--model", choices=sorted(MODELS), required=True)
    r.add_argument("--which", choices=("pilot", "dev", "test", "test-ext"), required=True)
    r.add_argument("--steps", action="store_true", help="record per-token raw log-probs (18.2)")
    r.add_argument("--reports", required=True)
    r.add_argument("--models-dir", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--limit", type=int, default=0)
    args = ap.parse_args(argv)
    {"freeze": cmd_freeze, "run": cmd_run}[args.cmd](args)


if __name__ == "__main__":
    main()

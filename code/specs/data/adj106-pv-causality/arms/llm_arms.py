"""llm_arms.py -- the phase-3 comparison arms: two local open-weights LLMs, each in two modes.

    mode A  "direct answerer"   report -> Naranjo category | abstain
    mode B  "extractor"         report -> ten Naranjo answers, each with a verbatim quote (JSON)
                                       -> QuoteJsonExtractor -> verifier gate -> rulebook

Nothing here talks to the network and nothing here calls a cloud model.  The weights are local
GGUF files (pinned by sha256, see ``MODELS``) and inference runs in-process through
``llama-cpp-python``.  This module only PRODUCES raw outputs (the nondeterministic edge, recorded);
``score_dev.py`` turns them into decisions deterministically, so every number in the results can
be recomputed from the recorded outputs without a model.

Prompt layout and the shared prefix
-----------------------------------
The prompt is a list of *segments*.  Chat-template control tokens are tokenized with
``special=True``; every other segment (instructions, drug and event names, the report) with
``special=False``, so a report that contains the text ``<|im_end|>`` cannot inject a control
token::

    [chat: system open] [system.txt] [chat: system close, user open]   <- identical for EVERY case
    [user_head.txt with drug, event, report]          <- identical for modes A and B of a case
    [task_a.txt | task_b.txt] [chat: user close, assistant open] [A only: {"category": "]

``system.txt`` carries the Naranjo table AND both modes' full instructions, so it is evaluated once
per model run and re-used from the KV cache for every later case; the task segments are one line
each.  Modes A and B of one model run back to back on one case, so the report is processed once per
model, not twice.  (This packing is README 11.9 scope cut (a), adopted after the first pilot.)

Mode A: option scoring, not free generation
-------------------------------------------
After the forced prefix ``{"category": "`` the model's total log-probability of each option
string (``definite``, ``probable``, ``possible``, ``doubtful``, ``abstain``) is computed token by
token.  The answer is the arg-max; its probability renormalised over the five options is the
confidence used for the risk-coverage curve.  This is deterministic, needs no grammar, and gives
every option's score rather than one sample.

Mode B: grammar-constrained greedy decoding
-------------------------------------------
``parse.schema_b()`` is compiled to a GBNF grammar (fixed keys in a fixed order, closed answer
lists, quotes capped at 300 characters), decoded greedily (temperature 0, top_k 1, no repetition
penalty).  The raw completion is recorded verbatim; ``parse.parse_b`` re-checks it strictly.

Context
-------
``N_CTX`` = 8192 tokens.  If the mode-B prompt plus its output budget would not fit, the report is
cut to the longest *head* that fits, at a whitespace boundary, and the marker
``[... report truncated ...]`` is appended; the record says so (``truncated: true``).  Both modes
see the same (possibly truncated) report.  Quotes are always verified against the FULL
presentation, of which the truncated text is a prefix.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import time
from dataclasses import dataclass

import parse as PA

HERE = os.path.dirname(os.path.abspath(__file__))
PROMPT_DIR = os.path.join(HERE, "prompts")
PROMPT_FILES = ("system.txt", "user_head.txt", "task_a.txt", "task_b.txt")
#: The prompt freeze (README 11.4): the bundle sha256 every runner and scorer enforces by default.
FROZEN_PROMPTS = os.path.join(PROMPT_DIR, "FROZEN.json")

SEED = 106
N_CTX = 8192
N_THREADS = 3                 # cores 1-3 (core 0 belongs to a training job); see run_arms.sh
N_BATCH = 2048              # README 11.9 scope cut (a): longer prompt-eval batch
MAX_TOKENS_B = 1200
TRUNC_MARK = "\n[... report truncated ...]"
CTX_MARGIN = 32


def sha256_hex(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256_file(path: str, chunk: int = 1 << 20) -> str:
    """sha256 of a file, read in 1 MiB chunks: a GGUF is several GB and must not be held in memory."""
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        while True:
            b = fh.read(chunk)
            if not b:
                return h.hexdigest()
            h.update(b)


# ---------------------------------------------------------------------------
# Models: the same pinned files as ADJ105 (code/specs/data/adj105-chest-pain-head-to-head/training/MODELS.md).
# ---------------------------------------------------------------------------
@dataclass(frozen=True)
class ModelSpec:
    tag: str
    family: str
    repo: str
    revision: str
    filename: str
    license: str
    sha256: str
    chat: str                  # key into CHAT_FORMATS


MODELS = {
    "qwen": ModelSpec("qwen", "Qwen3-8B (Q4_K_M)", "Qwen/Qwen3-8B-GGUF", "7c41481f57cb95916b40956ab2f0b139b296d974",
                      "Qwen3-8B-Q4_K_M.gguf", "Apache-2.0",
                      "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785", "qwen3_nothink"),
    "phi": ModelSpec("phi", "Phi-4-mini-instruct (Q4_K_M)", "unsloth/Phi-4-mini-instruct-GGUF",
                     "78eb92a46fc37e6b524df991ed9aca9bc6aa7b80", "Phi-4-mini-instruct-Q4_K_M.gguf", "MIT",
                     "88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a", "phi4"),
}

#: Chat wrappers, transcribed from each GGUF's ``tokenizer.chat_template``.  Qwen3 uses its
#: documented non-thinking rendering (``enable_thinking=False``: an empty think block opens the
#: assistant turn), so no reasoning tokens are generated.
CHAT_FORMATS = {
    "phi4": {"sys_open": "<|system|>", "sys_close_user_open": "<|end|><|user|>",
             "user_close_asst_open": "<|end|><|assistant|>"},
    "qwen3_nothink": {"sys_open": "<|im_start|>system\n", "sys_close_user_open": "<|im_end|>\n<|im_start|>user\n",
                      "user_close_asst_open": "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"},
}
A_PREFIX = '{"category": "'


def load_prompts(prompt_dir: str = PROMPT_DIR) -> dict[str, str]:
    out = {}
    for f in PROMPT_FILES:
        with open(os.path.join(prompt_dir, f), encoding="utf-8") as fh:
            out[f] = fh.read()
    return out


def prompt_shas(prompt_dir: str = PROMPT_DIR) -> dict[str, str]:
    """sha256 of every frozen prompt artefact, plus one combined digest (``bundle``)."""
    shas = {f: sha256_file(os.path.join(prompt_dir, f)) for f in PROMPT_FILES}
    shas["schema_b.json"] = sha256_hex(canon_json(PA.schema_b()).encode())
    shas["chat_formats.json"] = sha256_hex(canon_json(CHAT_FORMATS).encode())
    shas["a_prefix"] = sha256_hex(A_PREFIX.encode())
    shas["bundle"] = sha256_hex(canon_json(shas).encode())
    return shas


def frozen_bundle(path: str = FROZEN_PROMPTS) -> str:
    """The prompt bundle sha256 recorded in ``prompts/FROZEN.json``.

    This is the default for ``--expect-prompts`` in ``run_arms.py`` and ``score_dev.py``: the expected
    value comes from the committed freeze record, never from the live prompt files (recomputing it from
    the live files would compare the prompts with themselves)."""
    with open(path, encoding="utf-8") as fh:
        b = json.load(fh)["shas"]["bundle"]
    if not (isinstance(b, str) and len(b) == 64 and all(c in "0123456789abcdef" for c in b)):
        raise ValueError(f"{path}: shas.bundle is not a sha256 hex digest")
    return b


def canon_json(o) -> str:
    return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def fill(template: str, **kw: str) -> str:
    """Placeholder substitution with ``str.replace`` (the templates contain JSON braces, so
    ``str.format`` is not usable).  ``report`` is substituted LAST so text inside a report that
    looks like ``{drug}`` is never expanded."""
    out = template
    for k in ("drug", "event"):
        if k in kw:
            out = out.replace("{" + k + "}", kw[k])
    if "report" in kw:
        out = out.replace("{report}", kw["report"])
    return out


def segments(prompts: dict, chat: str, drug: str, event: str, report: str, mode: str) -> list[tuple[str, bool]]:
    """The prompt as (text, is_control) segments; see the module docstring."""
    cf = CHAT_FORMATS[chat]
    head = fill(prompts["user_head.txt"], drug=drug, event=event, report=report)
    task = fill(prompts["task_a.txt" if mode == "A" else "task_b.txt"], drug=drug, event=event)
    segs = [(cf["sys_open"], True), (prompts["system.txt"], False), (cf["sys_close_user_open"], True),
            (head, False), (task, False), (cf["user_close_asst_open"], True)]
    if mode == "A":
        segs.append((A_PREFIX, False))
    return segs


class Tokenizer:
    """Wraps ``llm.tokenize`` so tests can inject a fake."""

    def __init__(self, llm):
        self.llm = llm

    def __call__(self, segs: list[tuple[str, bool]], bos: bool) -> list[int]:
        toks: list[int] = []
        if bos:
            toks.append(self.llm.token_bos())
        for text, control in segs:
            if text:
                toks.extend(self.llm.tokenize(text.encode("utf-8"), add_bos=False, special=control))
        return toks


def fit_report(tokenize, prompts: dict, chat: str, drug: str, event: str, report: str, bos: bool,
               n_ctx: int = N_CTX, out_budget: int = MAX_TOKENS_B) -> tuple[str, bool, int]:
    """(report as shown, truncated?, prompt tokens for mode B).  The longest head of the report,
    cut at whitespace, such that the mode-B prompt + ``out_budget`` + margin fits ``n_ctx``."""
    limit = n_ctx - out_budget - CTX_MARGIN
    n = len(tokenize(segments(prompts, chat, drug, event, report, "B"), bos))
    if n <= limit:
        return report, False, n
    cuts = [i for i, ch in enumerate(report) if ch.isspace()] or [len(report) // 2]
    lo, hi, best = 0, len(cuts) - 1, None
    while lo <= hi:
        mid = (lo + hi) // 2
        cand = report[: cuts[mid]].rstrip() + TRUNC_MARK
        m = len(tokenize(segments(prompts, chat, drug, event, cand, "B"), bos))
        if m <= limit:
            best, lo = (cand, m), mid + 1
        else:
            hi = mid - 1
    if best is None:
        raise ValueError("prompt does not fit even with an empty report")
    return best[0], True, best[1]


# ---------------------------------------------------------------------------
# The runtime.
# ---------------------------------------------------------------------------
def runtime_versions() -> dict:
    import llama_cpp

    return {"llama_cpp_python": llama_cpp.__version__,
            "llama_cpp_python_sdist_sha256": "34ed0f9bd9431af045bb63d9324ae620ad0536653740e9bb163a2e1fcb973be6",
            "llama_cpp_system_info": llama_cpp.llama_cpp.llama_print_system_info().decode().strip()}


def decoding_params() -> dict:
    return {"seed": SEED, "n_ctx": N_CTX, "n_threads": N_THREADS, "n_threads_batch": N_THREADS, "n_batch": N_BATCH,
            "A": {"method": "option log-probability after forced prefix", "prefix": A_PREFIX,
                  "options": list(PA.A_OPTIONS), "tie_break": "earlier option"},
            "B": {"method": "greedy, json-schema grammar", "temperature": 0.0, "top_k": 1, "top_p": 1.0,
                  "min_p": 0.0, "repeat_penalty": 1.0, "max_tokens": MAX_TOKENS_B,
                  "max_quote_chars": PA.MAX_QUOTE_CHARS},
            "context": {"rule": "head truncation at whitespace to fit mode-B prompt + max_tokens + margin",
                        "margin": CTX_MARGIN, "marker": TRUNC_MARK}}


class LocalModel:
    """One pinned GGUF in llama.cpp.  ``load`` refuses a file whose sha256 differs from the pin."""

    def __init__(self, spec: ModelSpec, model_dir: str):
        self.spec = spec
        self.path = os.path.join(model_dir, spec.filename)
        self.llm = None
        self.grammar = None

    def load(self, verify_sha: bool = True) -> LocalModel:
        from llama_cpp import Llama, LlamaGrammar

        if verify_sha and sha256_file(self.path) != self.spec.sha256:
            raise RuntimeError(f"sha256 mismatch for {self.spec.filename}")
        self.llm = Llama(model_path=self.path, n_ctx=N_CTX, n_threads=N_THREADS, n_threads_batch=N_THREADS,
                         n_batch=N_BATCH, n_ubatch=N_BATCH, seed=SEED, verbose=False)
        self.grammar = LlamaGrammar.from_json_schema(json.dumps(PA.schema_b()), verbose=False)
        self.tok = Tokenizer(self.llm)
        self.bos = bool(self.llm._model.add_bos_token())
        return self

    # -- KV prefix reuse -------------------------------------------------------
    def _eval_prompt(self, toks: list[int]) -> int:
        """Evaluate ``toks``, re-using the longest common prefix already in the KV cache.  At least
        the last token is always (re)evaluated so its logits are fresh.  Returns tokens evaluated."""
        llm = self.llm
        cached = list(llm.input_ids[: llm.n_tokens])
        lcp = 0
        for a, b in zip(cached, toks[:-1]):
            if a != b:
                break
            lcp += 1
        llm.n_tokens = lcp
        llm.eval(toks[lcp:])
        return len(toks) - lcp

    def _last_logprobs(self):
        import numpy as np

        z = np.ctypeslib.as_array(self.llm._ctx.get_logits(), shape=(self.llm.n_vocab(),)).astype(np.float64)
        z = z - z.max()
        return z - math.log(float(np.exp(z).sum()))

    def run_a(self, toks: list[int]) -> dict:
        t0 = time.time()
        n_eval = self._eval_prompt(toks)
        t1 = time.time()
        base = len(toks)
        lp0 = self._last_logprobs()
        out = {}
        for opt in PA.A_OPTIONS:
            ot = self.llm.tokenize(opt.encode(), add_bos=False, special=False)
            total = float(lp0[ot[0]])
            self.llm.n_tokens = base
            for i in range(1, len(ot)):
                self.llm.eval([ot[i - 1]])
                total += float(self._last_logprobs()[ot[i]])
            out[opt] = total
        self.llm.n_tokens = base                 # KV state == the prompt again
        t2 = time.time()
        return {"option_logprobs": out, "prompt_tokens": base, "prompt_tokens_evaluated": n_eval,
                "gen_tokens": 0, "prompt_s": round(t1 - t0, 3), "score_s": round(t2 - t1, 3),
                "wall_s": round(t2 - t0, 3)}

    def run_b(self, toks: list[int]) -> dict:
        llm = self.llm
        cached = list(llm.input_ids[: llm.n_tokens])
        lcp = 0
        for a, b in zip(cached, toks[:-1]):
            if a != b:
                break
            lcp += 1
        t0 = time.time()
        t_first = None
        pieces = []
        stream = llm.create_completion(prompt=toks, max_tokens=MAX_TOKENS_B, temperature=0.0, top_k=1, top_p=1.0,
                                       min_p=0.0, repeat_penalty=1.0, seed=SEED, grammar=self.grammar, stream=True)
        n_chunks = 0
        finish = None
        for ch in stream:
            if t_first is None:
                t_first = time.time()
            c = ch["choices"][0]
            pieces.append(c.get("text") or "")
            n_chunks += 1
            finish = c.get("finish_reason") or finish
        t2 = time.time()
        gen = max(0, llm.n_tokens - len(toks))
        return {"raw": "".join(pieces), "finish_reason": finish, "prompt_tokens": len(toks),
                "prompt_tokens_evaluated": len(toks) - lcp, "gen_tokens": gen,
                "prompt_s": round((t_first or t2) - t0, 3), "gen_s": round(t2 - (t_first or t2), 3),
                "wall_s": round(t2 - t0, 3)}

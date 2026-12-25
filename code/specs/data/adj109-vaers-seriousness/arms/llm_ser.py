"""llm_ser.py -- arms B-direct and B-facts: local open-weights LLMs on CPU (README 7, 15.5).

This module only PRODUCES raw completions (the nondeterministic edge) and records them with
their timings. ``score_llm.py`` turns completions into decisions deterministically. Nothing
here talks to the network: the weights are local GGUF files pinned by sha256 (the same
files as ADJ105-ADJ107), and inference runs in-process through ``llama-cpp-python``.

Two variants, one prompt bundle each (``prompts/direct``, ``prompts/facts``):

    direct   the model decides seriousness and quotes each criterion
    facts    the model lists outcome mentions as closed-vocabulary facts; our rulebook decides

Prompt layout (ADJ106's segment rule)::

    [chat: system open] [system.txt] [chat: system close, user open]   <- identical every row
    [user.txt with the narrative]  [chat: user close, assistant open]

Chat-template control tokens are tokenized with ``special=True``; the instructions and the
narrative with ``special=False``, so a narrative containing ``<|im_end|>`` cannot inject a
control token. The narrative is the same 2,000-byte cut every arm reads.

Decoding: greedy (temperature 0, top_k 1, no repetition penalty) under the variant's
JSON-schema grammar, seed 109, at most 240 (direct) or 480 (facts) new tokens. Qwen3 runs
in its documented non-thinking rendering.

The freeze: ``freeze --variant V`` writes ``prompts/V/FROZEN.json`` (sha256 of each prompt
file, the schema, the chat wrappers and the decoding parameters, and one ``bundle``
digest). ``run`` refuses to start unless the live bundle equals the committed one.

Usage::

    python -I arms/llm_ser.py freeze --variant direct
    python -I arms/llm_ser.py run --model qwen --variant facts --reports R.jsonl --models-dir M --out OUT.jsonl
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import stat
import sys
import time
from dataclasses import dataclass
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, "builder"))

import paths  # noqa: E402
import score_llm as S  # noqa: E402

import evaluate as E  # noqa: E402

PROMPT_ROOT = os.path.join(HERE, "prompts")
PROMPT_FILES = ("system.txt", "user.txt")
VARIANTS = ("direct", "facts")
SEED = 109
N_CTX = 4096                 # system ~450 tokens + at most 2,000 bytes of narrative + output
N_THREADS = 3                # cores 1-3; core 0 runs our arms
N_BATCH = 512
MAX_TOKENS = {"direct": 240, "facts": 480}


def sha256_hex(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def file_identity(st: os.stat_result) -> tuple[int, ...]:
    """Device, inode, size, mtime and ctime. ctime cannot be set back by an unprivileged
    user, so an in-place write that restores size and mtime still shows up."""
    return (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)


def sha256_fd_checked(path: str, chunk: int = 1 << 20) -> tuple[str, tuple[int, ...]]:
    """(sha256, identity) of a regular file opened once with O_NOFOLLOW. The identity is taken
    after hashing, so a write during the hash shows up as a changed mtime at the later check."""
    # O_NONBLOCK: a FIFO at the path is refused by the S_ISREG check instead of hanging the open.
    fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | getattr(os, "O_NOFOLLOW", 0))
    try:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise RuntimeError(f"{path}: not a regular file")
        os.set_blocking(fd, True)
        h = hashlib.sha256()
        while b := os.read(fd, chunk):
            h.update(b)
        return h.hexdigest(), file_identity(os.fstat(fd))
    finally:
        os.close(fd)


def canon_json(o) -> str:
    return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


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


def decoding_params(variant: str) -> dict:
    return {"seed": SEED, "n_ctx": N_CTX, "n_threads": N_THREADS, "n_batch": N_BATCH, "temperature": 0.0,
            "top_k": 1, "top_p": 1.0, "min_p": 0.0, "repeat_penalty": 1.0, "max_tokens": MAX_TOKENS[variant],
            "max_narrative_bytes": S.X.MAX_BYTES}


def prompt_dir(variant: str) -> str:
    if variant not in VARIANTS:
        raise ValueError(f"unknown variant {variant!r}")
    return os.path.join(PROMPT_ROOT, variant)


def read_prompt_bytes(variant: str) -> dict[str, bytes]:
    """The prompt files' bytes, read once. ``cmd_run`` hashes and uses these same bytes, so a
    file edited while the model loads cannot run under the frozen bundle's name."""
    out = {}
    for f in PROMPT_FILES:
        with open(os.path.join(prompt_dir(variant), f), "rb") as fh:
            out[f] = fh.read()
    return out


def load_prompts(variant: str, raw: dict[str, bytes] | None = None) -> dict[str, str]:
    raw = read_prompt_bytes(variant) if raw is None else raw
    return {f: b.decode("utf-8") for f, b in raw.items()}


def prompt_shas(variant: str, raw: dict[str, bytes] | None = None) -> dict[str, str]:
    """sha256 of every artefact that shapes a completion, and their combined ``bundle``."""
    raw = read_prompt_bytes(variant) if raw is None else raw
    shas = {f: sha256_hex(raw[f]) for f in PROMPT_FILES}
    shas["schema.json"] = sha256_hex(canon_json(S.schema(variant)).encode())
    shas["chat_formats.json"] = sha256_hex(canon_json(CHAT_FORMATS).encode())
    shas["decoding.json"] = sha256_hex(canon_json(decoding_params(variant)).encode())
    shas["bundle"] = sha256_hex(canon_json(shas).encode())
    return shas


def frozen_bundle(variant: str) -> str:
    with open(os.path.join(prompt_dir(variant), "FROZEN.json"), encoding="utf-8") as fh:
        b = json.load(fh)["shas"]["bundle"]
    if not (isinstance(b, str) and len(b) == 64 and all(c in "0123456789abcdef" for c in b)):
        raise ValueError("FROZEN.json: shas.bundle is not a sha256 hex digest")
    return b


def segments(prompts: dict, chat: str, narrative: str) -> list[tuple[str, bool]]:
    """The prompt as (text, is_control) segments. ``str.replace`` substitutes the narrative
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


class LocalModel:
    """One pinned GGUF in llama.cpp. ``load`` refuses a file whose sha256 differs from the pin."""

    def __init__(self, spec: ModelSpec, model_dir: str, variant: str):
        self.spec = spec
        self.variant = variant
        self.path = os.path.join(model_dir, spec.filename)

    def load(self) -> LocalModel:
        from llama_cpp import Llama, LlamaGrammar

        # Hash through one O_NOFOLLOW descriptor, then check after loading that the path still
        # names that same file, unchanged (device, inode, size, mtime): a GGUF swapped, edited
        # or relinked between the hash and llama.cpp's own open is refused, not run unverified.
        # llama.cpp maps the file, so weights are read from it for the whole run: ``check``
        # repeats the identity test after every completion, before that record is written.
        sha, self.identity = sha256_fd_checked(self.path)
        if sha != self.spec.sha256:
            raise RuntimeError(f"sha256 mismatch for {self.spec.filename}")
        self.llm = Llama(model_path=self.path, n_ctx=N_CTX, n_threads=N_THREADS, n_threads_batch=N_THREADS,
                         n_batch=N_BATCH, seed=SEED, verbose=False)
        self.check()
        self.grammar = LlamaGrammar.from_json_schema(json.dumps(S.schema(self.variant)), verbose=False)
        self.bos = bool(self.llm._model.add_bos_token())
        return self

    def check(self) -> None:
        if file_identity(os.stat(self.path, follow_symlinks=False)) != self.identity:
            raise RuntimeError(f"{self.spec.filename} changed after it was hashed; refusing to continue")

    def run(self, toks: list[int]) -> dict:
        t0 = time.time()
        t_first = None
        pieces = []
        finish = None
        stream = self.llm.create_completion(prompt=toks, max_tokens=MAX_TOKENS[self.variant], temperature=0.0,
                                            top_k=1, top_p=1.0, min_p=0.0, repeat_penalty=1.0, seed=SEED,
                                            grammar=self.grammar, stream=True)
        for ch in stream:
            if t_first is None:
                t_first = time.time()
            c = ch["choices"][0]
            pieces.append(c.get("text") or "")
            finish = c.get("finish_reason") or finish
        t2 = time.time()
        return {"raw": "".join(pieces), "finish_reason": finish, "prompt_tokens": len(toks),
                "gen_tokens": max(0, self.llm.n_tokens - len(toks)),
                "prompt_s": round((t_first or t2) - t0, 3), "wall_s": round(t2 - t0, 3)}


def run_rows(rows: list[dict]) -> list[dict]:
    """The LLM sample (README 15.5): the seeded 400 dev reports plus every answerable one."""
    dev = [r for r in rows if r["split"] == "dev"]
    a0 = {r["id"]: E.arm_a0(r) for r in dev}
    return S.sample(dev, set(E.answerable(dev, a0)))


def cmd_freeze(a) -> None:
    rec = {"note": "ADJ109 LLM-arm prompt artefacts, frozen before any model call (README 15.5). "
                   "llm_ser.py run refuses any other bundle.",
           "shas": prompt_shas(a.variant)}
    with open(os.path.join(prompt_dir(a.variant), "FROZEN.json"), "w", encoding="utf-8") as fh:
        fh.write(json.dumps(rec, indent=1, sort_keys=True) + "\n")
    print(rec["shas"]["bundle"])


def cmd_run(a, model_cls=LocalModel) -> None:
    out = Path(a.out)
    paths.refuse_inside_repo(out.parent, "--out directory")
    raw = read_prompt_bytes(a.variant)
    live = prompt_shas(a.variant, raw)["bundle"]
    if live != frozen_bundle(a.variant):
        raise SystemExit(f"prompt bundle {live} differs from prompts/{a.variant}/FROZEN.json; refusing to run")
    prompts = load_prompts(a.variant, raw)
    rows = run_rows(E.read_reports(a.reports))
    if a.limit:
        rows = rows[: a.limit]
    spec = MODELS[a.model]
    with paths.open_private(out, "--out", "a+") as fh:
        fh.seek(0)
        done = resumed_ids(fh, spec.tag, a.variant, live)
        m = model_cls(spec, a.models_dir, a.variant).load()
        for i, r in enumerate(rows):
            if r["id"] in done:
                continue
            res = m.run(tokenize(m.llm, segments(prompts, spec.chat, S.X.shown(r["text"])), m.bos))
            m.check()
            res.update(id=r["id"], model=spec.tag, variant=a.variant, bundle=live)
            fh.write(json.dumps(res, sort_keys=True, ensure_ascii=False) + "\n")
            fh.flush()
            print(f"[{spec.tag}/{a.variant}] {i + 1}/{len(rows)} {res['wall_s']}s prompt={res['prompt_tokens']} "
                  f"gen={res['gen_tokens']}", flush=True)


def resumed_ids(fh, tag: str, variant: str, bundle: str) -> set[str]:
    """Ids already completed in a resumed ``--out``. Every record must come from this model,
    variant and frozen bundle: a file started under other prompts is refused, never mixed."""
    done = set()
    try:
        for n, line in enumerate(fh, 1):
            if not line.strip():
                continue
            try:
                rec = json.loads(line)
                ok = (rec["model"], rec["variant"], rec["bundle"]) == (tag, variant, bundle)
                rid = rec["id"]
                if not isinstance(rid, str):
                    raise TypeError("id")
            except (ValueError, KeyError, TypeError, RecursionError):
                raise SystemExit(f"--out line {n}: not a completion record; refusing to resume") from None
            if not ok:
                raise SystemExit(f"--out line {n}: another model, variant or prompt bundle; refusing to resume")
            done.add(rid)
    except UnicodeDecodeError:
        raise SystemExit("--out is not UTF-8 text; refusing to resume") from None
    return done


def main(argv=None, model_cls=LocalModel) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    f = sub.add_parser("freeze")
    f.add_argument("--variant", choices=VARIANTS, required=True)
    r = sub.add_parser("run")
    r.add_argument("--model", choices=sorted(MODELS), required=True)
    r.add_argument("--variant", choices=VARIANTS, required=True)
    r.add_argument("--reports", required=True)
    r.add_argument("--models-dir", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--limit", type=int, default=0)
    a = ap.parse_args(argv)
    if a.cmd == "freeze":
        cmd_freeze(a)
    else:
        cmd_run(a, model_cls)


if __name__ == "__main__":
    main()

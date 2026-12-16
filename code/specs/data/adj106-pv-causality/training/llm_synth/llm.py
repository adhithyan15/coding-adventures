"""llm.py -- the local, open-weights renderer for the ``llm_synth`` tier (wired up, NOT run).

THE RULE (repo owner, 2026-12-16): every natural-language sentence or phrase in a training set must come
from (a) licensed real text, (b) an open-weights model whose licence permits training on its outputs, or
(c) the repo owner.  So the only renderers allowed here are the two ADJ105 teachers:

* **Qwen3-8B** (``Qwen/Qwen3-8B-GGUF``, Apache-2.0), and
* **Phi-4-mini-instruct** (``unsloth/Phi-4-mini-instruct-GGUF``, a conversion of Microsoft's MIT release),

run in-process with ``llama-cpp-python`` on the CPU, exactly as ADJ105's ``llm.py`` / ``label_real.py``
(revisions and sha256 values copied from ADJ105's ``MODELS.md``, where they were checked against the
Hugging Face LFS object ids).  No cloud model, and in particular no Claude model, may be named in
``provenance.renderer_model``: ``ls_checks.record_problems`` rejects any other string.

The renderer is used **only to fill gaps where the mined phrase banks are thin** (``DATASET.md``
lists the thin (predicate, value) pairs): a spec that asks for a thin value is rendered by the local
model, which sees the facts in plain words (``prompt.md``), writes prose, and returns a verbatim quote
per fact.  ``ingest.py`` accepts a case only after byte-level and independent checks; the model never
decides a label.

Nothing here runs a model at import time, and ``llama_cpp`` is imported lazily, so the module (and the
ingest and verify paths that read ``ALLOWED_RENDERERS``) work without it installed.

    export ADJ106_MODELS=/path/to/dir/with/the/two/gguf/files
    nice -n 19 python3 llm_synth/render_local.py --teacher A --batch batches/batch_00.jsonl --out out_00.jsonl

Determinism: temperature 0, ``top_k`` 1, fixed seed, 2 threads.  Greedy CPU decoding is reproducible for a
fixed binary and thread count but not bit-identical across machines; the *labels* never depend on it
(they come from the sampled facts and are re-verified from the text), only the prose does.
"""

from __future__ import annotations

import hashlib
import os
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
N_THREADS = 2
N_CTX = 4096
SEED = 106


@dataclass(frozen=True)
class Teacher:
    tag: str
    family: str
    repo: str
    revision: str
    filename: str
    licence: str
    sha256: str
    chat_suffix: str = ""  # appended to the user turn (Qwen3's "no thinking" switch)

    @property
    def renderer_id(self) -> str:
        """The exact string ``provenance.renderer_model`` must hold."""
        return f"{self.repo}@{self.revision}:{self.filename}"


TEACHERS = {
    "A": Teacher("A", "Qwen3", "Qwen/Qwen3-8B-GGUF", "7c41481f57cb95916b40956ab2f0b139b296d974", "Qwen3-8B-Q4_K_M.gguf",
                 "Apache-2.0", "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785", " /no_think"),
    "B": Teacher("B", "Phi-4-mini", "unsloth/Phi-4-mini-instruct-GGUF", "78eb92a46fc37e6b524df991ed9aca9bc6aa7b80",
                 "Phi-4-mini-instruct-Q4_K_M.gguf", "MIT", "88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a"),
}
ALLOWED_RENDERERS = frozenset(t.renderer_id for t in TEACHERS.values())


def sha256_file(path: str | Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def model_path(t: Teacher) -> str:
    d = os.environ.get("ADJ106_MODELS")
    if not d:
        raise RuntimeError("set ADJ106_MODELS to the directory holding the GGUF files (see DATASET.md, llm_synth section)")
    return os.path.join(d, t.filename)


class Renderer:
    """One loaded teacher.  ``render(system, user)`` returns the raw completion text."""

    def __init__(self, teacher: Teacher, verify_sha: bool = True):
        self.teacher = teacher
        self.verify_sha = verify_sha
        self.llm = None

    def load(self) -> Renderer:
        from llama_cpp import Llama  # noqa: PLC0415  (lazy: only the render step needs it)

        path = model_path(self.teacher)
        if self.verify_sha and sha256_file(path) != self.teacher.sha256:
            raise RuntimeError(f"sha256 mismatch for {self.teacher.filename}")
        self.llm = Llama(model_path=path, n_ctx=N_CTX, n_threads=N_THREADS, n_threads_batch=N_THREADS, seed=SEED, verbose=False)
        return self

    def decoding(self, max_tokens: int) -> dict:
        return {"temperature": 0.0, "top_k": 1, "seed": SEED, "max_tokens": max_tokens, "n_threads": N_THREADS, "n_ctx": N_CTX}

    def render(self, system: str, user: str, max_tokens: int = 700) -> str:
        if self.llm is None:
            raise RuntimeError("call .load() first")
        out = self.llm.create_chat_completion(
            messages=[{"role": "system", "content": system}, {"role": "user", "content": user + self.teacher.chat_suffix}],
            temperature=0.0, top_k=1, seed=SEED, max_tokens=max_tokens)
        return out["choices"][0]["message"]["content"]

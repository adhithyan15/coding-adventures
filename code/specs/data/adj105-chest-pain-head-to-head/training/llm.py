"""llm.py -- the two local teachers, driven through llama.cpp on the CPU.

Both teachers are open-weights models under permissive licences (Apache-2.0 /
MIT, see MODELS.md).  Nothing here talks to the network: the weights are local
GGUF files and inference runs in-process via ``llama-cpp-python``.

Determinism contract
--------------------
* temperature 0 (greedy), a fixed seed, ``n_threads`` fixed at 2;
* extraction is *grammar constrained*: the JSON schema in ``schema.json`` is
  compiled to a GBNF grammar, so the output is syntactically valid and every
  predicate is inside the closed vocabulary by construction;
* every call returns a provenance block: model file sha256, prompt-template
  sha256, decoding parameters, llama.cpp / llama-cpp-python version.

Honest caveat: greedy decoding on CPU is reproducible for a fixed binary,
thread count and prompt-cache state, but it is not bit-identical across
machines or thread counts (floating-point reduction order).  The *labels* are
reproducible in the sense that matters here -- every kept quote is re-verified
against the source bytes by ``common.py`` and can be re-checked without a
model -- not in the sense of a model replay being byte-exact everywhere.

Prompt layout: the long, fixed instructions come FIRST and the report LAST, so
llama.cpp reuses the already-evaluated KV prefix between calls.  At about 15
tokens/s prompt processing for the 8B model that matters.
"""

from __future__ import annotations

import json
import os
import re
import time
from dataclasses import dataclass, field

from common import HERE, SCHEMA, sha256_file, sha256_hex


def model_dir() -> str:
    """Directory holding the pinned GGUF files; must be given via ADJ105_MODELS."""
    d = os.environ.get("ADJ105_MODELS")
    if not d:
        raise RuntimeError("set ADJ105_MODELS to the directory holding the GGUF files in MODELS.md")
    return d


N_THREADS = 2  # hard cap set by the coordinator (a second experiment shares the CPU)
SEED = 105
N_CTX = 4096
SCHEMA_SHA256 = sha256_file(HERE / "schema.json")

# ---------------------------------------------------------------------------
# The extraction prompt.  Its sha256 is recorded with every label.
# ---------------------------------------------------------------------------
_VOCAB = "\n".join(f"- {p['id']}: {p['gloss']}" for p in SCHEMA["predicates"])

EXTRACT_SYSTEM = f"""You extract structured facts from an emergency-department chest-pain report. \
You do not diagnose and you do not summarise. Each fact is copied from the text.

Output JSON: {{"facts": [{{"p": predicate, "n": polarity, "q": quote}}, ...]}}

p must be one of these predicates, or "unmapped":
{_VOCAB}
- unmapped: a clinically relevant statement that fits none of the predicates above (for example chest-wall tenderness, other history, medications, a test result that is pending)

n is the polarity:
- "present": the text says it is true of this patient
- "negated": the text explicitly denies it (the quote must include the denial, e.g. "denies diaphoresis")
- "pending": the item is not yet known, e.g. "troponin pending" (only with p = "unmapped")

q is an EXACT verbatim substring of the text (same characters, same case), as short as possible \
while keeping its meaning, including any negation words. Never paraphrase the quote.

Rules:
- If two statements contradict each other, extract BOTH, each with its own quote. Do not pick one.
- Only extract what the text states. Do not infer facts that are not written.
- Use "unmapped" rather than forcing a statement into a predicate that does not fit.
- Use denied(ecg_acute_st_changes) with n "present" for "no acute ST changes on ECG".
- If nothing is extractable, return {{"facts": []}}.

Example text: "58yo man with exertional pressure-like chest pain, no diaphoresis. Troponin pending. ECG without acute ST changes. Tender over the left costochondral joints."
Example output: {{"facts": [{{"p": "demographic(age_over_55)", "n": "present", "q": "58yo"}}, \
{{"p": "precipitator(exertional)", "n": "present", "q": "exertional"}}, \
{{"p": "symptom_quality(pressure_like)", "n": "present", "q": "pressure-like chest pain"}}, \
{{"p": "associated_symptom(diaphoresis)", "n": "negated", "q": "no diaphoresis"}}, \
{{"p": "unmapped", "n": "pending", "q": "Troponin pending"}}, \
{{"p": "denied(ecg_acute_st_changes)", "n": "present", "q": "ECG without acute ST changes"}}, \
{{"p": "unmapped", "n": "present", "q": "Tender over the left costochondral joints"}}]}}"""

EXTRACT_USER = "Text:\n\"\"\"\n{text}\n\"\"\"\nJSON:"
PROMPT_TEMPLATE_ID = "adj105-extract-v1"
PROMPT_SHA256 = sha256_hex((EXTRACT_SYSTEM + "\n\x00\n" + EXTRACT_USER).encode())

PARAPHRASE_SYSTEM = """You write short emergency-department chest-pain notes. You are given a numbered \
list of facts, each with its meaning and the wording of an existing note. Write ONE note of \
complete sentences (or the layout the style asks for) that states every fact and nothing else \
clinical. Express each fact in YOUR OWN words -- do not copy the existing wording unless it is a \
number, a drug, or a lead name. Wrap the words that carry fact k as [[k|words]]; the words inside \
must include any negation (for example [[2|denies any sweating]]).
Rules:
- every fact number appears exactly once, and nothing else is wrapped;
- do not add any clinical fact that is not listed (no extra symptoms, history, tests, times, doses);
- do not drop, soften, strengthen or reverse a fact; a DENIED fact must stay denied; a NOT YET KNOWN \
fact must stay pending;
- if two facts contradict (for example a triage note vs a physician note), keep BOTH and attribute \
each to its source;
- keep numbers exactly as given;
- output only the note, no preamble, no numbered list.

Example facts:
0. [present] patient age is stated and is over 55. Existing wording: "71 yo"
1. [DENIED] sweating / diaphoresis with the pain. Existing wording: "No sweating"
2. [present] chest pain described as pressure, tightness, squeezing or heaviness. Existing wording: "chest pressure"
3. [NOT YET KNOWN] other clinical statement. Existing wording: "Troponin pending"
Example note (style: resident's note):
[[0|71-year-old]] gentleman seen with [[2|a heavy squeezing feeling in the chest]]. [[1|He did not report any sweating]]. [[3|The first troponin has not come back yet]]."""

JUDGE_SYSTEM = """You check a short emergency-department note against one statement. Answer "yes" \
only if the note clearly says what the statement says, with the same polarity (a statement that \
something is absent or denied is only true if the note explicitly denies it). Otherwise answer "no". \
Answer with exactly one word: yes or no."""
JUDGE_USER = "Note:\n\"\"\"\n{text}\n\"\"\"\nStatement: {statement}\nAnswer (yes or no):"
JUDGE_PROMPT_SHA256 = sha256_hex((JUDGE_SYSTEM + "\n\x00\n" + JUDGE_USER).encode())

PARAPHRASE_USER = "Style: {style}\nFacts:\n{facts}\nNote:"

_FACT_OBJ = re.compile(r'\{\s*"p"\s*:\s*"([^"]*)"\s*,\s*"n"\s*:\s*"([^"]*)"\s*,\s*"q"\s*:\s*"((?:[^"\\]|\\.)*)"\s*\}')


def _objects(raw: str) -> list[tuple[str, str, str]]:
    out = []
    for m in _FACT_OBJ.finditer(raw):
        try:
            out.append((m.group(1), m.group(2), json.loads('"' + m.group(3) + '"')))
        except json.JSONDecodeError:
            continue
    return out


def _has_repeat(raw: str) -> bool:
    """True once any complete fact object has appeared twice."""
    if not raw.rstrip().endswith("}"):
        return False
    objs = _objects(raw)
    return len(objs) != len(set(objs))


def salvage_facts(raw: str) -> list[dict]:
    """Complete, de-duplicated fact objects from a (possibly truncated) output."""
    seen, out = set(), []
    for p, n, q in _objects(raw):
        if (p, n, q) not in seen:
            seen.add((p, n, q))
            out.append({"p": p, "n": n, "q": q})
    return out


# ---------------------------------------------------------------------------
# Teacher registry.  sha256 values were verified against the Hugging Face LFS oid.
# ---------------------------------------------------------------------------
@dataclass
class TeacherSpec:
    tag: str
    family: str
    repo: str
    revision: str
    filename: str
    license: str
    sha256: str
    chat_suffix: str = ""  # appended to the user turn (Qwen3 "no thinking" switch)

    @property
    def path(self) -> str:
        return os.path.join(model_dir(), self.filename)


TEACHERS = {
    "A": TeacherSpec(
        "A", "Qwen3", "Qwen/Qwen3-8B-GGUF", "7c41481f57cb95916b40956ab2f0b139b296d974",
        "Qwen3-8B-Q4_K_M.gguf", "Apache-2.0",
        "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785", " /no_think",
    ),
    "B": TeacherSpec(
        "B", "Phi-4-mini", "unsloth/Phi-4-mini-instruct-GGUF", "78eb92a46fc37e6b524df991ed9aca9bc6aa7b80",
        "Phi-4-mini-instruct-Q4_K_M.gguf", "MIT",
        "88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a",
    ),
}


def runtime_versions() -> dict:
    import llama_cpp

    return {
        "llama_cpp_python": llama_cpp.__version__,
        "llama_cpp_python_sdist_sha256": "34ed0f9bd9431af045bb63d9324ae620ad0536653740e9bb163a2e1fcb973be6",
        "llama_cpp_system_info": llama_cpp.llama_cpp.llama_print_system_info().decode().strip(),
    }


@dataclass
class Teacher:
    spec: TeacherSpec
    llm: object = None
    _yn: object = None
    stats: dict = field(default_factory=lambda: {"calls": 0, "prompt_tokens": 0, "gen_tokens": 0,
                                                  "prompt_s": 0.0, "gen_s": 0.0, "wall_s": 0.0})

    def load(self, verify_sha: bool = True) -> Teacher:
        from llama_cpp import Llama

        if verify_sha and sha256_file(self.spec.path) != self.spec.sha256:
            raise RuntimeError(f"sha256 mismatch for {self.spec.filename}")
        self.llm = Llama(model_path=self.spec.path, n_ctx=N_CTX, n_threads=N_THREADS,
                         n_threads_batch=N_THREADS, seed=SEED, verbose=False)
        return self

    # -- decoding parameters, recorded verbatim in every record ----------------
    @staticmethod
    def decoding(max_tokens: int) -> dict:
        return {"temperature": 0.0, "top_k": 1, "seed": SEED, "max_tokens": max_tokens,
                "n_threads": N_THREADS, "n_ctx": N_CTX, "grammar": "json_schema(schema.json)",
                "schema_sha256": SCHEMA_SHA256, "loop_guard": "stop at first repeated fact object"}

    def provenance(self, prompt_sha: str, max_tokens: int) -> dict:
        s = self.spec
        return {"teacher": s.tag, "family": s.family, "repo": s.repo, "revision": s.revision,
                "file": s.filename, "model_sha256": s.sha256, "license": s.license,
                "prompt_template": PROMPT_TEMPLATE_ID, "prompt_sha256": prompt_sha,
                "decoding": self.decoding(max_tokens)}

    def _chat(self, system: str, user: str, max_tokens: int, schema: dict | None,
              early_stop=None) -> tuple[str, dict]:
        """One chat completion, streamed so a degenerate loop can be cut short.

        ``early_stop(text) -> bool`` is checked after every token; returning True
        ends generation.  Greedy decoding under a JSON grammar can fall into a
        repetition loop (the same fact object over and over until max_tokens); at
        2-3 tokens/s on a shared CPU one such loop costs minutes, so extraction
        stops at the first repeated fact object.  Token counts are approximate:
        one streamed chunk is one token.
        """
        kw = {}
        if schema is not None:
            kw["response_format"] = {"type": "json_object", "schema": schema}
        t0 = time.time()
        pieces: list[str] = []
        n_gen = 0
        stopped = False
        stream = self.llm.create_chat_completion(
            messages=[{"role": "system", "content": system},
                      {"role": "user", "content": user + self.spec.chat_suffix}],
            temperature=0.0, top_k=1, seed=SEED, max_tokens=max_tokens, stream=True, **kw)
        for chunk in stream:
            piece = chunk["choices"][0]["delta"].get("content") or ""
            if piece:
                pieces.append(piece)
                n_gen += 1
                if early_stop is not None and early_stop("".join(pieces)):
                    stopped = True
                    break
        stream.close()
        dt = time.time() - t0
        st = self.stats
        st["calls"] += 1
        st["prompt_tokens"] += max(0, self.llm.n_tokens - n_gen)
        st["gen_tokens"] += n_gen
        st["wall_s"] += dt
        return "".join(pieces), {"prompt_tokens": max(0, self.llm.n_tokens - n_gen), "gen_tokens": n_gen,
                                 "wall_s": round(dt, 2), "early_stopped": stopped}

    def extract(self, text: str, max_tokens: int = 450) -> dict:
        """Constrained extraction.  Returns raw output plus parsed (deduplicated) facts."""
        raw, use = self._chat(EXTRACT_SYSTEM, EXTRACT_USER.format(text=text), max_tokens,
                              SCHEMA["output_json_schema"], early_stop=_has_repeat)
        facts = salvage_facts(raw)
        err = None
        try:
            json.loads(raw)
        except json.JSONDecodeError as e:  # cut off by max_tokens or by the loop guard
            err = f"truncated: {e.msg}"
        return {"raw": raw, "facts": facts, "error": err, "usage": use,
                "provenance": self.provenance(PROMPT_SHA256, max_tokens)}

    def paraphrase(self, facts_block: str, style: str, max_tokens: int = 320) -> dict:
        raw, use = self._chat(PARAPHRASE_SYSTEM, PARAPHRASE_USER.format(style=style, facts=facts_block),
                              max_tokens, None)
        psha = sha256_hex((PARAPHRASE_SYSTEM + "\n\x00\n" + PARAPHRASE_USER).encode())
        prov = self.provenance(psha, max_tokens)
        prov["prompt_template"] = "adj105-paraphrase-v1"
        prov["decoding"]["grammar"] = None
        return {"raw": raw, "usage": use, "provenance": prov}

    def judge(self, text: str, statement: str) -> dict:
        """Constrained yes/no: does ``text`` support ``statement``?

        The note comes first and the statement last so the evaluated KV prefix
        (system + note) is reused across the several statements asked about one
        note.  Output is forced to exactly "yes" or "no" by a two-word grammar.
        """
        from llama_cpp import LlamaGrammar

        if self._yn is None:
            self._yn = LlamaGrammar.from_string('root ::= "yes" | "no"')
        t0 = time.time()
        out = self.llm.create_chat_completion(
            messages=[{"role": "system", "content": JUDGE_SYSTEM},
                      {"role": "user", "content": JUDGE_USER.format(text=text, statement=statement)
                       + self.spec.chat_suffix}],
            temperature=0.0, top_k=1, seed=SEED, max_tokens=2, grammar=self._yn)
        self.stats["calls"] += 1
        self.stats["prompt_tokens"] += out["usage"]["prompt_tokens"]
        self.stats["gen_tokens"] += out["usage"]["completion_tokens"]
        self.stats["wall_s"] += time.time() - t0
        ans = out["choices"][0]["message"]["content"].strip()
        return {"answer": ans, "wall_s": round(time.time() - t0, 2)}

    def tokens_per_sec(self) -> dict:
        s = self.stats
        return {"calls": s["calls"], "prompt_tokens": s["prompt_tokens"], "gen_tokens": s["gen_tokens"],
                "wall_s": round(s["wall_s"], 1)}

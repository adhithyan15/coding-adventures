"""build_silver.py -- the deterministic half of the silver tier (README section 12).

    python3 silver/build_silver.py plan  --xml-dir XML --manifest ../benchmark/MANIFEST.json --bench-cache DIR --out PLAN.json
    python3 silver/build_silver.py build --xml-dir XML --plan PLAN.json --runs RUNS.jsonl --out data

THE IDEA
--------
A real case report says *somewhere* in its prose that the rash resolved after the drug was stopped.
Its authors' Naranjo table says "item 3: yes".  We know the answer (from the table, read by the
deterministic ``extract_real.extract_doc``) but not where the evidence is.  A local open-weights
model (``qwen_quote.py``) is asked only to POINT: "copy the sentence that supports the authors'
answer".  This file decides, with no model, which of those pointers become labels:

    report XML --canon.canonicalize + redact--> text (no tables at all)        <- the training text
    report XML --extract_real.extract_doc-----> item answers (table, total-checked)  <- the label VALUE
    model output (quotes) --accept()----------> byte spans in text            <- the label POSITION

    accept(quote):  20..600 bytes, >= 4 words
                    occurs EXACTLY ONCE in text           (else absent / ambiguous)
                    inside one line, not a heading        (else multi_line / heading)
                    does not name the assessment          (else assessment: "Naranjo score was 6" is the key)

The model's words never become training text: a quote is kept only if it IS a unique byte range of
the licensed article, and then the record stores that byte range of the article.  The label's value
is the table's, never the model's.  ``build_facts`` is a pure function of (text, item answers, raw
completion), which is what lets ``verify_dataset.py`` re-derive every silver label from the pinned
model output.

Split: the real tier's rule, ``sha256("adj106-split:" + PMCID) % 100`` (< 15 test, < 30 validation).
"""

from __future__ import annotations

import argparse
import collections
import gzip
import hashlib
import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
TRAINING = HERE.parent
sys.path.insert(0, str(TRAINING))
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(TRAINING.parent / "rulebook"))

import canon  # noqa: E402
import canon_tables  # noqa: E402
import extract_real  # noqa: E402
import naranjo  # noqa: E402
from common import PMCID_RE, DataError, dumps, sha256_hex, verify_record, verify_span, xml_reject_reason  # noqa: E402

TIER = "real_silver"
PROMPT_DIR = HERE / "prompt"
PROMPT_FILES = ("system.txt", "user.txt", "items.json")
ORDER_SALT = "adj106-silver-order:"

#: the one model allowed to point (README 12.4); the same pinned file as section 11
MODEL = {"family": "Qwen3-8B (Q4_K_M)", "repo": "Qwen/Qwen3-8B-GGUF", "revision": "7c41481f57cb95916b40956ab2f0b139b296d974",
         "file": "Qwen3-8B-Q4_K_M.gguf", "licence": "Apache-2.0",
         "sha256": "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785"}
#: Qwen3's non-thinking rendering (an empty think block opens the assistant turn), as section 11.4
CHAT = {"sys_open": "<|im_start|>system\n", "sys_close_user_open": "<|im_end|>\n<|im_start|>user\n",
        "user_close_asst_open": "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"}
MAX_QUOTES = 2
MAX_QUOTE_CHARS = 400
DECODING = {"seed": 106, "n_ctx": 12288, "n_threads": 3, "n_batch": 1024, "temperature": 0.0, "top_k": 1, "top_p": 1.0,
            "min_p": 0.0, "repeat_penalty": 1.0, "max_tokens": 1024, "ctx_margin": 32,
            "truncation": "longest head of the report that fits, cut at whitespace, marker appended",
            "trunc_mark": "\n[... report truncated ...]",
            "grammar": "json schema: asked keys, arrays of <= 2 strings <= 400 chars"}

# ---------------------------------------------------------------------------------------- acceptance
MIN_BYTES, MAX_BYTES, MIN_WORDS = 20, 600, 4
ASSESSMENT_RE = re.compile(r"naranjo|causality|who[- ]?umc|probability scale|adverse drug reaction probability|"
                           r"\bscor(?:e|es|ed|ing)\b", re.I)
REASONS = ("accepted", "short", "long", "absent", "ambiguous", "multi_line", "heading", "assessment", "duplicate")


def silver_text(xml: bytes) -> str:
    """The training text: the benchmark's canonicalisation (no tables, figures or back matter), e-mails redacted."""
    return canon_tables.redact(canon.canonicalize(xml))


def key_of(n: int) -> str:
    return f"q{n}"


def asked_items(item_answers: dict) -> list[list]:
    """``[[n, predicate, value], ...]`` for every item whose table answer maps to a fact value (the real tier's rule)."""
    out = []
    for n, pred, _ in naranjo.ITEMS:
        a = (item_answers.get(str(n)) or {}).get("answer")
        v = extract_real.VALUE[pred].get(a) if a else None
        if v is not None:
            out.append([n, pred, v])
    return out


def accept(text: str, quote: object) -> tuple[tuple[int, int] | None, str, str]:
    """(byte span or None, reason, stripped quote) for one model quote against the silver text."""
    if not isinstance(quote, str):
        return None, "absent", ""
    q = quote.strip()
    b = q.encode("utf-8")
    if len(b) < MIN_BYTES or len(q.split()) < MIN_WORDS:
        return None, "short", q
    if len(b) > MAX_BYTES:
        return None, "long", q
    raw = text.encode("utf-8")
    i = raw.find(b)
    if i < 0:
        return None, "absent", q
    if raw.find(b, i + 1) >= 0:
        return None, "ambiguous", q
    if b"\n" in b:
        return None, "multi_line", q
    line_start = raw.rfind(b"\n", 0, i) + 1
    if raw[line_start:line_start + 1] == b"#":
        return None, "heading", q
    if ASSESSMENT_RE.search(q):
        return None, "assessment", q
    return (i, i + len(b)), "accepted", q


# ---------------------------------------------------------------------------------------- model output
class _Dup(ValueError):
    pass


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise _Dup(k)
        d[k] = v
    return d


def _const(name):
    raise ValueError(name)


MAX_RAW = 32000


def parse_output(raw: object, keys: list[str]) -> dict | None:
    """The model's JSON, strictly: one object with exactly ``keys``, each a list of at most MAX_QUOTES strings.
    None for anything else (``malformed_output``: the document yields no label, never a guess)."""
    if not isinstance(raw, str) or len(raw) > MAX_RAW:
        return None
    try:
        obj = json.loads(raw, object_pairs_hook=_pairs, parse_constant=_const)
    except (ValueError, RecursionError):
        return None
    if not isinstance(obj, dict) or sorted(obj) != sorted(keys):
        return None
    for k in keys:
        v = obj[k]
        if not (isinstance(v, list) and len(v) <= MAX_QUOTES and all(isinstance(s, str) for s in v)):
            return None
    return obj


def build_facts(text: str, asked: list[list], raw: object) -> tuple[list[dict] | None, dict]:
    """Facts from one model output: pure in (text, asked items, raw completion).  (None, counts) if malformed."""
    counts = dict.fromkeys(REASONS, 0)
    obj = parse_output(raw, [key_of(n) for n, _, _ in asked])
    if obj is None:
        return None, counts
    facts: list[dict] = []
    raw_text = text.encode("utf-8")
    for n, pred, value in asked:
        seen: set[tuple[int, int]] = set()
        for qt in obj[key_of(n)]:
            span, why, q = accept(text, qt)
            if span is not None and span in seen:
                why, span = "duplicate", None
            counts[why] += 1
            if span is None:
                continue
            seen.add(span)
            if not verify_span(raw_text, span[0], span[1], q):
                raise DataError("accepted span does not re-verify")
            facts.append({"id": f"f{len(facts)}", "predicate": pred, "polarity": "present", "value": value,
                          "quote": q, "byte_start": span[0], "byte_end": span[1]})
    return facts, counts


# ---------------------------------------------------------------------------------------- prompt
def load_prompts(prompt_dir: Path = PROMPT_DIR) -> dict:
    out = {f: (prompt_dir / f).read_text(encoding="utf-8") for f in PROMPT_FILES}
    out["items"] = json.loads(out["items.json"])
    return out


def schema_for(keys: list[str]) -> dict:
    return {"type": "object", "additionalProperties": False, "required": list(keys),
            "properties": {k: {"type": "array", "maxItems": MAX_QUOTES,
                               "items": {"type": "string", "maxLength": MAX_QUOTE_CHARS}} for k in keys}}


def prompt_bundle(prompt_dir: Path = PROMPT_DIR) -> dict:
    """sha256 of every prompt artefact plus the chat wrapper, the decoding and the schema rule; ``bundle`` over all."""
    shas = {f: sha256_hex((prompt_dir / f).read_bytes()) for f in PROMPT_FILES}
    shas["chat.json"] = sha256_hex(dumps(CHAT).encode())
    shas["decoding.json"] = sha256_hex(dumps(DECODING).encode())
    shas["schema_example.json"] = sha256_hex(dumps(schema_for(["q1", "q2"])).encode())
    shas["bundle"] = sha256_hex(dumps(shas).encode())
    return shas


def render_user(prompts: dict, report: str, asked: list[list]) -> str:
    items = prompts["items"]
    qs = "\n".join(f"{key_of(n)}: {items['questions'][pred]} The authors answered {items[pred][value]}"
                   for n, pred, value in asked)
    keys = ", ".join(key_of(n) for n, _, _ in asked)
    # ``report`` is substituted last, so text inside a report that looks like "{questions}" is never expanded
    return prompts["user.txt"].replace("{questions}", qs).replace("{keys}", keys).replace("{report}", report)


def segments(prompts: dict, report: str, asked: list[list]) -> list[tuple[str, bool]]:
    """The prompt as (text, is_control) segments: control tokens only in the chat wrapper, never in the report."""
    return [(CHAT["sys_open"], True), (prompts["system.txt"], False), (CHAT["sys_close_user_open"], True),
            (render_user(prompts, report, asked), False), (CHAT["user_close_asst_open"], True)]


# ---------------------------------------------------------------------------------------- records
def split_of(pm: str) -> str:
    h = int(sha256_hex(f"adj106-split:{pm}".encode())[:8], 16) % 100
    return "test" if h < 15 else "validation" if h < 30 else "train"


def gold_of(pm: str, xml: bytes, index_meta: dict, log: collections.Counter) -> dict | None:
    """The real tier's record for this document (table answers, total-checked), or None (reason counted in ``log``)."""
    return extract_real.extract_doc(pm, xml, index_meta, log)


LINE_KEYS = {"pmcid", "text_sha256", "asked", "raw", "finish_reason", "truncated", "shown_chars", "prompt_tokens",
             "prompt_tokens_sha256", "prompt_tokens_evaluated", "gen_tokens", "prompt_s", "gen_s", "wall_s",
             "model_sha256", "prompt_bundle_sha256", "runtime"}


def line_problems(line: object, pm: str, text: str, asked: list[list], bundle: str) -> list[str]:
    """A model-output line must belong to this document, this text, these asked items, the pinned model and prompts."""
    if not isinstance(line, dict) or set(line) != LINE_KEYS:
        return ["llm_line_shape"]
    bad = []
    if line["pmcid"] != pm:
        bad.append("llm_line_pmcid")
    if line["text_sha256"] != sha256_hex(text.encode("utf-8")):
        bad.append("llm_line_text_sha256")
    if dumps(line["asked"]) != dumps(asked):
        bad.append("llm_line_asked_items")
    if line["model_sha256"] != MODEL["sha256"]:
        bad.append("llm_line_model")
    if line["prompt_bundle_sha256"] != bundle:
        bad.append("llm_line_prompt_bundle")
    if not isinstance(line["raw"], str):
        bad.append("llm_line_raw")
    return bad


def assemble(pm: str, text: str, gold: dict, index_meta: dict, xml_sha256: str, lic: str, line: dict,
             bundle: str) -> tuple[dict | None, dict, str | None]:
    """The silver record from its parts (the verifier calls this too).  (record | None, quote counts, why-not)."""
    asked = asked_items(gold["meta"]["item_answers"])
    bad = line_problems(line, pm, text, asked, bundle)
    if bad:
        raise DataError(f"{pm}: {bad}")
    facts, counts = build_facts(text, asked, line["raw"])
    if facts is None:
        return None, counts, "malformed_output"
    if not facts:
        return None, counts, "no_accepted_quote"
    raw = text.encode("utf-8")
    gm = gold["meta"]
    r = {"id": f"silver-{pm}", "tier": TIER, "split": split_of(pm), "text": text, "text_sha256": sha256_hex(raw),
         "facts": facts,
         "meta": {"item_answers": gm["item_answers"], "stated_total": gm["stated_total"],
                  "computed_total": gm["computed_total"], "n_items": gm["n_items"], "asked": asked,
                  "quotes": counts, "truncated": line["truncated"]},
         "provenance": {"kind": "real_report_silver", "pmcid": pm, "doi": index_meta.get("doi"),
                        "title": index_meta.get("title"), "journal": index_meta.get("journal"),
                        "pubType": index_meta.get("pubType"), "firstPublicationDate": index_meta.get("firstPublicationDate"),
                        "licence_text": (lic or "")[:300], "case_typed_by": extract_real.case_typed(index_meta),
                        "xml_sha256": xml_sha256, "canonicalizer": "canon.canonicalize + canon_tables.redact",
                        "canonical_text_sha256": sha256_hex(raw), "gold_text_sha256": gold["text_sha256"],
                        "gold_from": "extract_real.extract_doc (Naranjo table, total-checked)",
                        "llm": {"model": MODEL["repo"] + "/" + MODEL["file"], "model_sha256": MODEL["sha256"],
                                "licence": MODEL["licence"], "prompt_bundle_sha256": bundle,
                                "output_sha256": sha256_hex(line["raw"].encode("utf-8")),
                                "role": "pointer only: quotes accepted only as unique byte ranges of the text"}}}
    if verify_record(r):
        raise DataError(f"{pm}: {verify_record(r)}")
    return r, counts, None


def build_record(pm: str, xml: bytes, index_meta: dict, line: dict, bundle: str,
                 log: collections.Counter | None = None) -> tuple[dict | None, dict, str | None]:
    """Everything from the source XML: licence, date, case type and gold (``extract_doc``), text, then ``assemble``."""
    log = log if log is not None else collections.Counter()
    if not PMCID_RE.fullmatch(pm):
        return None, {}, "bad_pmcid"
    if xml_reject_reason(xml):
        return None, {}, "xml_rejected"
    gold = gold_of(pm, xml, index_meta, log)
    if gold is None:
        return None, {}, "no_gold"
    try:
        text = silver_text(xml)
        lic = canon.license_of(xml)
    except (ET.ParseError, RecursionError):
        return None, {}, "xml_parse_error"
    return assemble(pm, text, gold, index_meta, sha256_hex(xml), lic, line, bundle)


# ---------------------------------------------------------------------------------------- CLI
def read_index(xml_dir: Path) -> dict:
    docs = json.loads((xml_dir / "index.json").read_text())["docs"]
    return {k: v for k, v in docs.items() if isinstance(k, str) and PMCID_RE.fullmatch(k) and isinstance(v, dict)
            and v.get("pmcid") == k}


def plan(xml_dir: Path, manifest: Path, bench_cache: Path, out: Path) -> None:
    import leakage

    names, read = leakage.dir_reader(bench_cache)
    wall = leakage.BenchmarkWall.from_sources(manifest.read_bytes(), names, read)
    docs = read_index(xml_dir)
    log: collections.Counter = collections.Counter()
    eligible, overlap = [], []
    for pm in sorted(docs):
        log["docs_seen"] += 1
        try:
            xml = (xml_dir / f"{pm}.xml").read_bytes()
        except OSError:
            log["io_error"] += 1
            continue
        gold = gold_of(pm, xml, docs[pm], log)
        if gold is None:
            continue
        try:
            text = silver_text(xml)
        except (ET.ParseError, RecursionError):
            log["xml_parse_error"] += 1
            continue
        title, doi = leakage.xml_title_doi(xml)
        why = (wall.reason(pm, docs[pm].get("doi"), docs[pm].get("title"), None)
               or wall.reason(pm, doi, title, text))
        overlap.append(wall.max_overlap(text))
        if why:
            log["excluded:" + why] += 1
            continue
        asked = asked_items(gold["meta"]["item_answers"])
        eligible.append({"pmcid": pm, "split": split_of(pm), "asked": len(asked), "text_bytes": len(text.encode())})
        log["eligible"] += 1
    eligible.sort(key=lambda e: sha256_hex((ORDER_SALT + e["pmcid"]).encode()))
    ov = sorted(overlap)
    res = {"counts": dict(sorted(log.items())), "eligible": eligible, "wall": wall.fingerprint(),
           "near_dup_overlap_quantiles": {q: ov[min(len(ov) - 1, int(q * len(ov)))] for q in (0.5, 0.9, 0.99, 1.0)} if ov else {},
           "order": f"sha256('{ORDER_SALT}' + PMCID)", "prompt_bundle": prompt_bundle()}
    out.write_text(json.dumps(res, indent=1, sort_keys=True) + "\n")
    print(json.dumps(res["counts"], sort_keys=True))


def read_runs(path: Path) -> dict[str, dict]:
    """The model-output lines, last line per PMCID wins (a re-run after a crash); a torn last line is skipped."""
    out = {}
    for ln in path.read_text(encoding="utf-8").splitlines():
        try:
            d = json.loads(ln)
        except ValueError:
            continue
        if isinstance(d, dict) and isinstance(d.get("pmcid"), str):
            out[d["pmcid"]] = d
    return out


def build(xml_dir: Path, plan_path: Path, runs_path: Path, out: Path) -> None:
    docs = read_index(xml_dir)
    pl = json.loads(plan_path.read_text())
    runs = read_runs(runs_path)
    bundle = prompt_bundle()["bundle"]
    log: collections.Counter = collections.Counter()
    recs, lines, totals = [], [], collections.Counter()
    for e in pl["eligible"]:
        pm = e["pmcid"]
        if pm not in runs:
            log["not_run"] += 1
            continue
        line = {k: runs[pm][k] for k in sorted(LINE_KEYS)}
        lines.append(line)
        xml = (xml_dir / f"{pm}.xml").read_bytes()
        r, counts, why = build_record(pm, xml, docs[pm], line, bundle)
        totals.update(counts)
        if r is None:
            log[why] += 1
            continue
        recs.append(r)
    recs.sort(key=lambda r: r["id"])
    lines.sort(key=lambda d: d["pmcid"])
    out.mkdir(parents=True, exist_ok=True)
    with gzip.GzipFile(out / f"{TIER}.jsonl.gz", "wb", mtime=0) as gz:
        for r in recs:
            gz.write((dumps(r) + "\n").encode("utf-8"))
    (out / f"{TIER}_llm.jsonl").write_text("".join(dumps(d) + "\n" for d in lines), encoding="utf-8")
    per = collections.Counter(f"{f['predicate']}={f['value']}" for r in recs for f in r["facts"])
    st = {"documents_run": len(lines), "admitted": len(recs), "not_admitted": dict(sorted(log.items())),
          "quotes": dict(totals), "facts": sum(per.values()), "per_predicate": dict(sorted(per.items())),
          "per_split": dict(sorted(collections.Counter(r["split"] for r in recs).items())),
          "ids": [r["id"] for r in recs],
          "canonical_text_sha256": {r["provenance"]["pmcid"]: r["text_sha256"] for r in recs},
          "provenance_metadata": {r["provenance"]["pmcid"]: {k: r["provenance"][k] for k in extract_real.INDEX_META_FIELDS}
                                  for r in recs},
          "licences": dict(sorted(collections.Counter(licence_family(r["provenance"]["licence_text"]) for r in recs).items())),
          "plan_counts": pl["counts"], "wall": pl["wall"], "prompt_bundle": prompt_bundle(), "model": MODEL,
          "decoding": DECODING, "llm_seconds": round(sum(float(d["wall_s"]) for d in lines), 1)}
    (out / f"{TIER}_stats.json").write_text(json.dumps(st, indent=1, sort_keys=True) + "\n")
    print(json.dumps({k: st[k] for k in ("documents_run", "admitted", "not_admitted", "quotes", "facts", "per_split")}))


def licence_family(lic: str) -> str:
    low = (lic or "").lower()
    m = re.search(r"creativecommons\.org/licenses/(by(?:-sa)?)/([0-9.]+)", low)
    if m:
        return f"CC {m.group(1).upper()} {m.group(2)}"
    if "share" in low:
        return "CC BY-SA (text)"
    return "CC BY (text)"


def file_sha256(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["plan", "build"])
    ap.add_argument("--xml-dir", required=True)
    ap.add_argument("--manifest")
    ap.add_argument("--bench-cache")
    ap.add_argument("--plan")
    ap.add_argument("--runs")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    if a.cmd == "plan":
        plan(Path(a.xml_dir), Path(a.manifest), Path(a.bench_cache), Path(a.out))
    else:
        build(Path(a.xml_dir), Path(a.plan), Path(a.runs), Path(a.out))


if __name__ == "__main__":
    main()

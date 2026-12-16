"""ingest.py -- turn renderer outputs into ``llm_synth`` tier records, or reject them with reasons.

    python3 ingest.py --specs specs.jsonl --outputs out_00.jsonl out_01.jsonl ... \\
        --renderer-model "<model id>" --prompt prompt.md --out ../data/llm_synth.jsonl.gz --log rejections.jsonl

The renderer is untrusted.  Its only trusted contribution is *prose*; every label comes from the
spec (which we sampled before any prose existed), and each label is accepted only after:

1. the output line is well-formed and names a known spec whose ``spec_sha256`` still matches;
2. ``quotes`` has exactly one entry per spec fact (no missing, no extra -- an extra quote for a
   ``not_reported`` fact is itself a rejection);
3. every quote occurs in ``text``; its byte span is the **first** occurrence (the number of
   occurrences is recorded in ``meta.quote_occurrences`` when it is not 1) and passes the strict
   ``common.verify_span`` on the UTF-8 bytes; a first occurrence that starts or ends inside a
   word (``man`` inside ``management``) is rejected, because that span labels the wrong characters;
4. the independent content checks of ``ls_checks.content_problems`` pass: no leakage words, each
   item quote classifies to the spec's value, ``not_reported`` items are never mentioned, no other
   sentence contradicts a reported item, literals / ages / sexes agree;
5. the finished record passes ``common.verify_record`` and the tier checks of
   ``ls_checks`` / ``verify_dataset`` (the same code the verifier runs later), and the gold
   recomputed from the *record's* facts equals the gold sampled with the spec.

A spec with any problem is dropped whole; *all* reasons are logged (the checks do not stop at the
first).  Splits: ``sha256(spec_id)``, 80% train / 10% validation / 10% test.
"""

from __future__ import annotations

import argparse
import collections
import gzip
import json
import sys
import unicodedata
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent.parent / "rulebook"))

import ls_checks  # noqa: E402
import make_specs  # noqa: E402
import naranjo  # noqa: E402
from common import char_to_byte_offsets, dumps, sha256_hex, verify_record, verify_span  # noqa: E402

TIER = "llm_synth"
MAX_TEXT_CHARS = 6000


def split_of(spec_id: str) -> str:
    h = int(sha256_hex(spec_id.encode("utf-8"))[:8], 16) % 100
    return "train" if h < 80 else "validation" if h < 90 else "test"


def load_specs(path: Path) -> dict[str, dict]:
    out: dict[str, dict] = {}
    for ln in path.read_text(encoding="utf-8").splitlines():
        if ln.strip():
            s = json.loads(ln)
            out[s["spec_id"]] = s
    return out


def gold_from_facts(facts: list[dict]) -> dict:
    return {"naranjo": naranjo.assess_naranjo(facts), "who_umc": naranjo.assess_who_umc(facts)}


def ingest_one(spec: dict, obj: dict, raw_line: bytes, renderer_model: str, prompt_sha: str) -> tuple[dict | None, list[str]]:
    """Return ``(record, [])`` or ``(None, reasons)``.  Never raises on renderer garbage."""
    reasons: list[str] = []
    if make_specs.spec_hash(spec) != spec.get("spec_sha256"):
        return None, ["spec_sha256_mismatch"]
    text = obj.get("text")
    quotes = obj.get("quotes")
    if type(text) is not str or not text.strip():
        return None, ["text_not_a_string"]
    if type(quotes) is not dict:
        return None, ["quotes_not_an_object"]
    if len(text) > MAX_TEXT_CHARS:
        reasons.append("text_too_long")
    if any(unicodedata.category(c) in ("Cc", "Cs", "Co") and c not in "\n\t" for c in text):
        reasons.append("control_characters_in_text")
    # Stricter, shared with the verifier: printable ASCII only in text and quotes (zero-width
    # and look-alike characters would hide words from every check below).
    charset = ls_checks.charset_problems(text, [{"id": ascii(k), "quote": v} for k, v in quotes.items()])
    if charset or "control_characters_in_text" in reasons:
        # Stop here: a lone surrogate would make the utf-8 encodes below raise.
        return None, reasons + charset
    fids = [f["id"] for f in spec["facts"]]
    for k in quotes:
        if k not in fids:
            reasons.append(f"extra_quote:{k if k.isascii() and k.isprintable() else ascii(k)}")  # renderer-chosen key
    for fid in fids:
        if fid not in quotes:
            reasons.append(f"missing_quote:{fid}")
        elif type(quotes[fid]) is not str or not quotes[fid]:
            reasons.append(f"quote_not_a_string:{fid}")
    raw = text.encode("utf-8")
    facts: list[dict] = []
    occurrences: dict[str, int] = {}
    for sf in spec["facts"]:
        q = quotes.get(sf["id"])
        if type(q) is not str or not q:
            continue
        n = _count(text, q)
        if n == 0:
            reasons.append(f"quote_not_in_text:{sf['id']}")
            continue
        if n > 1:
            occurrences[sf["id"]] = n  # deterministic choice: the first occurrence
        c0 = text.index(q)
        if _inside_word(text, c0, c0 + len(q)):
            # "man" first occurs inside "management": the span would label the wrong characters
            reasons.append(f"quote_first_occurrence_inside_a_word:{sf['id']}")
            continue
        ((b0, b1),) = char_to_byte_offsets(text, [(c0, c0 + len(q))])
        if not verify_span(raw, b0, b1, q):
            reasons.append(f"verify_span_failed:{sf['id']}")
            continue
        f = {"id": sf["id"], "predicate": sf["predicate"], "polarity": sf["polarity"], "value": sf["value"],
             "quote": q, "byte_start": b0, "byte_end": b1}
        if "attrs" in sf:
            f["attrs"] = sf["attrs"]
        if "args" in sf:
            f["args"] = sf["args"]
        facts.append(f)
    must = {sf["id"]: sf["must_contain"] for sf in spec["facts"] if "must_contain" in sf}
    reasons += ls_checks.content_problems(text, facts, spec["not_reported"], must, spec["patient"])
    if reasons:
        return None, reasons
    gold = gold_from_facts(facts)
    sg = spec["gold"]["naranjo"]
    keys = ("score", "category", "abstain")
    if tuple(gold["naranjo"][k] for k in keys) != tuple(sg[k] for k in keys):
        return None, ["gold_mismatch_with_spec"]
    rec = {
        "id": spec["spec_id"], "tier": TIER, "split": split_of(spec["spec_id"]), "text": text,
        "text_sha256": sha256_hex(raw), "facts": facts,
        "meta": {"gold": gold, "sampled_items": {p: v for p, v in spec["naranjo_items"].items() if v != "not_reported"},
                 "not_reported": spec["not_reported"], "bucket": spec["bucket"], "must_contain": must, "patient": spec["patient"],
                 "style": spec["style"], "word_count": len(text.split()), "quote_occurrences": occurrences,
                 "quote_choice": "first_occurrence"},
        "provenance": {"generator": "llm_synth/ingest.py", "renderer_model": renderer_model, "prompt_sha256": prompt_sha,
                       "spec_sha256": spec["spec_sha256"], "raw_output_sha256": sha256_hex(raw_line), "spec_id": spec["spec_id"]},
    }
    problems = verify_record(rec) + ls_checks.record_problems(rec)
    if problems:
        return None, [f"post_verify:{p}" for p in problems]
    return rec, []


def _inside_word(text: str, a: int, b: int) -> bool:
    """True if the span [a, b) starts or ends in the middle of a word."""
    left = text[a].isalnum() and a > 0 and text[a - 1].isalnum()
    right = text[b - 1].isalnum() and b < len(text) and text[b].isalnum()
    return left or right


def _count(text: str, q: str) -> int:
    """Occurrences of ``q`` in ``text``, overlapping ones included."""
    n = i = 0
    while (i := text.find(q, i)) != -1:
        n += 1
        i += 1
    return n


def run(specs: dict[str, dict], output_files: list[Path], renderer_model: str, prompt_sha: str) -> tuple[list[dict], list[dict]]:
    records: list[dict] = []
    log: list[dict] = []
    done: set[str] = set()
    for path in output_files:
        for lineno, raw in enumerate(path.read_bytes().split(b"\n"), 1):
            if not raw.strip():
                continue
            where = f"{path.name}:{lineno}"
            try:
                obj = json.loads(raw)
            except (ValueError, RecursionError):
                log.append({"where": where, "spec_id": None, "accepted": False, "reasons": ["bad_json"]})
                continue
            sid = obj.get("spec_id") if isinstance(obj, dict) else None
            if type(sid) is not str or sid not in specs:
                log.append({"where": where, "spec_id": repr(sid), "accepted": False, "reasons": ["unknown_spec_id"]})
                continue
            if sid in done:
                log.append({"where": where, "spec_id": sid, "accepted": False, "reasons": ["duplicate_output_for_spec"]})
                continue
            done.add(sid)
            rec, why = ingest_one(specs[sid], obj, raw, renderer_model, prompt_sha)
            log.append({"where": where, "spec_id": sid, "accepted": rec is not None, "reasons": why})
            if rec is not None:
                records.append(rec)
    return records, log


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--specs", required=True)
    ap.add_argument("--outputs", nargs="+", required=True)
    ap.add_argument("--renderer-model", required=True, help="model id string recorded in provenance")
    ap.add_argument("--prompt", default=str(HERE / "prompt.md"))
    ap.add_argument("--out", required=True, help="tier file (.jsonl or .jsonl.gz)")
    ap.add_argument("--log", help="JSONL log of every accept / reject with reasons")
    a = ap.parse_args()
    prompt_sha = sha256_hex(Path(a.prompt).read_bytes())
    specs = load_specs(Path(a.specs))
    records, log = run(specs, [Path(p) for p in a.outputs], a.renderer_model, prompt_sha)
    body = "".join(dumps(r) + "\n" for r in records).encode("utf-8")
    if a.out.endswith(".gz"):
        with gzip.GzipFile(a.out, "wb", mtime=0) as gz:
            gz.write(body)
    else:
        Path(a.out).write_bytes(body)
    if a.log:
        Path(a.log).write_text("".join(dumps(x) + "\n" for x in log), encoding="utf-8", errors="backslashreplace")
    why = collections.Counter(r.split(":")[0] for x in log for r in x["reasons"])
    print(f"prompt_sha256={prompt_sha}")
    print(f"{len(log)} outputs read, {len(records)} accepted, {len(log) - len(records)} rejected -> {a.out}")
    for r, n in why.most_common():
        print(f"  reject reason {r}: {n}")
    for x in log:
        if not x["accepted"]:
            print("  REJECT", x["where"], x["spec_id"], x["reasons"])
    return 0


if __name__ == "__main__":
    sys.exit(main())

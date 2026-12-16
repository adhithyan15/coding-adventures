"""assemble.py -- merge the three sources into train / dev / audit files + manifest.

Inputs:
    data/templates.jsonl.gz  tier "template"    mined real sentences, exact by construction (synth.py)
    data/real.jsonl          tier "real"        two-teacher agreed, quote-verified (label_real.py)
    data/para.jsonl          tier "paraphrase"  NOT assembled since phase 1b: see EXCLUDED_TIERS


Outputs:
    train.jsonl, dev.jsonl, audit_sample.jsonl   (scratch only, NOT committed)
    dataset_manifest.json, samples/              (committed)

Rules enforced here, not trusted from upstream:
* only tiers "template" and "real" are admitted (EXCLUDED_TIERS and unknown tiers are rejected), and
  each only from its own file (templates file -> "template", real.jsonl -> "real");
* a "real" record needs a valid PMCID and canonical-text sha256 and no template marker; with
  ``--xml-dir`` it is re-checked against phase 0's canonical text (``verify_dataset.verify_canonical``);
* every fact's quote is re-verified against the example's own text bytes;
* every non-real record is scanned against the phrase banks (``verify_dataset.scan_template_record``):
  each byte attributed to a mined unit or listed glue, each edit one ``noise.py`` can make;
* the split is a pure function of the *source* id (a paraphrase lives in the
  same split as the template it came from; no leakage through rewording);
* no text sha256 occurs twice.
"""

from __future__ import annotations

import argparse
import collections
import gzip
import hashlib
import json
import random
import re
from pathlib import Path

from common import SCHEMA, canonicalize, parse_markers, sha256_file, sha256_hex, verify_span
from llm import TEACHERS

HERE = Path(__file__).resolve().parent
DEV_FRACTION = {"template": 0.05, "paraphrase": 0.10, "real": 0.20}

#: tiers that are committed but deliberately left out of train/dev, with the reason (owner's rule,
#: 2026-12-16: no Claude-written sentence or phrase in training data)
EXCLUDED_TIERS = {
    "paraphrase": "data/para.jsonl (15 Qwen3-8B paraphrases) was made from phase-1 template records, and the paraphrase "
                  "prompt quoted each fact's Claude-written wording ('Existing wording: ...'); many paraphrase quotes copy "
                  "that wording verbatim (e.g. 'He denies any recent trauma', 'History of GERD').  Kept on disk for the "
                  "record; regenerate from the mined template tier before re-admitting it.",
}


def read(path):
    p = Path(path)
    if not p.exists():
        return []
    with (gzip.open(p, "rt", encoding="utf-8") if p.suffix == ".gz" else open(p, encoding="utf-8")) as fh:
        return [json.loads(ln) for ln in fh if ln.strip()]


def split_of(rec) -> str:
    src = rec["meta"].get("source_template_id") or rec["id"]
    h = int.from_bytes(hashlib.sha256(("split/" + src).encode()).digest()[:8], "big") / 2**64
    return "dev" if h < DEV_FRACTION[rec["tier"]] else "train"


def verify(rec) -> list[str]:
    """Return a list of problems (empty = every label re-verified)."""
    problems = []
    b = rec["text"].encode()
    if sha256_hex(b) != rec["text_sha256"]:
        problems.append("text_sha256")
    vocab = SCHEMA["output_json_schema"]["properties"]["facts"]["items"]["properties"]["p"]["enum"]
    for f in rec["facts"]:
        if not verify_span(b, f.get("byte_start"), f.get("byte_end"), f.get("quote")):
            problems.append(f"quote_bytes:{f.get('predicate')}")
        if f.get("predicate") not in vocab:
            problems.append(f"vocab:{f.get('predicate')}")
        if f.get("polarity") not in SCHEMA["polarities"]:
            problems.append("polarity")
        if f.get("polarity") == "pending" and f.get("predicate") != "unmapped":
            problems.append("pending_on_predicate")
    return problems


def slim(rec) -> dict:
    """The training-facing record: ADJ103-style byte_start/byte_end plus provenance."""
    return {"id": rec["id"], "tier": rec["tier"], "text": rec["text"], "text_sha256": rec["text_sha256"],
            "canonicalizer": rec["canonicalizer"],
            **({"canonical_text_sha256": rec["canonical_text_sha256"],
                "excerpt_start_in_canonical": rec["excerpt_start_in_canonical"]}
               if "canonical_text_sha256" in rec else {}),
            "facts": [{k: f[k] for k in ("predicate", "polarity", "quote", "byte_start", "byte_end",
                                     "canon_byte_start", "canon_byte_end")
                       if k in f} | ({"source_section": f["source_section"]} if f.get("source_section") else {})
                      | ({"contradiction_group": f["contradiction_group"]} if f.get("contradiction_group") else {})
                      for f in rec["facts"]],
            "meta": {k: v for k, v in rec["meta"].items() if k in
                     ("archetype", "style", "contradiction", "stratum", "naive_posterior", "n_facts",
                      "style_hint", "source_template_id", "section_log")},
            "provenance": rec["provenance"]}


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--scratch", required=True, help="where train/dev/audit are written (not committed)")
    ap.add_argument("--templates", default=str(HERE / "data" / "templates.jsonl.gz"), help="output of `synth.py template`")
    ap.add_argument("--data-dir", default=str(HERE / "data"), help="committed paraphrase/real tiers")
    ap.add_argument("--bank-dir", default=str(HERE / "data" / "phrasebank"), help="mined phrase banks")
    ap.add_argument("--para-log", default=None)
    ap.add_argument("--real-audit", default=None)
    ap.add_argument("--extra-manifest", default=None, help="json with throughput + pilot numbers")
    ap.add_argument("--xml-dir", default=None, help="cached pool XML: re-check real records against phase 0's "
                                                    "canonical text (required unless --allow-unchecked-real)")
    ap.add_argument("--allow-unchecked-real", action="store_true",
                    help="admit real records without re-checking them against the canonical text (fails closed otherwise)")
    a = ap.parse_args()
    S = Path(a.scratch)
    D = Path(a.data_dir)
    # each file may contribute only its own tier: a "real" record inside the template file (or the other
    # way round) would dodge the check that tier is meant to get
    recs = [("template", r) for r in read(a.templates)] + [("real", r) for r in read(D / "real.jsonl")]
    excluded = {t: len(read(D / "para.jsonl")) for t in EXCLUDED_TIERS}
    # imported here, not at the top: verify_dataset imports this module (``verify``)
    from phrasebank.bank import Bank
    from verify_dataset import ALLOWED_TIERS, real_record_problems, scan_template_record, verify_canonical

    bank = Bank.load(a.bank_dir)
    xml_dir = Path(a.xml_dir) if a.xml_dir else None
    seen, out, bad = set(), [], collections.Counter()
    for expected_tier, r in recs:
        # fail closed: an excluded or unknown tier never reaches train/dev, whichever file it came from
        if r.get("tier") in EXCLUDED_TIERS:
            bad[f"excluded_tier:{r['tier']}"] += 1
            continue
        if r.get("tier") not in ALLOWED_TIERS:
            bad["tier_not_allowed"] += 1
            continue
        if r["tier"] != expected_tier:
            bad[f"tier_{r['tier']}_in_the_{expected_tier}_file"] += 1
            continue
        if r["text_sha256"] in seen:
            bad["duplicate_text"] += 1
            continue
        if r["tier"] == "real" and not r["facts"]:
            # no agreed fact is not evidence of "no facts"; training on it would teach omission
            bad["real_no_agreed_facts_excluded"] += 1
            continue
        problems = verify(r)
        if r["tier"] != "real":  # every non-real record must be attributed, byte for byte, to the banks
            problems += scan_template_record(r, bank)
        else:
            problems += real_record_problems(r)
            if xml_dir is not None:
                problems += verify_canonical(r, xml_dir)
            elif not a.allow_unchecked_real:
                # same rule as verify_dataset: an unchecked "real" record could carry any prose
                problems.append("real_not_checked_against_canonical_text")
        if problems:
            bad.update(problems)
            continue
        seen.add(r["text_sha256"])
        r["split"] = split_of(r)
        out.append(r)
    train = [slim(r) | {"split": "train"} for r in out if r["split"] == "train"]
    dev = [slim(r) | {"split": "dev"} for r in out if r["split"] == "dev"]
    for name, rows in (("train.jsonl", train), ("dev.jsonl", dev)):
        with open(S / name, "w") as fh:
            for r in rows:
                fh.write(json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n")

    # ---- audit sample: ~100 random examples with both teachers' raw outputs ----------
    raw_real = {x["id"]: x for x in read(a.real_audit)} if a.real_audit else {}
    # paraphrase logs are matched to records by the *text* they produced (the pilot ran
    # against an earlier template file, so template ids alone are ambiguous)
    raw_para = {}
    for pth in (a.para_log or "").split(","):
        for lg in read(pth) if pth else []:
            if "drop" in lg:
                continue
            try:
                body = re.sub(r"<think>.*?</think>", "", lg["paraphrase"]["raw"], flags=re.S).strip()
                raw_para[sha256_hex(parse_markers(canonicalize(body))[0].encode())] = lg
            except ValueError:
                pass
    rng = random.Random(105)
    by_tier = {t: [r for r in out if r["tier"] == t] for t in ("real", "paraphrase", "template")}
    pick = []
    for t, quota in (("real", 40), ("paraphrase", 30), ("template", 30)):
        pool = by_tier[t]
        pick += rng.sample(pool, min(quota, len(pool)))
    short = 100 - len(pick)
    if short > 0:
        rest = [r for r in out if r not in pick]
        pick += rng.sample(rest, min(short, len(rest)))
    with open(S / "audit_sample.jsonl", "w") as fh:
        for r in pick:
            row = slim(r)
            if r["tier"] == "real":
                row["teacher_raw"] = raw_real.get(r["id"])
            elif r["tier"] == "paraphrase":
                row["teacher_raw"] = raw_para.get(r["text_sha256"])
            else:
                row["teacher_raw"] = None  # exact by construction, no model output exists
            fh.write(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n")

    # ---- manifest -----------------------------------------------------------------------
    dist = collections.Counter()
    per_tier = collections.defaultdict(collections.Counter)
    for r in out:
        for f in r["facts"]:
            key = f"{f['predicate']}|{f['polarity']}"
            dist[key] += 1
            per_tier[r["tier"]][key] += 1
    counts = collections.Counter((r["tier"], r["split"]) for r in out)
    manifest = {
        "experiment": "ADJ105 phase 1b", "dataset_version": "adj105-train-v2",
        "schema_sha256": sha256_file(HERE / "schema.json"),
        "vocabulary_sha256": SCHEMA["vocabulary_source_sha256"],
        "counts": {f"{t}/{s}": n for (t, s), n in sorted(counts.items())},
        "examples_total": len(out), "rejected_at_assembly": dict(bad),
        "real_checked_against_canonical_text": xml_dir is not None,
        "facts_total": sum(dist.values()),
        "label_distribution": dict(sorted(dist.items())),
        "label_distribution_by_tier": {t: dict(sorted(c.items())) for t, c in per_tier.items()},
        "stratum_counts_synthetic": dict(collections.Counter(
            r["meta"].get("stratum") for r in out if r["tier"] != "real")),
        "files": {n: {"sha256": sha256_file(S / n),
                      "bytes": (S / n).stat().st_size,
                      "lines": sum(1 for _ in open(S / n))}
                  for n in ("train.jsonl", "dev.jsonl", "audit_sample.jsonl")},
        "models": {t: {"family": s.family, "repo": s.repo, "revision": s.revision, "file": s.filename,
                       "sha256": s.sha256, "license": s.license} for t, s in TEACHERS.items()},
        "excluded_tiers": {t: {"records_on_disk": excluded[t], "reason": EXCLUDED_TIERS[t]} for t in EXCLUDED_TIERS},
        "sources": {
            "synthetic": {"generator": "adj105-synth-v3", "seed_base": 105,
                          "template_file_sha256": sha256_file(a.templates),
                          "template_text_origin": "sentences mined from CC BY / CC BY-SA case reports of the phase-0 "
                                                  "training pool (data/phrasebank/, each with PMCID, DOI, licence, byte "
                                                  "span); glue limited to space and newline; no Claude-written text",
                          "phrasebank_stats_sha256": sha256_file(HERE / "data" / "phrasebank" / "stats.json")},
            "real": {"origin": "phase-0 TRAIN_POOL.json (pre-2026-07 PMC case reports)",
                     "pmcids": sorted(r["provenance"]["pmcid"] for r in out if r["tier"] == "real"),
                     "text_licensing_note": "source article licences are those recorded by phase 0; "
                                            "not re-checked here"}},
        "scripts_sha256": {str(p.relative_to(HERE)): sha256_file(p)
                           for p in sorted([*HERE.glob("*.py"), *HERE.glob("phrasebank/*.py")])},
    }
    if a.extra_manifest and Path(a.extra_manifest).exists():
        manifest["measurements"] = json.loads(Path(a.extra_manifest).read_text())
    (HERE / "dataset_manifest.json").write_text(json.dumps(manifest, indent=1, sort_keys=True) + "\n")

    # ---- a small committed sample --------------------------------------------------------
    (HERE / "samples").mkdir(exist_ok=True)
    with open(HERE / "samples" / "sample_examples.jsonl", "w") as fh:
        for t, k in (("template", 12), ("paraphrase", 6), ("real", 4)):
            for r in by_tier[t][:k]:
                fh.write(json.dumps(slim(r), ensure_ascii=False, sort_keys=True) + "\n")
    print(json.dumps({"counts": manifest["counts"], "rejected": dict(bad)}, indent=1))


if __name__ == "__main__":
    main()

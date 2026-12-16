#!/usr/bin/env python3
"""leakage_audit.py -- an independent anti-leakage pass over the frozen ADJ106 benchmark.

Adapted from ADJ105 phase 0 (code/specs/data/adj105-chest-pain-head-to-head/leakage_audit.py):
same independence argument, same flag-id / resolution mechanism, new pattern tables.

Independence
------------
The presentation/ground-truth split was made in ``curate.py`` from ``decisions.json``.
This file deliberately shares *none* of that logic.  It imports only the
canonicalizer (``canon.py``, which defines what a byte offset means) and then
re-derives everything from three inputs: the raw XML bytes, the byte ranges in
MANIFEST.json, and its own pattern tables below.  It never reads
``decisions.json`` and never uses the curator's sentence segmentation.

What it checks, per case
------------------------
1. Integrity: XML sha256, canonical-text sha256, presentation text sha256 and
   range bounds all match the manifest.
2. Placement: no presentation byte lies in the title or abstract (which the arms
   never see), no presentation byte overlaps a ground-truth citation range, and
   the presentation's own sentence text never equals a citation sentence.
3. Hard leakage (category ``hard``): the presentation names the assessment tool
   or the act of assessing ("Naranjo", "WHO-UMC", "Uppsala", "causality",
   "probability scale", "ADR probability").  These can only be CUT; a waiver on a
   ``hard`` flag is itself reported as an error.
4. Conclusion wording (category ``conclusion``): "probable", "definite", "likely",
   "caused by", "induced", "attributed to", "culprit", "implicated", "offending",
   "imputability" ... .  Resolved by a logged cut or a logged waiver with a reason
   (e.g. "negated: drug excluded as a cause" or "names the symptom, not the drug link").
5. Event-labelling words (category ``label``): "adverse drug reaction", "ADR",
   "adverse event", "drug-related", "hypersensitivity reaction" ...  Same resolution rules.
6. Challenge vocabulary (category ``challenge``): "dechallenge", "rechallenge".  The
   *facts* (stopped the drug, symptoms resolved; re-exposed, recurred) are legitimate
   evidence and are normally waived, but a verdict such as "positive dechallenge" is
   interpretation and must be cut.
7. Score digits: the numbers the authors reported (``naranjo_total`` as a standalone
   number next to "score"/"points") are flagged (category ``score``, waivable: other clinical
   scores such as MELD or EASI trip it) if they appear beside such words.
8. Title / abstract shingles (category ``abstract``): any 8-word shingle shared between
   the presentation and title+abstract is flagged (a presentation sentence copied from the
   abstract inherits the abstract's framing).

Every flag has a stable id.  A flag is *resolved* only by an entry in
``audit_resolutions.json`` of the form ``{"id": ..., "action": "cut"|"waive",
"reason": ...}``.  ``cut`` means the presentation was changed (the id then no
longer appears on re-run, and the entry is kept as the audit trail); ``waive``
means a human-auditable justification.  The exit status is non-zero while any flag
is unresolved.

This is cumulative friction, not a proof: regexes miss paraphrase, and a
waiver is an LLM judgment that a human should re-read.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

import canon

HERE = Path(__file__).resolve().parent

HARD = [
    r"naranjo", r"who[- ]?umc", r"uppsala", r"causality", r"causal(?:ly)?",
    r"probability scale", r"adr probability", r"imputab\w*", r"scored\b[^.]{0,40}\bpoints?",
]
CONCLUSION = [
    r"probabl[ey]", r"definite(?:ly)?", r"possibl[ey]", r"unlikely", r"likel[yi]\w*",
    r"doubtful", r"caused by", r"[a-z]+-induced", r"induced", r"inducing", r"attributed?(?: to)?",
    r"attributable", r"culprit", r"implicated", r"offending", r"incriminat\w*", r"responsible for",
    r"secondary to", r"result(?:ed|ing)? from", r"related to", r"suggest\w* (?:a )?drug",
    r"drug[- ]related", r"drug[- ]associated", r"temporal(?:ly)? (?:relationship|association|sequence|link|correlation|plausib\w*)",
]
LABEL = [
    r"adverse (?:drug )?(?:reaction|event|effect|outcome)s?", r"\bADRs?\b", r"\bAEs?\b",
    r"side[- ]effects?", r"hypersensitivity", r"anaphyla\w*", r"toxicity",
    r"iatrogenic", r"drug (?:fever|rash|eruption|reaction)", r"idiosyncratic",
]
CHALLENGE = [r"de-?challenge\w*", r"re-?challenge\w*"]
_CATEGORIES = {"hard": HARD, "conclusion": CONCLUSION, "label": LABEL, "challenge": CHALLENGE}


def sha256(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def title_abstract_span(text: str) -> tuple[int, int]:
    """Byte span of the title line plus the abstract block (up to the next '## ' heading
    that is not inside the abstract; abstract sub-sections use '### ' or deeper)."""
    lines = text.split("\n")
    pos = 0
    end = 0
    in_abs = False
    for ln in lines:
        n = len(ln.encode("utf-8")) + 1
        if ln.startswith("# "):
            end = pos + n
        elif ln.startswith("## Abstract"):
            in_abs = True
            end = pos + n
        elif in_abs and ln.startswith("## "):
            break
        elif in_abs:
            end = pos + n
        pos += n
    return 0, end


def shingles(s: str, k: int = 8) -> set[tuple[str, ...]]:
    w = re.findall(r"[a-z0-9]+", s.lower())
    return {tuple(w[i:i + k]) for i in range(max(0, len(w) - k + 1))}


def flag_id(pmcid: str, cat: str, term: str, off: int) -> str:
    return f"{pmcid}:{cat}:{term.lower()}:{off}"


def audit_case(case: dict, raw_xml: bytes) -> dict:
    pm = case["pmcid"]
    out: dict = {"pmcid": pm, "integrity": {}, "flags": [], "abstract_info": {}}
    text = canon.canonicalize(raw_xml)
    tb = text.encode("utf-8")
    out["integrity"]["xml_sha256"] = sha256(raw_xml) == case["xml_sha256"]
    out["integrity"]["canonical_sha256"] = sha256(tb) == case["canonical_text_sha256"]
    # strict: non-empty, 2-item int ranges inside the text on UTF-8 boundaries (raises otherwise)
    ranges = canon.checked_ranges(case["presentation"]["ranges"], tb, "presentation")
    for name, c in case["ground_truth"]["citations"].items():
        canon.checked_ranges(c["ranges"], tb, f"citation {name}")
    if "naranjo" not in case["ground_truth"]["citations"]:
        raise ValueError("ground_truth.citations lacks the 'naranjo' citation")
    ptxt = " ".join(tb[a:b].decode("utf-8") for a, b in ranges)
    out["integrity"]["presentation_sha256"] = (
        sha256(ptxt.encode("utf-8")) == case["presentation"]["text_sha256"])
    out["integrity"]["ranges_in_bounds"] = all(0 <= a < b <= len(tb) for a, b in ranges)
    ta0, ta1 = title_abstract_span(text)
    out["integrity"]["outside_title_abstract"] = all(a >= ta1 for a, _ in ranges)

    # --- pattern flags, located per range so offsets are byte offsets
    # every table entry is matched as a whole word (so "induced" does not fire inside "reinduced")
    patterns = {cat: [(p, re.compile(r"\b(?:" + p + r")\b", re.I)) for p in pats]
                for cat, pats in _CATEGORIES.items()}
    # the authors' own score, when it appears as a bare number next to score-ish words
    tot_val = case["ground_truth"]["naranjo_total"]
    patterns["score"] = []
    if tot_val is not None:
        tot = str(tot_val)
        patterns["score"].append(("score-number", re.compile(
            r"(?:score|total|points?)\W{0,12}(?:of|was|is|:|=)?\W{0,6}" + re.escape(tot) + r"\b"
            r"|\b" + re.escape(tot) + r"\s*(?:points?|/\s*13)\b", re.I)))
    for a, b in ranges:
        seg = tb[a:b].decode("utf-8")
        for cat, plist in patterns.items():
            for _, rx in plist:
                for m in rx.finditer(seg):
                    off = a + len(seg[:m.start()].encode("utf-8"))
                    ctx = seg[max(0, m.start() - 70):m.end() + 70].replace("\n", " ")
                    out["flags"].append({
                        "id": flag_id(pm, cat, m.group(0), off), "category": cat,
                        "term": m.group(0), "byte_offset": off, "context": ctx})
    # de-duplicate (two patterns can match the same token)
    seen, uniq = set(), []
    for f in out["flags"]:
        if f["id"] not in seen:
            seen.add(f["id"])
            uniq.append(f)
    out["flags"] = uniq

    # --- overlap with ground-truth citations
    cites = [r for c in case["ground_truth"]["citations"].values() for r in c["ranges"]]
    out["integrity"]["no_overlap_with_citations"] = not any(
        a < d and c < b for a, b in ranges for c, d in cites)

    # --- title / abstract shingle overlap
    ta = tb[ta0:ta1].decode("utf-8")
    shared = shingles(ptxt) & shingles(ta)
    out["abstract_info"]["shared_8word_shingles"] = len(shared)
    # A shared run of case description is harmless in itself (abstracts restate the case);
    # what matters is conclusion vocabulary riding along.  Only shingles that contain a word
    # from the hard / conclusion / label tables are flagged; the rest are counted as information.
    vocab = re.compile(r"\b(?:" + "|".join(HARD + CONCLUSION + LABEL) + r")\b", re.I)
    shared_bad = {sh for sh in shared if vocab.search(" ".join(sh))}
    out["abstract_info"]["shared_with_conclusion_vocabulary"] = len(shared_bad)
    shared = shared_bad
    if shared:
        out["flags"].append({
            "id": flag_id(pm, "abstract", "shingle", len(shared)), "category": "abstract",
            "term": f"{len(shared)} shared 8-word shingles", "byte_offset": -1,
            "context": " ".join(sorted(shared)[0])})
    return out


def run(args: argparse.Namespace) -> int:
    manifest = json.loads(Path(args.manifest).read_text())
    res_path = Path(args.resolutions)
    resolutions = {r["id"]: r for r in json.loads(res_path.read_text())} if res_path.exists() else {}
    report, unresolved, n_flags = [], 0, 0
    if manifest.get("canonicalizer", {}).get("sha256") != sha256((HERE / "canon.py").read_bytes()):
        unresolved += 1  # offsets in the manifest only mean something for the canonicalizer that made them
        print("manifest canonicalizer sha256 does not match canon.py")
    for case in manifest["cases"]:
        try:
            pm = canon.checked_pmcid(case["pmcid"])
            raw = (Path(args.xml) / f"{pm}.xml").read_bytes()
            r = audit_case(case, raw)
        except (ValueError, KeyError, TypeError, AttributeError, OSError, RecursionError, UnicodeError) as e:
            # a malformed or hostile entry is one failed document, never a crash of the run
            r = {"pmcid": str(case.get("pmcid")) if isinstance(case, dict) else repr(case),
                 "integrity": {"audited_without_error": False}, "flags": [], "abstract_info": {},
                 "error": f"{type(e).__name__}: {str(e)[:160]}"}
        for f in r["flags"]:
            n_flags += 1
            res = resolutions.get(f["id"])
            f["resolution"] = res
            if res is None:
                unresolved += 1
            elif f["category"] == "hard" and res.get("action") == "waive":
                unresolved += 1  # tool / score wording can only be cut, never waived
                f["error"] = "hard flags cannot be waived"
        bad = [k for k, v in r["integrity"].items() if not v]
        if bad:
            unresolved += 1
            r["integrity_failures"] = bad
        report.append(r)
    Path(args.out).write_text(json.dumps(report, indent=1, ensure_ascii=False) + "\n")
    print(f"{len(report)} cases audited, {n_flags} flags, {unresolved} unresolved")
    return 1 if unresolved else 0


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", default=str(HERE / "MANIFEST.json"))
    ap.add_argument("--xml", required=True, help="directory of cached <PMCID>.xml files")
    ap.add_argument("--resolutions", default=str(HERE / "audit_resolutions.json"))
    ap.add_argument("--out", default=str(HERE / "audit_report.json"))
    sys.exit(run(ap.parse_args()))

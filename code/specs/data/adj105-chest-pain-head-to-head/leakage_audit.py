#!/usr/bin/env python3
"""leakage_audit.py -- an independent anti-leakage pass over the frozen benchmark.

Independence
------------
The presentation/outcome split was made in ``curate.py`` from ``decisions.json``.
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
   never see), and every range lies inside the body.
3. Diagnosis leakage (category ``dx``): the presentation mentions the case's
   own final diagnosis (words taken from the recorded final-diagnosis label)
   or a synonym from DX_SYNONYMS (ACS, STEMI, NSTEMI, infarction, dissection...).
4. Later-test / treatment leakage (category ``later``): "catheterization
   showed", "underwent PCI", "was diagnosed with", "angiography revealed" ...
5. Outcome leakage (category ``outcome``): discharged, recovered, died,
   autopsy, follow-up ...
6. Title / abstract (category ``abstract``): reported informationally.  The
   title and abstract of every case name the diagnosis (that is what abstracts
   are for), which is exactly why the arms must never see them.  We additionally
   flag any 8-word shingle shared between the presentation and title+abstract
   (a presentation sentence copied from the abstract inherits the abstract's
   framing).

Every flag has a stable id.  A flag is *resolved* only by an entry in
``audit_resolutions.json`` of the form ``{"id": ..., "action": "cut"|"waive",
"reason": ...}``.  ``cut`` means the presentation was changed (the id then no
longer appears on re-run, and the entry is kept as the audit trail); ``waive``
means a human-auditable justification (for example "negated history item").
The exit status is non-zero while any flag is unresolved.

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

# Words that name an ACS-or-mimic diagnosis.  A presentation that contains one
# is not necessarily leaking (a *history* of MI is legitimate), so each hit is a
# flag to be cut or explicitly waived, never an automatic failure.
DX_SYNONYMS = [
    r"acute coronary syndromes?", r"\bACS\b", r"\bSTEMI\b", r"\bNSTEMI\b",
    r"\bSTE-?MI\b", r"myocardial infarction", r"\bAMI\b", r"\bMI\b", r"infarct\w*",
    r"unstable angina", r"MINOCA", r"takotsubo", r"stress[- ]induced cardiomyopathy",
    r"stress cardiomyopathy", r"apical ballooning", r"aortic dissection", r"dissecting",
    r"intimal flap", r"intramural hematoma", r"pulmonary embol\w*", r"\bPE\b",
    r"pericarditis", r"myocarditis", r"myopericarditis", r"pneumothorax",
    r"pneumomediastinum", r"esophageal (?:rupture|perforation|tear)", r"boerhaave",
    r"de winter", r"wellens", r"kounis", r"pheochromocytoma", r"vasospasm", r"occlusion",
    r"thrombus", r"coronary (?:artery )?dissection", r"\bSCAD\b",
]
LATER_PATTERNS = [
    r"angiograph\w*", r"catheteri[sz]ation", r"\bPCI\b", r"percutaneous coronary",
    r"stent\w*", r"thrombolys\w*", r"was diagnosed", r"were diagnosed", r"diagnosis (?:was|of)",
    r"confirmed", r"underwent",
    r"echocardiogra\w*", r"\bCT\b", r"computed tomograph\w*", r"\bMRI\b", r"magnetic resonance",
    r"biops\w*", r"histolog\w*", r"surg\w*", r"operat\w*", r"intubat\w*", r"\bECMO\b",
    r"was (?:given|started|initiated|administered|treated)", r"loading[- ]dose",
    r"heparin", r"aspirin", r"clopidogrel", r"ticagrelor", r"nitroglycerin", r"anticoagulat\w*",
    r"serial", r"peak\w*", r"repeat\w*", r"subsequent\w*", r"later", r"initially (?:considered|suspected|thought)",
    r"working diagnosis", r"suspected", r"suspicion", r"concern for", r"differential",
]
OUTCOME_PATTERNS = [
    r"discharg\w*", r"recover\w*", r"died", r"death", r"deceased", r"autopsy", r"follow-?up",
    r"resolved", r"improv\w*", r"uneventful", r"no recurrence", r"mortality", r"survived",
]
STOP = set("""acute with from that this have been were into after patient chest pain presenting
presented case report syndrome disease artery coronary due caused secondary mimicking
the and for who which their during following showed without first second recurrent severe right
left cardiac impact associated therapy hyperglycemic diarrhea inferior excitation myocardial
electroconvulsive acupuncture cefaclor""".split())

_CATEGORIES = {"dx": DX_SYNONYMS, "later": LATER_PATTERNS, "outcome": OUTCOME_PATTERNS}


def sha256(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def label_terms(final_dx: str) -> list[str]:
    """Distinctive words of the recorded final-diagnosis label (>=5 letters)."""
    words = re.findall(r"[A-Za-z]{5,}", final_dx.lower())
    return sorted({w for w in words if w not in STOP})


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
    ranges = case["presentation"]["ranges"]
    ptxt = " ".join(tb[a:b].decode("utf-8") for a, b in ranges)
    out["integrity"]["presentation_sha256"] = (
        sha256(ptxt.encode("utf-8")) == case["presentation"]["text_sha256"])
    out["integrity"]["ranges_in_bounds"] = all(0 <= a < b <= len(tb) for a, b in ranges)
    ta0, ta1 = title_abstract_span(text)
    out["integrity"]["outside_title_abstract"] = all(a >= ta1 for a, _ in ranges)

    # --- diagnosis / later / outcome flags, located per range so offsets are byte offsets
    own = label_terms(case["ground_truth"]["final_dx"])
    # every table entry is matched as a whole word (so "stent" does not fire inside "consistent")
    patterns = {cat: [(p, re.compile(r"\b(?:" + p + r")\b", re.I)) for p in pats]
                for cat, pats in _CATEGORIES.items()}
    patterns["dx"] += [(w, re.compile(r"\b" + re.escape(w) + r"\w*\b", re.I)) for w in own]
    for a, b in ranges:
        seg = tb[a:b].decode("utf-8")
        for cat, plist in patterns.items():
            for _, rx in plist:
                for m in rx.finditer(seg):
                    off = a + len(seg[:m.start()].encode("utf-8"))
                    ctx = seg[max(0, m.start() - 50):m.end() + 50].replace("\n", " ")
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

    # --- title / abstract (informational + shingle overlap)
    ta = tb[ta0:ta1].decode("utf-8")
    dx_words = own
    out["abstract_info"]["title_abstract_names_dx"] = any(w in ta.lower() for w in dx_words)
    shared = shingles(ptxt) & shingles(ta)
    out["abstract_info"]["shared_8word_shingles"] = len(shared)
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
    for case in manifest["cases"]:
        raw = (Path(args.xml) / f"{case['pmcid']}.xml").read_bytes()
        r = audit_case(case, raw)
        for f in r["flags"]:
            n_flags += 1
            res = resolutions.get(f["id"])
            f["resolution"] = res
            if res is None:
                unresolved += 1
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

#!/usr/bin/env python3
"""curate.py -- screen, inspect and freeze the ADJ105 benchmark cases.

Division of labour (so a human can audit who decided what)
---------------------------------------------------------
* ``screen`` and ``view`` are mechanical helpers.  ``screen`` applies cheap,
  documented regex pre-filters (adult? chest-pain-type complaint near the start
  of the case narrative? a diagnosis sentence at all?) and writes a table; it
  never includes a case by itself.
* ``decisions.json`` is **authored by the LLM curator (Claude)**.  Every
  inclusion, exclusion, ground-truth label and presentation cut is an LLM
  judgment and is stored there with the sentence indices that justify it.  A
  human auditor reads ``decisions.json`` next to ``view <PMCID>``.
* ``build`` is mechanical again: it turns sentence indices into byte ranges of
  the canonical text, assigns the dev/test split, and writes ``MANIFEST.json``,
  ``cases_open/`` (redistributable text) and ``exclusions.json``.

Sentences
---------
``segment`` splits the canonical text (see canon.py) into sentences with byte
offsets.  A sentence never crosses a paragraph (newline).  Sentence index ``i``
is the position in that deterministic list, so decisions can cite ``[i, j]``
(inclusive) and the build step converts that to byte ranges.

Split
-----
dev if int(sha256(PMCID)[:8], 16) % 100 < 30 else test.  It depends only on
the identifier, never on content, so it cannot be tuned to the data.

Licences
--------
Text and ground-truth excerpts are committed only for CC0 / CC BY / CC BY-SA /
CC BY-NC / CC BY-NC-SA.  For ND, unknown or other licences only identifiers,
hashes and byte ranges are committed; ``fetch_cases.py verify`` re-fetches them.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from pathlib import Path

import canon

HERE = Path(__file__).resolve().parent
OPEN_LICENSES = {"cc0", "cc by", "cc by-sa", "cc by-nc", "cc by-nc-sa"}

_ABBREV = re.compile(
    r"(?:\b(?:Dr|Mr|Mrs|Ms|vs|St|Fig|approx|ca|No|e\.g|i\.e|Jr|Sr|Prof|mg|mL|min|sec|Ref)|(?:^|\s)[A-Za-z])\.$"
)
# A boundary is either ". " before a capital/digit, or a glued ".Capital" -- the canonicalizer
# drops <xref> citation markers, which leaves "normal.Initial" with no space (see canon.py).
_BOUND = re.compile(r"(?<=[.!?])\s+(?=[A-Z0-9(\[“\"])|(?<=[a-z0-9)]{2}\.)(?=[A-Z])")


def sha256(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def split_of(pmcid: str) -> str:
    """Deterministic 30/70 split on the sha256 of the PMCID string."""
    return "dev" if int(sha256(pmcid.encode())[:8], 16) % 100 < 30 else "test"


def segment(text: str) -> list[dict]:
    """Sentences with byte offsets: [{i, b0, b1, para, sec, text}]."""
    sents: list[dict] = []
    char_pos = 0
    byte_pos = 0
    sec = ""
    sub = ""
    for para_no, line in enumerate(text.split("\n")):
        if line.startswith("## ") or line.startswith("# "):  # top-level only; "###" = nested
            sec = line.lstrip("# ").strip()
        sub = line.lstrip("# ").strip() if line.startswith("###") else sub
        pieces: list[tuple[int, int]] = []
        start = 0
        for m in _BOUND.finditer(line):
            if _ABBREV.search(line[start:m.start()]):
                continue
            pieces.append((start, m.start()))
            start = m.end()
        pieces.append((start, len(line)))
        for a, b in pieces:
            seg = line[a:b]
            if not seg:
                continue
            b0 = byte_pos + len(line[:a].encode("utf-8"))
            b1 = b0 + len(seg.encode("utf-8"))
            sents.append({"i": len(sents), "b0": b0, "b1": b1, "para": para_no,
                          "sec": sec, "sub": sub, "text": seg,
                          "heading": line.startswith("#")})
        byte_pos += len(line.encode("utf-8")) + 1  # + "\n"
        char_pos += len(line) + 1
    return sents


# ---------------------------------------------------------------- screening
CASE_SEC = re.compile(r"case|patient|presentation|clinical|history|report", re.I)
LATE_SEC = re.compile(r"discussion|conclusion|literature|review|limitation", re.I)
CHEST = re.compile(
    r"chest (pain|discomfort|tightness|pressure|heaviness)|precordial|retrosternal|substernal|"
    r"epigastric|dyspn|shortness of breath|angina|palpitation|pleuritic|back pain", re.I)
ABS_CHEST = re.compile(
    r"chest (pain|discomfort|tightness|pressure)|precordial|retrosternal|substernal|"
    r"epigastric pain|thoracic pain|retrosternal|dyspn|shortness of breath", re.I)
AGE = re.compile(r"\b(\d{1,3})[- ]?(?:year|yr|y)[- ]?(?:-)?old|\baged? (\d{1,3})\b", re.I)


def case_sentences(sents: list[dict]) -> list[dict]:
    """Sentences of the narrative: from the first case-like section after the abstract
    up to the first discussion-like section."""
    out, in_case, seen_abstract = [], False, False
    for s in sents:
        if s["sec"].lower().startswith("abstract"):
            seen_abstract = True
            continue
        if not seen_abstract:
            continue
        if LATE_SEC.search(s["sec"]):
            if in_case:
                break
            continue
        if CASE_SEC.search(s["sec"] + " " + s["sub"]):
            in_case = True
        if in_case and not s["heading"]:
            out.append(s)
    return out


def cmd_screen(args: argparse.Namespace) -> None:
    cands = {c["pmcid"]: c for c in json.loads(Path(args.candidates).read_text())}
    rows = []
    for f in sorted(Path(args.xml).glob("*.xml")):
        pm = f.stem
        raw = f.read_bytes()
        try:
            text = canon.canonicalize(raw)
        except Exception:  # malformed XML is simply not screenable
            continue
        sents = segment(text)
        cs = case_sentences(sents)
        head = " ".join(s["text"] for s in cs[:4])
        m = AGE.search(head)
        age = int(next(g for g in m.groups() if g)) if m else None
        ta = (cands.get(pm, {}).get("title") or "") + " " + (cands.get(pm, {}).get("abstract") or "")
        rows.append({
            "abs_chest": bool(ABS_CHEST.search(ta)),
            "pmcid": pm, "age": age, "n_case_sents": len(cs),
            "chest_early": bool(CHEST.search(head)),
            "title": (cands.get(pm, {}).get("title") or "")[:110],
        })
    ok = [r for r in rows if r["chest_early"] and r["abs_chest"] and r["n_case_sents"] >= 5
          and (r["age"] is None or r["age"] >= 18)]
    Path(args.out).write_text(json.dumps(ok, indent=1))
    print(f"screened {len(rows)} -> {len(ok)} pass")


HINTS = {
    "T": re.compile(r"angiograph|catheteri|echocardiogra|computed tomograph|\bCT\b|\bMRI\b|magnetic resonance|"
                    r"biops|underw|\bPCI\b|stent|thrombolys|heparin|aspirin|clopidogrel|ticagrelor|treated|"
                    r"administered|started on|received|surgery|autopsy|intubat", re.I),
    "D": re.compile(r"diagnos|consistent with|suggest(?:ive|ed)|revealed|confirmed|STEMI|NSTEMI|infarction|"
                    r"dissection|embol|pericarditis|myocarditis|takotsubo|unstable angina|ACS\b", re.I),
    "O": re.compile(r"discharg|follow-up|followed up|recover|improv|died|death|resolved|months? later|"
                    r"subsequent", re.I),
}


def hint_flags(text: str) -> str:
    return "".join(k for k, rx in HINTS.items() if rx.search(text)) or "-"


def cmd_view(args: argparse.Namespace) -> None:
    raw = (Path(args.xml) / f"{args.pmcid}.xml").read_bytes()
    sents = segment(canon.canonicalize(raw))
    cs = case_sentences(sents)
    lim = args.width
    pool = [x for x in cs if x["i"] >= args.start]
    if args.grep:
        pool = [x for x in pool if re.search(args.grep, x["text"], re.I)]
    for s in pool[: args.max]:
        t = s["text"] if len(s["text"]) <= lim else s["text"][:lim] + "..."
        print(f"{s['i']}|{hint_flags(s['text'])}|{t}")


# ------------------------------------------------------------------- build
def sent_ranges(sents: list[dict], items: list) -> list[list[int]]:
    """Turn decision items into merged byte ranges.

    An item is either ``[first, last]`` (inclusive sentence indices) or
    ``{"sent": i, "end_before": "text"}``: sentence ``i`` truncated, verbatim,
    just before the first occurrence of ``end_before`` (used to drop an
    interpretive clause that names the diagnosis).  Adjacent sentences in the
    same paragraph are merged into one range so the stored text is contiguous.
    """
    pieces: list[tuple[int, int, int]] = []  # (b0, b1, para)
    for it in items:
        if isinstance(it, dict):
            s = sents[it["sent"]]
            k = s["text"].index(it["end_before"])  # raises if the marker is absent
            pieces.append((s["b0"], s["b0"] + len(s["text"][:k].encode("utf-8")), s["para"]))
        else:
            for i in range(it[0], it[1] + 1):
                s = sents[i]
                if s["heading"]:
                    continue
                pieces.append((s["b0"], s["b1"], s["para"]))
    pieces.sort()
    out: list[list[int]] = []
    last_para = None
    for b0, b1, para in pieces:
        if out and para == last_para and b0 - out[-1][1] <= 1:
            out[-1][1] = b1
        else:
            out.append([b0, b1])
        last_para = para
    return out


def norm_license(lic: str | None) -> str:
    return (lic or "unknown").strip().lower()


def cmd_build(args: argparse.Namespace) -> None:
    dec = json.loads((HERE / "decisions.json").read_text())["cases"]
    cands = {c["pmcid"]: c for c in json.loads(Path(args.candidates).read_text())}
    xml_dir = Path(args.xml)
    cases, exclusions = [], []
    out_open = HERE / "cases_open"
    out_open.mkdir(exist_ok=True)
    for old in out_open.glob("*.json"):
        old.unlink()
    for pm in sorted(dec):
        d = dec[pm]
        if not d["include"]:
            exclusions.append({"pmcid": pm, "stage": "curation", "reason": d["reason"],
                               "decided_by": "LLM curator (Claude)"})
            continue
        raw = (xml_dir / f"{pm}.xml").read_bytes()
        text = canon.canonicalize(raw)
        tb = text.encode("utf-8")
        sents = segment(text)
        meta = cands[pm]
        lic = norm_license(meta.get("license"))
        pres = sent_ranges(sents, d["pres"])
        gt = {k: sent_ranges(sents, v) for k, v in d["gt"].items()}
        ptxt = canon.join_ranges(tb, pres)
        case = {
            "pmcid": pm, "doi": meta.get("doi"), "pmid": meta.get("pmid"),
            "first_publication_date": meta["first_publication_date"],
            "journal": meta.get("journal"), "license": lic,
            "text_redistributable": lic in OPEN_LICENSES,
            "xml_sha256": sha256(raw), "canonical_text_sha256": sha256(tb),
            "canonical_text_bytes": len(tb),
            "split": split_of(pm),
            "ground_truth": {
                "acs": d["acs"], "acs_basis": d["acs_basis"], "final_dx": d["final_dx"],
                "disposition": d["disposition"],
                "disposition_scored": False,
                "citations": {k: {"ranges": v, "text_sha256": sha256(
                    canon.join_ranges(tb, v).encode("utf-8"))} for k, v in gt.items()},
            },
            "presentation": {"ranges": pres, "text_sha256": sha256(ptxt.encode("utf-8")),
                             "n_bytes": len(ptxt.encode("utf-8"))},
            "setting": d.get("setting"), "atypical_presentation": d.get("atypical_presentation", False),
            "curation": {"decided_by": "LLM curator (Claude)", "note": d.get("note", ""),
                         "decision_sentences": {"presentation": d["pres"], **d["gt"]}},
        }
        cases.append(case)
        if case["text_redistributable"]:
            (out_open / f"{pm}.json").write_text(json.dumps({
                "pmcid": pm, "license": lic, "source_doi": meta.get("doi"),
                "attribution": "Text reproduced from the open-access article above under its licence.",
                "presentation_text": ptxt,
                "ground_truth_excerpts": {k: canon.join_ranges(tb, v) for k, v in gt.items()},
            }, indent=1, ensure_ascii=False) + "\n")
    manifest = {
        "schema": "adj105-benchmark-manifest/1",
        "frozen": True,
        "scoring": {
            "scored_targets": ["ground_truth.acs (ACS yes/no at first assessment)",
                               "ground_truth.final_dx (text, for error analysis only)"],
            "disposition": "not scored (degenerate in case reports): recorded metadata only",
        },
        "supersedes": {"manifest_sha256": "05100f40f6298c29e163336ee0486097e07df3996be90ad6fffb4f5d66411fd9",
                       "status": "superseded (pre-widening, 38 cases), no arm had run"},
        "cutoff_first_publication_date": "2026-07-01",
        "split_rule": "dev if int(sha256(PMCID)[:8],16) % 100 < 30 else test",
        "canonicalizer": {"file": "canon.py", "sha256": sha256((HERE / "canon.py").read_bytes())},
        "segmenter": {"file": "curate.py", "sha256_of_curate_py_at_build": sha256(
            Path(__file__).read_bytes())},
        "rulebook": {"path": "code/specs/data/adj48/rulebook.adj",
                     "sha256": sha256(Path(args.rulebook).read_bytes()),
                     "status": "frozen pre-test rulebook; not edited by ADJ105 phase 0"},
        "cases": cases,
    }
    (HERE / "MANIFEST.json").write_text(json.dumps(manifest, indent=1, ensure_ascii=False) + "\n")
    (HERE / "exclusions.json").write_text(json.dumps(exclusions, indent=1, ensure_ascii=False) + "\n")
    print(f"{len(cases)} included, {len(exclusions)} curation exclusions; "
          f"manifest sha256 {sha256((HERE / 'MANIFEST.json').read_bytes())}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("screen")
    s.add_argument("--xml", required=True)
    s.add_argument("--candidates", required=True)
    s.add_argument("--out", default="screen.json")
    s.set_defaults(fn=cmd_screen)
    v = sub.add_parser("view")
    v.add_argument("pmcid")
    v.add_argument("--xml", required=True)
    v.add_argument("--width", type=int, default=240)
    v.add_argument("--max", type=int, default=60)
    v.add_argument("--grep", help="only show sentences matching this regex")
    v.add_argument("--start", type=int, default=0, help="first sentence index to show")
    v.set_defaults(fn=cmd_view)
    b = sub.add_parser("build")
    b.add_argument("--xml", required=True)
    b.add_argument("--candidates", required=True)
    b.add_argument("--rulebook", default=str(HERE.parents[1] / "data/adj48/rulebook.adj"))
    b.set_defaults(fn=cmd_build)
    a = ap.parse_args()
    a.fn(a)

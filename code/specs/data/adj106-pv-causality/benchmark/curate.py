#!/usr/bin/env python3
"""curate.py -- screen, inspect and freeze the ADJ106 pharmacovigilance benchmark.

Adapted from ADJ105 phase 0 (code/specs/data/adj105-chest-pain-head-to-head/curate.py):
same sentence segmenter, same sentence-index -> byte-range mechanism, same split rule.

Division of labour (so a human can audit who decided what)
---------------------------------------------------------
* ``screen`` and ``view`` are mechanical helpers.  ``screen`` applies a
  deterministic regex gate (does the BODY text state a Naranjo / WHO-UMC result,
  is it narrative single-patient prose?) and writes a table; it never includes a
  case by itself.
* ``decisions.json`` is **authored by the LLM curator (Claude)**.  Every
  inclusion, exclusion, ground-truth label and presentation cut is an LLM
  judgment and is stored there with the sentence indices that justify it.  A
  human auditor reads ``decisions.json`` next to ``view <PMCID>``.
* ``build`` is mechanical again: it turns sentence indices into byte ranges of
  the canonical text, assigns the dev/test split, and writes ``MANIFEST.json``,
  ``cases_open/`` (redistributable text) and ``exclusions.json``.

Ground truth
------------
The label is *the authors' own published causality assessment*, never ours:
``naranjo_total`` (int), ``naranjo_category`` (definite >=9, probable 5-8,
possible 1-4, doubtful <=0 -- checked by ``build``), optional per-item answers
(``naranjo_items``) and optional ``who_umc`` category.  Each comes with byte
citations into the canonical text so a reader can see exactly where the
authors said so.  The *presentation* is the narrative with every sentence that
states the score, category or item answers removed.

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
            # only the last few characters can matter to _ABBREV ("approx." is the longest
            # abbreviation); looking at the whole span made long paragraphs quadratic.
            lo = max(start, m.start() - 12)
            if _ABBREV.search(line[lo:m.start()]):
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
CAUSAL = re.compile(r"naranjo|who[- ]?umc|uppsala|causality|adr probability", re.I)
NARANJO = re.compile(r"naranjo", re.I)
# A *stated result*: "Naranjo ... score of 6", "scored 7 on the Naranjo", "Naranjo: probable",
# "probable (Naranjo ...)", "Naranjo score was 5".  Deliberately loose: it only gates the
# reading queue; the reader (the LLM curator) makes the actual decision.
RESULT = re.compile(
    r"naranjo[^.]{0,160}?(?:\b-?\d{1,2}\b|definite|probable|possible|doubtful)"
    r"|(?:\b-?\d{1,2}\b|definite|probable|possible|doubtful)[^.]{0,120}?naranjo", re.I)
RESULT_PARA = re.compile(
    r"(?:score[ds]?|total|points?)\D{0,40}[+-]?\d{1,2}\b|\b(?:definite|probable|possible|doubtful)\b", re.I)
LATE_SEC = re.compile(r"discussion|conclusion|literature|review|limitation", re.I)
# a heading that really opens the post-case commentary (anchored: "Conclusion and Results
# (Outcome and Follow-Up)" in the middle of a case narrative must not end the span)
END_HEAD = re.compile(
    r"^(?:\d+\.?\s*)?(?:discussion|conclusions?|learning points|literature|review of|limitations?|"
    r"strengths|lessons|take-?home|comment)", re.I)
CASE_SEC = re.compile(r"case|patient|presentation|clinical|history|report", re.I)
AGE = re.compile(r"\b(\d{1,3})[- ]?(?:year|yr|y)[- ]?(?:-)?old|\baged? (\d{1,3})\b|\b(\d{1,2})[- ]month[- ]old", re.I)
SINGLE = re.compile(r"\b(?:a|an|the)\s+(?:\d{1,3}|[a-z-]+)[- ](?:year|month|week|day)[- ]old|\bpatient\b", re.I)
MULTI = re.compile(r"\b(?:\d+|two|three|four|five|six|seven|eight|nine|ten) (?:patients|cases)\b|case series|cohort|retrospective|meta-analysis|systematic review|pharmacovigilance database|vigibase|faers", re.I)


def body_sentences(sents: list[dict]) -> list[dict]:
    """Sentences after the abstract (title and abstract are never shown to the arms)."""
    out, seen_abstract = [], False
    for s in sents:
        if s["sec"].lower().startswith("abstract"):
            seen_abstract = True
            continue
        if seen_abstract and not s["heading"]:
            out.append(s)
    return out


def cmd_screen(args: argparse.Namespace) -> None:
    cands = {c["pmcid"]: c for c in json.loads(Path(args.candidates).read_text())}
    rows, every, stage = [], [], {"xml_cached": 0, "parsed": 0, "body_mentions_causality_tool": 0,
                       "states_a_result": 0, "single_patient_like": 0}
    for f in sorted(Path(args.xml).glob("*.xml")):
        pm, raw = f.stem, f.read_bytes()
        stage["xml_cached"] += 1
        try:
            text = canon.canonicalize(raw)
        except Exception:  # malformed / entity-bearing XML is simply not screenable
            every.append({"pmcid": pm, "stage": "unparseable"})
            continue
        stage["parsed"] += 1
        body = body_sentences(segment(text))
        hits = [s for s in body if re.search(r"naranjo|who[- ]?umc", s["text"], re.I)]
        if not hits:
            every.append({"pmcid": pm, "stage": "no_body_mention_of_naranjo_or_who_umc"})
            continue
        stage["body_mentions_causality_tool"] += 1
        nar = [s for s in hits if NARANJO.search(s["text"])]
        if not nar:
            # WHO-UMC only: the benchmark's label is the Naranjo score/category, so these are out
            every.append({"pmcid": pm, "stage": "who_umc_only_no_naranjo"})
            continue
        # a stated result: in the same sentence (RESULT) or elsewhere in the same paragraph
        # (RESULT_PARA), because prose often says "Naranjo was applied. The score was 7."
        res = [s for s in nar if RESULT.search(s["text"])]
        if not res:
            paras = {s["para"] for s in nar}
            res = [s for s in body if s["para"] in paras and RESULT_PARA.search(s["text"])]
        if not res:
            every.append({"pmcid": pm, "stage": "naranjo_mentioned_without_result_in_same_paragraph"})
            continue
        stage["states_a_result"] += 1
        m = cands.get(pm, {})
        ta = (m.get("title") or "") + " " + (m.get("abstract") or "")
        head = " ".join(s["text"] for s in body[:12])
        multi = bool(MULTI.search(ta))
        single = bool(AGE.search(head)) and not multi
        stage["single_patient_like"] += single
        every.append({"pmcid": pm, "stage": "passed_screen", "multi_hint": multi})
        rows.append({"pmcid": pm, "single_like": single, "multi_hint": multi,
                     "case_report_flag": m.get("case_report_flag"), "n_body_sents": len(body),
                     "n_result_sents": len(res), "title": (m.get("title") or "")[:120]})
    Path(args.out).write_text(json.dumps(rows, indent=1))
    Path(args.out + ".stages").write_text(json.dumps(stage, indent=1))
    Path(args.out + ".all").write_text(json.dumps(every, indent=1))
    print(json.dumps(stage))


def cmd_view(args: argparse.Namespace) -> None:
    """Print the narrative with sentence indices (abstract skipped), flagging causality sentences."""
    raw = (Path(args.xml) / f"{canon.checked_pmcid(args.pmcid)}.xml").read_bytes()
    sents = segment(canon.canonicalize(raw))
    lim = args.width
    for s in sents:
        if s["sec"].lower().startswith("abstract") or s["i"] < args.start:
            continue
        if s["heading"]:
            print(f"{s['i']}|#|{s['text']}")
            continue
        mark = "*" if CAUSAL.search(s["text"]) else " "
        t = s["text"] if len(s["text"]) <= lim else s["text"][:lim] + "..."
        print(f"{s['i']}|{mark}|{t}")


CONCL = re.compile(
    r"naranjo|who[- ]?umc|uppsala|causal|probabl|definite|possibl|likel|induced|caused by|attribut|"
    r"culprit|implicat|offending|adverse|\bADR|de-?challenge|re-?challenge|imputab|responsible|drug[- ]related",
    re.I)


# Sentences matching this are cut from the proposed presentation.  It is deliberately
# aggressive (over-cutting costs a little evidence; under-cutting leaks the verdict) and
# is the same *family* of words the independent audit later looks for.
CUT_RX = re.compile(
    r"naranjo|who[- ]?umc|uppsala|causal|probabl|definite|possibl|likel|unlikely|induced|inducing|"
    r"caused by|attribut|culprit|implicat|offending|incriminat|imputab|responsible for|drug[- ]related|"
    r"drug[- ]associated|adverse (?:drug )?(?:reaction|event|effect)|\bADRs?\b|de-?challenge|re-?challenge|"
    r"temporal(?:ly)? (?:relationship|association|sequence|link|correlation|plausib)|"
    r"consistent with a drug|hypersensitivity reaction|iatrogenic|idiosyncratic|"
    r"diagnos(?:is|ed) of [a-z-]+ (?:induced|toxicity)", re.I)
INTERP_HEAD = re.compile(
    r"causality|interpretation|naranjo|who[- ]?umc|adr\b|adverse drug|"
    r"pharmacovigilance|assessment of (?:the )?(?:relationship|association)", re.I)


def auto_presentation(sents: list[dict], span: tuple[int, int] | None = None) -> dict:
    """Deterministic first proposal for the presentation (the curator may override).

    span  : first case-like body sentence .. sentence before the first discussion-like heading;
    cut   : sentences inside the span that match CUT_RX, or sit under an interpretive heading
            (causality / differential diagnosis / interpretation).
    """
    seen_abs, start, end = False, None, None
    for s in sents:
        if s["sec"].lower().startswith("abstract"):
            seen_abs = True
            continue
        if not seen_abs:
            continue
        if start is None and not s["heading"] and CASE_SEC.search(s["sec"] + " " + s["sub"]) \
                and not re.search(r"introduc|background", s["sec"], re.I):
            start = s["i"]
        if start is not None and end is None and s["heading"] \
                and END_HEAD.match(s["text"].lstrip("# ").strip()):
            end = s["i"] - 1
    if span is not None:  # the curator fixed the span by hand; cuts are still computed by rule
        start, end = span
    if start is None:
        return {"pres": [], "cut": []}
    end = end if end is not None else len(sents) - 1
    cut, interp = [], False
    for s in sents[start:end + 1]:  # NB: heading state starts False at the span start
        if s["heading"]:
            interp = bool(INTERP_HEAD.search(s["text"]))
            continue
        if interp or CUT_RX.search(s["text"]):
            cut.append(s["i"])
    return {"pres": [[start, end]], "cut": cut}


def cmd_brief(args: argparse.Namespace) -> None:
    """Compact reading aid for the curator.

    Shows the title, the opening of the narrative (is it one patient? which drug?), every
    sentence that states an assessment result (ground-truth candidates, in full), and the
    sentences the automatic proposal would CUT (shortened), so the curator audits what is
    removed rather than re-reading everything that stays.
    """
    raw = (Path(args.xml) / f"{canon.checked_pmcid(args.pmcid)}.xml").read_bytes()
    sents = segment(canon.canonicalize(raw))
    ap = auto_presentation(sents)
    show = set()
    for part in (args.show or "").split(","):
        if part:
            a, _, b = part.partition("-")
            show.update(range(int(a), int(b or a) + 1))
    cut = set(ap["cut"])
    span = ap["pres"][0] if ap["pres"] else [10**9, -1]
    kept = [i for i in range(span[0], span[1] + 1) if not sents[i]["heading"] and i not in cut]
    print(f"AUTO pres={ap['pres']} kept={len(kept)} cut={len(cut)} total_sents={len(sents)}")
    n_open = 0
    for s in sents:
        if s["sec"].lower().startswith("abstract"):
            continue
        t, i = s["text"], s["i"]
        if i in show:
            print(f"{i}| |{t}")
        elif not s["heading"] and span[0] <= i <= span[1] and i not in cut and n_open < 2:
            n_open += 1
            print(f"{i}|K|{t[: args.width]}")
        elif RESULT.search(t) or (not s["heading"] and re.search(r"naranjo|who[- ]?umc", t, re.I)):
            print(f"{i}|R|{t[: args.width]}")
            if args.follow:  # the score is often in the next sentences of the same paragraph
                for nx in sents[i + 1:i + 1 + args.follow]:
                    if nx["para"] == s["para"] and not nx["heading"] and nx["i"] not in show:
                        print(f"{nx['i']}|+|{nx['text'][: args.width]}")
                        show.add(nx["i"])
        elif i in cut:
            print(f"{i}|x|{t[: args.short]}")


# ------------------------------------------------------------------- build
def sent_ranges(sents: list[dict], items: list) -> list[list[int]]:
    """Turn decision items into merged byte ranges.

    An item is either ``[first, last]`` (inclusive sentence indices) or
    ``{"sent": i, "end_before": "text", "start_after": "text"}``: sentence ``i`` truncated,
    verbatim, to the part after the first ``start_after`` and/or before the first
    ``end_before`` (used to drop an interpretive clause that names the conclusion).  Adjacent sentences in the
    same paragraph are merged into one range so the stored text is contiguous.
    """
    pieces: list[tuple[int, int, int]] = []  # (b0, b1, para)
    for it in items:
        if isinstance(it, dict):
            s = sents[it["sent"]]
            t = s["text"]
            k0 = t.index(it["start_after"]) + len(it["start_after"]) if "start_after" in it else 0
            k1 = t.index(it["end_before"], k0) if "end_before" in it else len(t)  # raises if absent
            pieces.append((s["b0"] + len(t[:k0].encode("utf-8")),
                           s["b0"] + len(t[:k1].encode("utf-8")), s["para"]))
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




def category_of(total: int) -> str:
    """Naranjo et al. 1981 bands, exactly as the task statement fixes them."""
    return "definite" if total >= 9 else "probable" if total >= 5 else "possible" if total >= 1 else "doubtful"


def pres_items(d: dict, sents: list[dict]) -> list:
    """Presentation = the kept narrative span(s) minus the logged cuts.

    ``pres``  : [[first, last], ...] inclusive sentence spans of the narrative to keep.
    ``cut``   : sentence indices or [first, last] spans removed from ``pres`` (sentences that
                state the score / category / item answers / conclusions).
    ``trunc`` : [{"sent": i, "start_after": "text", "end_before": "text"}] keep only that part of sentence ``i``;
                the sentence must also be inside ``pres``.
    """
    cut: set[int] = set()
    for c in d.get("cut", []):
        cut.update(range(c[0], c[1] + 1) if isinstance(c, list) else [c])
    for spans in d["gt"].values():  # a sentence cited as ground truth is never shown
        for c in spans:
            cut.update(range(c[0], c[1] + 1))
    trunc = {t["sent"]: t for t in d.get("trunc", []) if t["sent"] not in cut}
    items: list = []
    for a, b in d["pres"]:
        for i in range(a, b + 1):
            if i in cut or sents[i]["heading"]:
                continue
            items.append(trunc[i] if i in trunc else [i, i])
    return items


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
        canon.checked_pmcid(pm)
        if not d["include"]:
            exclusions.append({"pmcid": pm, "stage": "curation", "reason": d["reason"],
                               "decided_by": "LLM curator (Claude)"})
            continue
        canon.checked_pmcid(pm)  # pm becomes a path (XML read, cases_open write)
        raw = (xml_dir / f"{pm}.xml").read_bytes()
        try:
            text = canon.canonicalize(raw)
        except canon.UnparseableDocument as e:
            raise SystemExit(f"build: {pm} is unparseable ({e}); fix decisions.json or the XML cache")
        tb = text.encode("utf-8")
        sents = segment(text)
        meta = cands[pm]
        lic = norm_license(meta.get("license"))
        assert d["naranjo_total"] is None or d["naranjo_category"] == category_of(d["naranjo_total"]), (pm, "category/total mismatch")
        # the presentation may not reach into title/abstract or the causality-citing sentences
        pres = sent_ranges(sents, pres_items(d, sents))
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
                "suspect_drug": d["drug"], "adverse_event": d["event"],
                "naranjo_total": d["naranjo_total"], "naranjo_category": d["naranjo_category"],
                "category_source": d.get("category_source", "stated"),  # stated | derived_from_total
                "naranjo_items": d.get("naranjo_items"),  # {"q1": 1, ...} where the authors list them
                "who_umc": d.get("who_umc"),
                "citations": {k: {"ranges": v, "text_sha256": sha256(
                    canon.join_ranges(tb, v).encode("utf-8"))} for k, v in gt.items()},
            },
            "presentation": {"ranges": pres, "text_sha256": sha256(ptxt.encode("utf-8")),
                             "n_bytes": len(ptxt.encode("utf-8"))},
            "curation": {"decided_by": "LLM curator (Claude)", "note": d.get("note", ""),
                         "decision_sentences": {"presentation": d["pres"], "cut": d.get("cut", []),
                                                "trunc": d.get("trunc", []), **d["gt"]}},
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
        "schema": "adj106-benchmark-manifest/1",
        "frozen": True,
        "scoring": {
            "scored_targets": [
                "ground_truth.naranjo_category (definite|probable|possible|doubtful, the authors' own)",
                "ground_truth.naranjo_total (int; the authors' own)",
                "ground_truth.naranjo_items / who_umc where stated (secondary, optional)"],
            "note": "labels are author-assigned and subjective; see README limitations",
        },
        "cutoff_first_publication_date": "2026-07-01",
        "split_rule": "dev if int(sha256(PMCID)[:8],16) % 100 < 30 else test",
        "canonicalizer": {"file": "canon.py", "sha256": sha256((HERE / "canon.py").read_bytes())},
        "segmenter": {"file": "curate.py", "sha256_of_curate_py_at_build": sha256(
            Path(__file__).read_bytes())},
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
    v.add_argument("--width", type=int, default=400)
    v.add_argument("--start", type=int, default=0, help="first sentence index to show")
    v.set_defaults(fn=cmd_view)
    br = sub.add_parser("brief")
    br.add_argument("pmcid")
    br.add_argument("--xml", required=True)
    br.add_argument("--width", type=int, default=260)
    br.add_argument("--short", type=int, default=150)
    br.add_argument("--follow", type=int, default=0, help="also print N sentences after each result")
    br.add_argument("--show", help="comma list of sentence indices / a-b spans to print in full")
    br.set_defaults(fn=cmd_brief)
    b = sub.add_parser("build")
    b.add_argument("--xml", required=True)
    b.add_argument("--candidates", required=True)
    b.set_defaults(fn=cmd_build)
    a = ap.parse_args()
    a.fn(a)

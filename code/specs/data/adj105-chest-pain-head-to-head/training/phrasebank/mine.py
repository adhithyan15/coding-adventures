"""mine.py -- mine labelled sentences from licensed real case reports, deterministically.

    nice -n 19 python3 phrasebank/mine.py --xml-dir <cached pool XML> --out data/phrasebank

THE RULE (repo owner, 2026-12-16).  Every natural-language sentence or phrase in a training set
comes from (a) licensed real text, (b) a permissive open-weights model run locally, or (c) the
owner.  Claude-written prose may not become training text.  This program is how (a) is done: it
*reads* real text and writes down which sentences can be re-used and what they state.  Claude
wrote the code; no sentence in the output was written by Claude.  Every output row carries the
PMCID, DOI and licence of the article it was copied from, the byte span of the sentence in phase
0's canonical text, and the sentence's sha256.

Pipeline, one document at a time
--------------------------------
1. **Admit the document** (each refusal is counted in ``stats.json``):
   the PMCID matches ``PMC[0-9]{1,10}`` (checked before it is used in a path); it is in
   ``TRAIN_POOL.json``; it is not a benchmark or real-tier document (``exclusions.json``); it was
   first published before 2026-07-01; the pool's licence field is ``cc by`` / ``cc by-sa``; the
   pool record carries both ``xml_sha256`` and ``canonical_text_sha256``; the file is at most
   ``MAX_XML_BYTES``; its sha256 equals the pool's; it has no wide-encoding byte order mark, NUL
   byte or ``<!ENTITY``; it parses (a parse error skips the document and is counted); the
   article's *own* ``<license>`` elements, read from the parsed tree, say CC BY / CC BY-SA (URL or
   wording, no NC/ND); and phase 0's canonical text of it has the pool's sha256.
2. **Cut sentences** in case-presentation sections only (``cues.section_ok``), with the bounded
   splitter in ``textutil.py``.
3. **Clean gate** (``clean_reason``): 4-45 words; capital or digit first; full stop last; no
   bracket, citation residue, figure/table reference, URL, e-mail, year or calendar date; balanced
   parentheses; not both genders; no child; no proper noun (a capitalised word, the first word
   included, whose lower-case form is rare in the pool); no rare acronym.
4. **Two classifiers.**  A (``cues.classify``) returns facts with spans or a refusal; B
   (``concepts.predicates``) returns the set of ``(predicate, polarity)``.  The sentence is kept
   only if the two sets of rulebook facts are equal, and every *negated* span of A (including the
   unmapped ones B has no concept for) ends inside one of B's negation windows.
5. **Bank it**: a sentence with facts -> ``fact_sentences``; a sentence that names a test with no
   result -> ``traps``; a sentence with no concept, no negation and no pending word, on which B
   also finds nothing -> ``distractors``.
6. Section headings used by >= 3 admitted documents -> ``headers``; ``full form (ABBR)`` pairs
   defined in >= 2 admitted documents -> ``abbreviations``.
7. Near-duplicates (token-set Jaccard >= 0.8 within one fact signature) are dropped; ids are a
   hash of the content; files are gzip with mtime 0 and no stored name, so a re-run is byte-identical.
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
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
TRAINING = HERE.parent
BENCH = TRAINING.parent
for _p in (HERE, TRAINING, BENCH):
    if str(_p) not in sys.path:
        sys.path.insert(0, str(_p))

import canon  # noqa: E402  (phase 0's canonicaliser: the text every span points into)
import concepts  # noqa: E402  (classifier B)
import cues  # noqa: E402  (classifier A)
import textutil  # noqa: E402

CUTOFF = "2026-07-01"
MAX_XML_BYTES = 8 * 1024 * 1024
MIN_WORDS, MAX_WORDS = 4, 45
MIN_HEADER_DOCS = 3
MIN_ABBR_DOCS = 2
DEDUP_JACCARD = 0.8
PMCID_RE = re.compile(r"PMC[0-9]{1,10}")
POOL_LICENCES = {"cc by", "cc by-sa"}

# ---------------------------------------------------------------------------
# Untrusted XML: refuse before parsing
# ---------------------------------------------------------------------------
_BOMS = (b"\xff\xfe", b"\xfe\xff", b"\x00\x00\xfe\xff", b"\xff\xfe\x00\x00")
_ENTITY = re.compile(rb"<!ENTITY", re.I)


def xml_reject_reason(xml: bytes) -> str | None:
    """Why an XML byte string must not be parsed, or None.

    ``<!ENTITY`` is searched for as ASCII bytes; a UTF-16/32 document would hide it (every
    character two or four bytes wide), so wide encodings are refused first: a UTF-16/32 byte
    order mark, any NUL byte, or a first non-blank byte that is not ``<``.
    """
    if xml.startswith(_BOMS):
        return "wide_encoding_bom"
    if b"\x00" in xml:
        return "nul_byte"
    head = xml[3:] if xml.startswith(b"\xef\xbb\xbf") else xml
    if not head.lstrip(b" \t\r\n").startswith(b"<"):
        return "not_ascii_compatible_start"
    if _ENTITY.search(xml):
        return "entity_declaration"
    return None


# ---------------------------------------------------------------------------
# Licence: the article's own <license> element
# ---------------------------------------------------------------------------
LICENCE_URL = re.compile(r"creativecommons\.org/licenses/(by|by-sa)/[0-9.]{1,5}", re.I)
LICENCE_TEXT = re.compile(r"creative commons attribution(?:[- ]share ?alike)?(?: [0-9.]{1,5})?(?: international)?"
                          r"(?: licen[sc]e| \(cc[- ]by(?:-sa)?\))", re.I)
#: any hyphen a publisher may type: ASCII, soft hyphen, the Unicode hyphens and dashes, minus sign
HYPHEN = "[-\u00ad\u2010\u2011\u2012\u2013\u2014\u2212]"
LICENCE_BAD = re.compile(rf"non{HYPHEN}?\s?commercial|no{HYPHEN}?\s?deriv|\bnc\b|\bnd\b|licenses/by{HYPHEN}n", re.I)
XLINK_HREF = "{http://www.w3.org/1999/xlink}href"
LICENCE_ELEMENT_CHARS = 20_000  # a real licence statement is a few hundred characters
LICENCE_TOTAL_CHARS = 64 * 1024


def licence_ok(text: str | None) -> bool:
    """True only for CC BY / CC BY-SA, stated as a URL or as the licence's own name, with no
    NonCommercial / NoDerivatives wording anywhere in the licence text."""
    if not text or LICENCE_BAD.search(text):
        return False
    return bool(LICENCE_URL.search(text) or LICENCE_TEXT.search(text))


def article_licence(root: ET.Element) -> str:
    """Everything the article says about its licence: every ``<license>`` element's href and text.

    Read from the parsed tree (the document has already passed ``xml_reject_reason``), not by a
    regular expression over the raw bytes: a lazy ``<license ...>.*?</license>`` scan is quadratic on
    a document with many unclosed ``<license`` tags.

    The walk is iterative and bounded: a ``<license>`` inside another ``<license>`` is not visited
    again (its text is already part of the outer one's, and visiting every level of a deep nest would
    copy the same text once per level: quadratic), each element contributes at most
    ``LICENCE_ELEMENT_CHARS`` and the whole result at most ``LICENCE_TOTAL_CHARS``."""
    parts: list[str] = []
    total = 0
    stack = [root]
    while stack and total < LICENCE_TOTAL_CHARS:
        el = stack.pop()
        if isinstance(el.tag, str) and el.tag.rsplit("}", 1)[-1] == "license":
            href = (el.get(XLINK_HREF) or el.get("href") or "")[:LICENCE_ELEMENT_CHARS]
            text = " ".join(_capped_text(el, LICENCE_ELEMENT_CHARS).split())
            for s in (href, text):
                if s and total < LICENCE_TOTAL_CHARS:
                    parts.append(s[:LICENCE_TOTAL_CHARS - total])
                    total += len(parts[-1])
            continue  # never descend: nested <license> elements are inside this one's text already
        stack.extend(reversed(list(el)))
    return " ".join(parts)


def _capped_text(el: ET.Element, cap: int) -> str:
    """``el``'s text in document order (its own tail excluded), stopping after ``cap`` characters.
    Iterative, so a deep nest cannot exhaust the recursion limit the way ``itertext`` can."""
    out: list[str] = []
    n = 0
    stack: list[tuple[ET.Element, bool]] = [(el, False)]
    while stack and n < cap:
        node, is_tail = stack.pop()
        if is_tail:
            s = node.tail
        else:
            s = node.text
            for c in reversed(list(node)):
                stack.append((c, True))
                stack.append((c, False))
        if s:
            out.append(s[:cap - n])
            n += len(out[-1])
    return " ".join(out)


# ---------------------------------------------------------------------------
# Documents
# ---------------------------------------------------------------------------
@dataclass
class Doc:
    pmcid: str
    doi: str | None
    licence: str
    text: str


def sha256_hex(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def load_exclusions(path: Path) -> dict:
    ex = json.loads(path.read_text())
    return {"cutoff": ex["cutoff_first_publication_date"],
            "ids": {k: set(v) for k, v in ex["pmcids"].items()}}


def iter_docs(pool: list[dict], xml_dir: Path, excl: dict, log: collections.Counter):
    """Admitted documents, in PMCID order.  Every refusal is counted under ``doc_refused:<reason>``."""
    for rec in sorted(pool, key=lambda r: r["pmcid"]):
        pm = rec.get("pmcid")
        if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm):
            log["doc_refused:bad_pmcid"] += 1
            continue
        hit = [k for k, ids in sorted(excl["ids"].items()) if pm in ids]
        if hit:
            log[f"doc_refused:excluded_{hit[0]}"] += 1
            continue
        if not rec.get("first_publication_date") or rec["first_publication_date"] >= excl["cutoff"]:
            log["doc_refused:published_on_or_after_cutoff_or_undated"] += 1
            continue
        if rec.get("license") not in POOL_LICENCES:
            log["doc_refused:pool_licence_not_cc_by_or_by_sa"] += 1
            continue
        path = xml_dir / f"{pm}.xml"
        if not path.is_file():
            log["doc_refused:xml_missing"] += 1
            continue
        if path.stat().st_size > MAX_XML_BYTES:
            log["doc_refused:xml_too_large"] += 1
            continue
        if not rec.get("xml_sha256") or not rec.get("canonical_text_sha256"):
            log["doc_refused:pool_record_without_hashes"] += 1  # nothing to pin the bytes to
            continue
        xml = path.read_bytes()
        if sha256_hex(xml) != rec["xml_sha256"]:
            log["doc_refused:xml_sha256_differs_from_pool"] += 1
            continue
        why = xml_reject_reason(xml)
        if why:
            log[f"doc_refused:{why}"] += 1
            continue
        try:
            root = ET.fromstring(xml)
            lic = article_licence(root)
            text = canon.canonicalize(xml) if licence_ok(lic) else ""
        except (ET.ParseError, RecursionError):
            log["doc_refused:xml_parse_error"] += 1  # one bad document is skipped, not fatal
            continue
        if not licence_ok(lic):
            log["doc_refused:article_licence_not_cc_by_or_by_sa"] += 1
            continue
        if sha256_hex(text.encode("utf-8")) != rec["canonical_text_sha256"]:
            log["doc_refused:canonical_text_sha256_differs_from_pool"] += 1
            continue
        log["doc_admitted"] += 1
        yield Doc(pm, rec.get("doi"), rec["license"], text)


def doc_sentences(doc: Doc):
    """(heading, sentence, char_start, char_end) for every sentence of a document.

    Lines starting with ``#`` are headings; lines with `` | `` are table rows (skipped).
    """
    pos = 0
    heading = ""
    for line in doc.text.split("\n"):
        if line.startswith("#"):
            heading = line
        elif line.strip() and " | " not in line:
            for a, b in textutil.split_sentences(line):
                yield heading, line[a:b], pos + a, pos + b
        pos += len(line) + 1


# ---------------------------------------------------------------------------
# Clean gate
# ---------------------------------------------------------------------------
WORD = re.compile(r"[A-Za-z0-9][A-Za-z0-9'’-]{0,40}")
BAD_TOKENS = re.compile(r"[\[\]{}|=@§#*_~^\\]|\bfig(?:ure)?s?\b|\btables?\b|\bsupplement\w{0,8}|\bet al\b|https?:|www\.|"
                        r"\bdoi\b|\bref\.|\bpanel\b|\bvideo\b|\bappendix\b", re.I)
YEAR = re.compile(r"\b(?:19|20)\d\d\b")
_MONTH = (r"(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|June?|July?|Aug(?:ust)?|Sep(?:t(?:ember)?)?"
          r"|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)")
#: a calendar date ("March 3", "3rd of March"): it can identify a patient, and it dates the case
DATE = re.compile(rf"\b{_MONTH}\.?\s{{1,3}}\d{{1,2}}(?:st|nd|rd|th)?\b"
                  rf"|\b\d{{1,2}}(?:st|nd|rd|th)?\s{{1,3}}(?:of\s{{1,3}})?{_MONTH}\b")
#: a numeric date: day/month/year with one separator ("3/14/2025", "14.03.25"; not "5-7/10"), "on 3/14", or month/day
#: with a day 13-31 ("3/14").  Scores ("8/10", "4/5"), blood pressures ("90/60") and GCS ("13/15") do
#: not match: a month is 1-12, and an m/d pair with a day <= 12 is only a date after "on" / "dated".
NUMERIC_DATE = re.compile(r"\b\d{1,2}([/.-])\d{1,2}\1(?:19|20)?\d{2}\b"
                          r"|\b(?:on|dated|since|until)\s\d{1,2}/\d{1,2}\b"
                          r"|(?<![\d/])(?:0?[1-9]|1[0-2])/(?:1[3-9]|2\d|3[01])(?![\d/])")
CITE_GLUE = re.compile(r"[a-z)]\d{1,3}(?:[,–-]\d{1,3}){0,6}(?=[\s.,;]|$)|\.\d{1,3}(?:[,–-]\d{1,3}){0,6}$")
PRON_M = re.compile(r"\b(?:he|his|him|himself)\b", re.I)
PRON_F = re.compile(r"\b(?:she|her|hers|herself)\b", re.I)
SEX_M = re.compile(r"\b(?:man|male|gentleman)\b", re.I)
SEX_F = re.compile(r"\b(?:woman|female|lady)\b", re.I)
CHILD = re.compile(r"\b(?:boy|girl|child|infant|neonate|newborn|toddler|adolescent|teenager|pediatric|paediatric)\b", re.I)

#: filled in by ``main``: lower-case word -> number of admitted documents that use it in lower case
LOWER_DOCS: collections.Counter = collections.Counter()
#: filled in by ``main``: all-caps token -> number of admitted documents that use it
CAPS_DOCS: collections.Counter = collections.Counter()
#: filled in by ``main``: capitalised word -> number of admitted documents that *start a sentence* with it.
#: A sentence-initial "Additionally" is common although "additionally" is rarely written in lower case;
#: a name ("John", "Massachusetts") does not open sentences in five different case reports.
INITIAL_DOCS: collections.Counter = collections.Counter()
#: filled in by ``main``: capitalised word with a capital inside ("McDonald", "O'Brien", "DeBakey",
#: "QTc") -> number of admitted documents that use it.  Rare ones are names; common ones are terms.
MIXED_DOCS: collections.Counter = collections.Counter()


#: a whole token, digits included, so "SaO2" / "HbA1c" stay one token and are not taken for names
NAME_TOKEN = re.compile(r"(?<![A-Za-z0-9'’])[A-Z][A-Za-z0-9'’]{0,40}")


def is_mixed_case_name_shape(w: str) -> bool:
    """A capitalised word with another capital after a lower-case letter or an apostrophe."""
    return bool(re.fullmatch(r"[A-Z](?:[a-z]{1,20}|['’])[A-Z][A-Za-z'’]{0,40}", w)) and any(c.islower() for c in w)


MIN_COMMON_DOCS = 5
MIN_ACRONYM_DOCS = 3


#: a parenthesis that only points at a figure, table or video ("(Figure )", "(Fig. 2A)", "(see Table )"), or
#: an empty one left where the canonicaliser dropped a citation.  It is *deleted* (with the space before
#: it); nothing is ever inserted.  The deleted character ranges are stored on the row (``deleted``).
POINTER = re.compile(r" ?\((?:(?:see|as shown in)\s)?(?:(?:Supplementary\s)?(?:Fig(?:ure)?s?\.?|Tables?|Videos?)"
                     r"(?:\s{0,2}[A-Za-z0-9]{1,4}(?:\s?[,–-]\s?[A-Za-z0-9]{1,4}){0,4})?"
                     r"(?:\s{0,2}[—–-]\s{0,2}[A-Za-z0-9 ]{1,40})?\s{0,2})?\)")


def strip_pointers(s: str) -> tuple[str, list[list[int]]]:
    """(sentence without figure/table pointers, deleted [start, end) ranges in the original)."""
    out, cut, pos = [], [], 0
    for m in POINTER.finditer(s):
        out.append(s[pos:m.start()])
        cut.append([m.start(), m.end()])
        pos = m.end()
    out.append(s[pos:])
    return "".join(out), cut


def gender_of(s: str) -> str | None:
    m = bool(PRON_M.search(s) or SEX_M.search(s))
    f = bool(PRON_F.search(s) or SEX_F.search(s))
    return "both" if m and f else "m" if m else "f" if f else None


def clean_reason(s: str) -> str | None:
    """Why a sentence cannot be re-used at all, or None."""
    words = WORD.findall(s)
    if not (MIN_WORDS <= len(words) <= MAX_WORDS):
        return "length"
    if not (s[0].isupper() or s[0].isdigit()) or not s.endswith(".") or s.endswith(".."):
        return "not_a_full_sentence"
    if BAD_TOKENS.search(s):
        return "bad_token"
    if YEAR.search(s):
        return "year"
    if CITE_GLUE.search(s) or re.search(r"\s[.,;:]|\(\s{0,2}\)", s):
        return "citation_residue"  # "shown in ." / "( )": a pointer the canonicaliser emptied
    if s.count("(") != s.count(")"):
        return "unbalanced_parenthesis"
    if re.search(r"[a-z]{2}\. [A-Z]", s):
        return "two_sentences_glued"  # the splitter kept a stop after an abbreviation-like word
    if gender_of(s) == "both":
        return "both_genders"
    if CHILD.search(s):
        return "child"
    if DATE.search(s) or NUMERIC_DATE.search(s):
        return "date"
    for i, m in enumerate(re.finditer(r"[A-Za-z][A-Za-z'’]{0,40}", s)):
        w = m.group(0)  # hyphens split words: "T-wave" is "T" + "wave", "Q-waves" is "Q" + "waves"
        # the first word too: a sentence-initial capital does not make "John" or "Massachusetts" common.
        # A first word is common if many documents use it in lower case ("The") or open a sentence with it
        # ("Additionally"); any later capitalised word must be common in lower case.
        if len(w) > 1 and w[0].isupper() and w[1:].islower() and LOWER_DOCS[w.lower()] < MIN_COMMON_DOCS \
                and (i > 0 or INITIAL_DOCS[w] < MIN_COMMON_DOCS):
            return "proper_noun"
        if len(w) >= 2 and w.isupper() and CAPS_DOCS[w] < MIN_ACRONYM_DOCS:
            return "rare_acronym"
    for w in NAME_TOKEN.findall(s):
        if is_mixed_case_name_shape(w) and MIXED_DOCS[w] < MIN_COMMON_DOCS:
            return "proper_noun"  # "McDonald", "O'Brien", "DeBakey" (a capital inside the word)
    return None


def count_vocabulary(docs: list[Doc]) -> None:
    LOWER_DOCS.clear()
    CAPS_DOCS.clear()
    INITIAL_DOCS.clear()
    MIXED_DOCS.clear()
    for d in docs:
        INITIAL_DOCS.update(set(re.findall(r"(?:^|(?<=[.!?] ))([A-Z][a-z'’]{1,40})\b", d.text, re.M)))
        MIXED_DOCS.update({w for w in NAME_TOKEN.findall(d.text) if is_mixed_case_name_shape(w)})
        LOWER_DOCS.update(set(re.findall(r"(?<![A-Za-z])[a-z][a-z'’]{0,40}", d.text)))
        CAPS_DOCS.update(set(re.findall(r"\b[A-Z]{2,8}\b", d.text)))


# ---------------------------------------------------------------------------
# The two classifiers, and their agreement
# ---------------------------------------------------------------------------
def a_facts(r: cues.Reading) -> set[tuple[str, str]]:
    return {(f.predicate, f.polarity) for f in r.facts if f.predicate != "unmapped"}


#: what happened *after* presentation (treatment decisions, the hospital course, the outcome).  A
#: presentation note must not carry it: such sentences give away the work-up and the answer even
#: when they name no diagnosis.  Applies to every bank sentence.
COURSE = re.compile(r"\b(?:follow-?up|discharg\w{0,4}|resolv\w{0,3}|resolution|improv\w{0,6}|recover\w{0,4}|"
                    r"controlled|confirm\w{0,4}|deemed|strateg\w{0,3}|management|postoperativ\w{0,2}|surg\w{0,6}|"
                    r"underwent|undergo\w{0,3}|procedur\w{0,2}|operat\w{0,6}|incision|subsequently|eventually|finally|"
                    r"thereafter|afterwards?|later|day \d{1,3}|uncomplicated|uneventful|complications?|benign|malignan\w{0,3}|"
                    r"likelihood|considered|syndrome|cancer|carcinoma|chemotherap\w{0,3}|transferr?\w{0,3}|rehabilitat\w{0,5}|"
                    r"cmr|gadolinium|enhancement|scintigra\w{0,4}|spect|perfusion|nuclear|tracer|biops\w{0,3}|"
                    r"endoscop\w{0,3}|histolog\w{0,4}|patholog\w{0,4}|ruled? out|attributed)\b",
                    re.I)
#: a distractor stands in for the small talk of a presentation note, so on top of COURSE it must not
#: name a treatment, a procedure, an imaging or echo finding or an anatomical lesion, and it must
#: not be the authors speaking ("we").
DISTRACTOR_BAD = re.compile(r"\b(?:administ\w{0,6}|prescri\w{0,6}|discontinu\w{0,4}|therap\w{0,4}|treat\w{0,6}|cpr|"
                            r"infusions?|mg|admitted|hospital stay|hospitali[sz]\w{0,6}|intensive care|icu|graft\w{0,2}|"
                            r"implant\w{0,6}|initiat\w{0,4}|started|ablation|valve|pacemaker|defibrillator|drain\w{0,4}|"
                            r"lesions?|mass|tumou?r|nodules?|collaterals?|ostium|artery|arteries|ventric\w{0,5}|atri(?:al|um)|"
                            r"ejection|systolic|diastolic|annular|wall motion|\w{0,6}kinesi\w{0,2}|echo\w{0,12}|coronary|"
                            r"aort\w{0,3}|pulmonary|we|our|us|ttes?|tees?|surveillance|taper\w{0,3}|received|given|added|anesthe\w{0,5}|"
                            r"anaesthe\w{0,5}|transfus\w{0,4}|managed|intravenous\w{0,2}|oral|orally|tablets?|doses?|"
                            r"medications?|\w{0,12}scop\w{0,3}|tissue|specimens?|samples?|findings?|revealed|showed|shows|"
                            r"demonstrat\w{0,4}|evidence|pattern|noted|found|measur\w{0,4}|levels?|count|results?|"
                            r"allerg\w{0,3}|steroids?|statin|aspirin|\w{1,12}(?:ine|ol|il|in|ide|one|ate)s? (?:was|were))\b",
                            re.I)
#: distractors come from the opening sentences of a case-presentation section: further in, the
#: text is the work-up and the hospital course
DISTRACTOR_MAX_INDEX = 8


def judge(s: str, index: int = 0) -> tuple[str, cues.Reading | None, str | None]:
    """(bank kind, A's reading, refusal reason).  kind is fact | trap | distractor | refused.
    ``index`` is the sentence's position in its section (distractors come from the opening only)."""
    if COURSE.search(s):
        return "refused", None, "hospital_course_or_outcome"
    r = cues.classify(s)
    if r.reject:
        return "refused", None, "A:" + r.reject
    b = concepts.predicates(s)
    a = a_facts(r)
    if a != b:
        return "refused", None, "A_B_disagree"
    if r.trap:
        return "trap", r, None
    if not r.facts:
        if DISTRACTOR_BAD.search(s):
            return "refused", None, "distractor_names_treatment_result_anatomy_or_authors"
        if index >= DISTRACTOR_MAX_INDEX:
            return "refused", None, "distractor_beyond_the_opening_of_its_section"
        return "distractor", r, None
    neg = concepts.negated_char_ranges(s)
    for f in r.facts:
        if f.polarity == "negated" or f.predicate == cues.DENIED_ST:
            # the last word of the span must be inside one of B's negation windows ("non-smoker",
            # "non-radiating" and "was not pleuritic" are lexical negations: B reads the word itself)
            last = list(re.finditer(r"[A-Za-z0-9]+", s[f.start:f.end]))
            if not last:
                return "refused", None, "empty_span"
            a0 = f.start + last[-1].start()
            if f.rule.startswith("neg_scope") and not any(x <= a0 < y for x, y in neg):
                return "refused", None, "B_does_not_read_the_denial"
    return "fact", r, None


# ---------------------------------------------------------------------------
# Rows
# ---------------------------------------------------------------------------
def src_block(doc: Doc, sent: str, a: int, b: int) -> dict:
    """Where a sentence came from.  ``sent`` is the sentence exactly as the article prints it
    (``doc.text[a:b]``), *before* any pointer deletion; its sha256 and byte span identify it."""
    if doc.text[a:b] != sent:
        raise ValueError("source span does not hold the sentence")
    bs, be = textutil.char_to_byte_offsets(doc.text, [(a, b)])[0]
    return {"corpus": "adj105_train_pool_epmc", "pmcid": doc.pmcid, "doi": doc.doi, "licence": doc.licence,
            "canonical_text_sha256": sha256_hex(doc.text.encode("utf-8")), "byte_start": bs, "byte_end": be,
            "sentence_sha256": sha256_hex(sent.encode("utf-8"))}


def with_edits(row: dict, orig: str, cut: list[list[int]]) -> dict:
    if cut:
        row["original"] = orig
        row["deleted"] = cut
    return row


def fact_row(doc: Doc, s: str, a: int, b: int, r: cues.Reading, orig: str) -> dict:
    facts = []
    for f in sorted(r.facts, key=lambda f: (f.start, f.end, f.predicate)):
        d = {"predicate": f.predicate, "polarity": f.polarity, "start": f.start, "end": f.end, "rule": f.rule}
        if f.kind:
            d["kind"] = f.kind
        facts.append(d)
    age = next((f.age for f in r.facts if f.age is not None), None)
    return {"kind": "fact", "text": s, "facts": facts, "gender": gender_of(s), "age": age,
            "source": src_block(doc, orig, a, b), "method": "cue_grammar_A_and_token_window_B_agree"}


def plain_row(kind: str, doc: Doc, s: str, a: int, b: int, orig: str) -> dict:
    method = {"trap": "names_a_test_with_no_result_A_and_B_find_no_fact",
              "distractor": "no_chest_pain_concept_no_negation_A_and_B_find_no_fact"}[kind]
    return {"kind": kind, "text": s, "facts": [], "gender": gender_of(s), "age": None,
            "source": src_block(doc, orig, a, b), "method": method}


def signature(row: dict) -> tuple:
    return tuple(sorted({(f["predicate"], f["polarity"]) for f in row["facts"]}))


def dedup_key(s: str) -> frozenset[str]:
    return frozenset(re.sub(r"\d+", "#", w.lower()) for w in WORD.findall(s))


def jaccard(a: frozenset[str], b: frozenset[str]) -> float:
    return len(a & b) / len(a | b) if a | b else 1.0


def dedup(rows: list[dict]) -> tuple[list[dict], int]:
    """Drop exact and near duplicates within one (kind, fact signature) group, in sentence-sha order,
    so the result does not depend on the order documents were read in."""
    kept, dropped = [], 0
    groups: dict = collections.defaultdict(list)
    for r in sorted(rows, key=lambda r: (r["source"]["sentence_sha256"], r["source"]["pmcid"])):
        groups[(r["kind"], signature(r))].append(r)
    for _, rs in sorted(groups.items(), key=lambda kv: str(kv[0])):
        keys: list[frozenset[str]] = []
        for r in rs:
            k = dedup_key(r["text"])
            if any(jaccard(k, o) >= DEDUP_JACCARD for o in keys):
                dropped += 1
                continue
            keys.append(k)
            kept.append(r)
    return kept, dropped


def stamp_ids(rows: list[dict], prefix: str, key) -> list[dict]:
    for r in rows:
        r["id"] = f"{prefix}-" + sha256_hex(key(r).encode("utf-8"))[:12]
    ids = [r["id"] for r in rows]
    if len(ids) != len(set(ids)):
        raise SystemExit(f"id collision in {prefix}")
    return sorted(rows, key=lambda r: r["id"])


def mine_headers(docs: list[Doc]) -> list[dict]:
    """Case-presentation headings (``cues.section_ok``) that at least MIN_HEADER_DOCS documents use,
    stored exactly as the most common spelling prints them (numbering stripped)."""
    seen: dict[str, dict[str, set[str]]] = collections.defaultdict(lambda: collections.defaultdict(set))
    for d in docs:
        for line in d.text.split("\n"):
            if not line.startswith("#") or not cues.section_ok(line):
                continue
            h = re.sub(r"^#{1,6}\s{0,3}(?:\d{1,2}(?:\.\d{1,2}){0,3}\.?\s{1,3})?", "", line).strip()
            if 1 <= len(h.split()) <= 4 and re.fullmatch(r"[A-Z][A-Za-z ]{0,60}", h) and h.lower() != "abstract":
                seen[h.lower()][h].add(d.pmcid)
    rows = []
    for low, spellings in sorted(seen.items()):
        ids = set().union(*spellings.values())
        if len(ids) < MIN_HEADER_DOCS:
            continue
        text = max(sorted(spellings), key=lambda sp: len(spellings[sp]))
        rows.append({"kind": "header", "text": text, "n_docs": len(ids), "pmcids": sorted(ids)[:5],
                     "method": "case_presentation_heading_in_real_text"})
    return stamp_ids(rows, "hd", lambda r: r["text"])


def mine_abbreviations(docs: list[Doc]) -> list[dict]:
    """``full form (ABBR)`` defined in at least MIN_ABBR_DOCS documents; the abbreviation's letters
    must be an in-order subsequence of the full form starting with its first letter."""
    rx = re.compile(r"\b([a-z][a-z-]{1,30}(?: [a-z][a-z-]{1,30}){0,3}) \(([A-Z][A-Za-z]{1,5})\)")
    seen: dict[tuple[str, str], set[str]] = collections.defaultdict(set)
    for d in docs:
        for m in rx.finditer(d.text):
            full, ab = m.group(1), m.group(2)
            # shortest suffix of the captured words that still explains the abbreviation
            words = full.split()
            for k in range(len(words)):
                cand = " ".join(words[k:])
                letters = iter(cand.replace(" ", "").replace("-", ""))
                if cand[0] == ab[0].lower() and all(c in letters for c in ab.lower()):
                    # a plural full form for a singular abbreviation would change the number of the noun
                    if len(cand) > len(ab) + 2 and not (cand.endswith("s") and not ab.endswith("s")):
                        seen[(cand, ab)].add(d.pmcid)
                    break
    rows = [{"kind": "abbreviation", "full": full, "abbr": ab, "n_docs": len(ids), "pmcids": sorted(ids)[:5],
             "method": "abbreviation_defined_in_real_text"}
            for (full, ab), ids in sorted(seen.items()) if len(ids) >= MIN_ABBR_DOCS]
    return stamp_ids(rows, "ab", lambda r: r["full"] + "|" + r["abbr"])


def write_jsonl_gz(path: Path, rows: list[dict]) -> str:
    path.parent.mkdir(parents=True, exist_ok=True)
    blob = b"".join((json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n").encode("utf-8") for r in rows)
    # mtime=0 and an empty stored filename keep the compressed bytes independent of time and path.
    with open(path, "wb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as gz:
        gz.write(blob)
    return sha256_hex(blob)


# ---------------------------------------------------------------------------
def mine(pool: list[dict], xml_dir: Path, excl: dict, extra_xml: list[str]) -> tuple[dict[str, list[dict]], dict]:
    log: collections.Counter = collections.Counter()
    for name in extra_xml:
        log["xml_not_in_pool_not_read"] += 1
    docs = list(iter_docs(pool, xml_dir, excl, log))
    count_vocabulary(docs)
    rows: list[dict] = []
    for d in docs:
        position: collections.Counter = collections.Counter()
        for heading, orig, a, b in doc_sentences(d):
            index = position[heading]
            position[heading] += 1
            if not cues.section_ok(heading):
                log["sentence_refused:section_not_case_presentation"] += 1
                continue
            s, cut = strip_pointers(orig)
            why = clean_reason(s)
            if why:
                log[f"sentence_refused:{why}"] += 1
                continue
            kind, r, why = judge(s, index)
            if kind == "refused":
                log[f"sentence_refused:{why}"] += 1
                continue
            log[f"sentence_kept:{kind}"] += 1
            log["sentence_edited:pointer_deleted"] += bool(cut)
            row = fact_row(d, s, a, b, r, orig) if kind == "fact" else plain_row(kind, d, s, a, b, orig)
            rows.append(with_edits(row, orig, cut))
    rows, dropped = dedup(rows)
    log["near_duplicates_dropped"] = dropped
    banks = {}
    for kind, prefix in (("fact", "fs"), ("trap", "tr"), ("distractor", "ds")):
        sel = [r for r in rows if r["kind"] == kind]
        banks[kind] = stamp_ids(sel, prefix, lambda r: r["kind"] + "|" + r["source"]["pmcid"] + "|" + r["text"])
    banks["header"] = mine_headers(docs)
    banks["abbreviation"] = mine_abbreviations(docs)
    return banks, {"log": dict(sorted(log.items())), "admitted_pmcids": [d.pmcid for d in docs]}


FILES = {"fact": "fact_sentences.jsonl.gz", "trap": "traps.jsonl.gz", "distractor": "distractors.jsonl.gz",
         "header": "headers.jsonl.gz", "abbreviation": "abbreviations.jsonl.gz"}


def coverage(facts: list[dict], predicates: list[str]) -> dict:
    """Mined sentences per (predicate, polarity), and the cells with none or fewer than 3."""
    c: collections.Counter = collections.Counter()
    for r in facts:
        for f in r["facts"]:
            k = f"{f['predicate']}|{f['polarity']}" + (f"|{f['kind']}" if f.get("kind") else "")
            c[k] += 1
    cells = [f"{p}|{pol}" for p in predicates for pol in ("present", "negated")]
    return {"sentences_per_cell": dict(sorted(c.items())),
            "uncovered": [k for k in cells if not c[k]],
            "thin_lt3": [k for k in cells if 0 < c[k] < 3]}


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--xml-dir", required=True, help="cached Europe PMC XML of the phase-0 training pool")
    ap.add_argument("--pool", default=str(BENCH / "TRAIN_POOL.json"))
    ap.add_argument("--exclusions", default=str(HERE / "exclusions.json"))
    ap.add_argument("--out", default=str(TRAINING / "data" / "phrasebank"))
    a = ap.parse_args()
    from common import PREDICATES

    pool = json.loads(Path(a.pool).read_text())["records"]
    xml_dir = Path(a.xml_dir)
    pool_ids = {r["pmcid"] for r in pool}
    extra = sorted(p.name for p in xml_dir.glob("*.xml") if p.stem not in pool_ids)
    banks, info = mine(pool, xml_dir, load_exclusions(Path(a.exclusions)), extra)
    out = Path(a.out)
    shas = {FILES[k]: write_jsonl_gz(out / FILES[k], rows) for k, rows in banks.items()}
    excl_raw = Path(a.exclusions).read_bytes()
    stats = {
        "generator": "adj105-phrasebank-mine-v1",
        "pool_sha256": sha256_hex(Path(a.pool).read_bytes()),
        "exclusions_sha256": sha256_hex(excl_raw),
        "xml_not_in_pool_not_read": extra,
        "log": info["log"],
        "documents_admitted": len(info["admitted_pmcids"]),
        "documents_contributing": len({r["source"]["pmcid"] for k in ("fact", "trap", "distractor") for r in banks[k]}),
        "bank_sizes": {FILES[k]: len(rows) for k, rows in banks.items()},
        "files_sha256_uncompressed": shas,
        "coverage": coverage(banks["fact"], PREDICATES),
        "scripts_sha256": {p.name: sha256_hex(p.read_bytes()) for p in sorted(HERE.glob("*.py"))},
    }
    (out / "stats.json").write_text(json.dumps(stats, indent=1, sort_keys=True) + "\n")
    print(json.dumps({"bank_sizes": stats["bank_sizes"], "uncovered": stats["coverage"]["uncovered"],
                      "thin_lt3": stats["coverage"]["thin_lt3"]}, indent=1))


if __name__ == "__main__":
    main()

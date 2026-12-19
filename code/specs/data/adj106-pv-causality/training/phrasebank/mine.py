"""mine.py -- mine slot patterns from licensed real text, deterministically, with provenance.

    nice -n 19 python3 phrasebank/mine.py --epmc-dir <raw/epmc> --multicare raw/multicare/cases_filtered.jsonl.gz \
        --out data/phrasebank

THE RULE (repo owner, 2026-12-16).  Every natural-language sentence or phrase that ends up in a
training set must come from (a) licensed real text, (b) an open-weights model whose licence
permits training on its outputs, or (c) the repo owner.  Claude-written prose may not become
training text.  This program is how (a) is done: it *reads* real text and writes down which
parts of it can be re-used and what they mean.  Claude wrote the code below; no sentence in the
output was written by Claude.

Sources (train splits only; nothing here reads a validation or test document):

* ``phee``         -- PHEE (MIT) train split: human-labelled spans (drug, event, dose, route, ...).
* ``real_naranjo`` -- the committed real tier, train split: CC BY case reports whose own table
                      labels the Naranjo items (used both for its narrative sentences and as a
                      table-verified cross-check of the cue grammar).
* ``epmc``         -- the Europe PMC XML cache the real tier was built from (the 500-odd candidates
                      that print no item table): CC BY / CC BY-SA case reports.
* ``multicare``    -- MultiCaRe case narratives (OpenMed, CC BY 4.0 compilation), filtered per
                      article to CC BY / CC BY-SA by ``fetch_multicare.py``.

Exclusions, logged in ``stats.json``: benchmark PMCIDs (ADJ106 and ADJ105, ``exclusions.json``);
documents first published on or after 2026-07-01; documents whose own licence is not CC BY / CC BY-SA;
documents not in the *train* split (same sha256 rule the real tier uses); non-case-reports.

How a pattern gets its label
----------------------------
* **Labelled spans (PHEE).**  The labels are the human annotators'.  Each labelled entity span is
  replaced by a typed slot (``{DRUG}``, ``{AE}``, ``{DOSE}``, ...), the surrounding real words are
  kept, and the link trigger ("induced", "associated") is kept and marked ``[[link|induced]]``.
* **Unlabelled narrative sentences.**  The item value comes from a written cue grammar
  (``cues.py``, classifier A) and must be *confirmed by an independent second classifier*
  (``llm_synth/ls_checks.classify_item``, classifier B, written for a different purpose).  A sentence
  on which they disagree, or where A fires on more than one item, is not kept; the reason is
  counted.  In ``real_naranjo`` documents the authors' own item table is a third, human-verified
  vote: a sentence whose cue value contradicts the table is dropped, one that agrees is marked
  ``table_corroborated``.
* The *only* edit made to a real sentence is replacing the names of drugs and adverse events (found
  by a lexicon built from PHEE's labelled spans) with slots, and only when the sentence names at
  most one drug (the document's suspect drug) and at most one event.

Provenance of every pattern: corpus, document id, licence, byte span of the original sentence in
the stored text, sha256 of that sentence, derived label, rule ids, method.
"""

from __future__ import annotations

import argparse
import collections
import gzip
import itertools
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TRAINING = HERE.parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(TRAINING))
sys.path.insert(0, str(TRAINING / "llm_synth"))
sys.path.insert(0, str(TRAINING.parent / "rulebook"))

import canon  # noqa: E402
import canon_tables  # noqa: E402
import cues  # noqa: E402  (classifier A)
import ls_checks  # noqa: E402  (classifier B)
import naranjo  # noqa: E402
import textutil  # noqa: E402
from common import PMCID_RE, DataError, char_to_byte_offsets, dumps, sha256_hex, xml_reject_reason  # noqa: E402
from extract_real import case_typed, licence_ok  # noqa: E402

CUTOFF = "2026-07-01"
MAX_TOKENS = 42
MIN_TOKENS = 5

# ---------------------------------------------------------------------------
# Residual-entity filters: what must NOT be left in a pattern after the slots are cut out.
# ---------------------------------------------------------------------------
DOSE_RE = re.compile(r"\d[\d.,]*\s*(?:mg|g|mcg|µg|μg|ug|ml|units?|iu|meq|mmol/kg)(?!/(?:dl|l|ml)\b)", re.I)
AGE_RE = re.compile(r"\b\d{1,3}[- ](?:year|yr|month|week|day)s?[- ]?(?:old)?\b|\bage[sd]?\b\s*\d|\byears? of age\b|\b(?:19|20)\d\d\b", re.I)
BAD_TOKENS = re.compile(r"\[|\]|\{|\}|\bfig(?:ure)?s?\b|\btables?\b|\bsupplement\w*|\bet al\b|https?:|www\.|@|\bdoi\b|§|\bref\.", re.I)
#: medical-looking words that would be *unlabelled* entity mentions if left in a pattern
ENTITY_SUFFIX = re.compile(
    r"\w{3,}(?:itis|aemia|emia|osis|opathy|pathy|penia|oma|algia|rrh[eo]a|uria|oedema|edema|ectomy|plegia|mab|nib|pril|sartan|olol|"
    r"statin|cillin|mycin|azole|vir|parin|platin|oxetine|pam|lam|barbital|profen|dronate|gliptin|glutide|floxacin|cycline|"
    r"oxacin|thiazide|tidine|prazole|dipine|setron|triptan|vudine|cef\w+|cept)\b", re.I)
PRON_M = re.compile(r"\b(?:he|his|him|himself)\b", re.I)
PRON_F = re.compile(r"\b(?:she|her|hers|herself)\b", re.I)
SEXWORD = re.compile(r"\b(?:man|woman|male|female|boy|girl|gentleman|lady)\b", re.I)
LAB_RE = re.compile(r"\b(?:creatinine|haemoglobin|hemoglobin|white (?:blood )?cell|leukocyte|platelet|c-reactive|crp|esr|"
                    r"bilirubin|sodium|potassium|glucose|urea|albumin|eosinophil\w*|neutrophil\w*|lymphocyte\w*|blood (?:count|pressure)|"
                    r"heart rate|temperature|oxygen saturation|serum|urinalysis|laboratory)\b", re.I)
OTHERDRUG_CUE = re.compile(r"\b(?:also\s+(?:taking|receiving|on|treated\s+with|prescribed)|concomitant\s+(?:use|medications?|treatment)|"
                           r"(?:was|were|had\s+been)\s+(?:taking|receiving|treated\s+with|prescribed|on)|medications?\s+(?:included|were|was)|"
                           r"home\s+medications?)\b", re.I)
PATIENTISH = re.compile(r"\b(?:patient|he|she|his|her|the\s+(?:child|boy|girl|man|woman))\b", re.I)

ITEM_PREDS = [pred for _, pred, _ in naranjo.ITEMS]


# ---------------------------------------------------------------------------
# Small helpers
# ---------------------------------------------------------------------------
def read_jsonl_gz(path: Path):
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        for line in fh:
            yield json.loads(line)


def write_jsonl_gz(path: Path, rows: list[dict]) -> str:
    path.parent.mkdir(parents=True, exist_ok=True)
    blob = b"".join((dumps(r) + "\n").encode("utf-8") for r in rows)
    with gzip.GzipFile(path, "wb", mtime=0) as gz:
        gz.write(blob)
    return sha256_hex(blob)


def split_of(pmcid: str) -> str:
    """Same rule as the real tier (extract_real.py): 15% test, 15% validation, 70% train."""
    h = int(sha256_hex(f"adj106-split:{pmcid}".encode())[:8], 16) % 100
    return "test" if h < 15 else "validation" if h < 30 else "train"


def tokens_of(s: str) -> list[str]:
    return re.findall(r"[A-Za-z0-9'-]+", s)


def dedup_key(pattern: str) -> frozenset[str]:
    """Token set of a pattern with digits collapsed, for near-duplicate detection."""
    return frozenset(re.sub(r"\d+", "#", t.lower()) for t in tokens_of(pattern))


def jaccard(a: frozenset[str], b: frozenset[str]) -> float:
    return len(a & b) / len(a | b) if a | b else 1.0


# ---------------------------------------------------------------------------
# Lexicons from PHEE's labelled spans
# ---------------------------------------------------------------------------
class Lexicon:
    """Drug and adverse-event strings from PHEE train, filtered by *precision*.

    An entry is kept only if, in the PHEE train text, it is labelled at least half of the times
    it occurs as a whole word.  That drops common words that happen to be somebody's adverse
    event ("pain", "death") from the slot matcher, so ordinary prose is not slotted by mistake.
    """

    def __init__(self, phee_train: list[dict]):
        drug: collections.Counter = collections.Counter()
        ae: collections.Counter = collections.Counter()
        texts = [r["text"] for r in phee_train]
        low_all = "\n".join(t.lower() for t in texts)
        cand_caps: set[str] = set()
        lowset = set(re.findall(r"(?<![A-Za-z'-])[a-z][a-z'-]+", "\n".join(r["text"] for r in phee_train)))
        for r in phee_train:
            raw = r["text"].encode("utf-8")
            for f in r["facts"]:
                q = f["quote"].strip().lower()
                if f["predicate"] == "drug_mention":
                    drug[q] += 1
                elif f["predicate"] == "ae_mention":
                    ae[re.sub(r"^(?:an?|the)\s+", "", q)] += 1
                if f["predicate"] in ("drug_mention", "ae_mention", "subject_disorder") and f["byte_start"] > 0:
                    for w in re.findall(r"[A-Za-z][A-Za-z'-]+", raw[f["byte_start"]:f["byte_end"]].decode()):
                        if w[0].isupper() and w[1:].islower():
                            cand_caps.add(w)
        self.keep_caps: set[str] = {w for w in cand_caps if w.lower() not in lowset}
        self.drugs = self._precision_filter(drug, low_all)
        self.aes = self._precision_filter(ae, low_all)
        both = set(self.drugs) & set(self.aes)
        for w in both:  # a string that is both a drug and an event somewhere: ambiguous, slot neither
            del self.drugs[w], self.aes[w]
        self._drug_rx = self._compile(self.drugs)
        self._ae_rx = self._compile(self.aes)

    @staticmethod
    def _precision_filter(counter: collections.Counter, low_all: str) -> dict[str, int]:
        kept = {}
        for term, n in counter.items():
            if len(term) < 4 or len(term) > 60 or re.search(r"\d", term) and len(term) < 6:
                continue
            occ = len(re.findall(r"(?<![\w-])" + re.escape(term) + r"(?![\w-])", low_all))
            if occ and n / occ >= 0.5:
                kept[term] = n
        return kept

    @staticmethod
    def _compile(terms: dict[str, int]) -> re.Pattern | None:
        if not terms:
            return None
        alts = sorted(terms, key=lambda t: (-len(t), t))
        return re.compile(r"(?<![\w-])(?:" + "|".join(re.escape(t) for t in alts) + r")(?![\w-])", re.I)

    def find(self, sentence: str) -> tuple[list[tuple[int, int, str]], list[tuple[int, int, str]]]:
        """(drug mentions, event mentions) as (start, end, lowercase text); overlaps resolved
        longest-first, and an event hit inside a drug hit (or the reverse) is discarded."""
        d = [(m.start(), m.end(), m.group(0).lower()) for m in self._drug_rx.finditer(sentence)] if self._drug_rx else []
        e = [(m.start(), m.end(), m.group(0).lower()) for m in self._ae_rx.finditer(sentence)] if self._ae_rx else []
        e = [x for x in e if not any(x[0] < y[1] and y[0] < x[1] for y in d)]
        d = [x for x in d if not any(x[0] < y[1] and y[0] < x[1] for y in e)]
        return d, e

    def has_entity_word(self, text: str) -> bool:
        d, e = self.find(text)
        return bool(d or e)


# ---------------------------------------------------------------------------
# Documents
# ---------------------------------------------------------------------------
class Doc:
    __slots__ = ("corpus", "doc_id", "licence", "text", "title", "table", "extra")

    def __init__(self, corpus, doc_id, licence, text, title, table=None, extra=None):
        self.corpus, self.doc_id, self.licence, self.text, self.title = corpus, doc_id, licence, text, title
        self.table = table or {}  # predicate -> set of values stated by the authors' own table
        self.extra = extra or {}


def load_exclusions() -> dict[str, set[str]]:
    d = json.loads((HERE / "exclusions.json").read_text())
    return {k: set(v) for k, v in d["pmcids"].items()}


def iter_real_docs(data_dir: Path, excl: dict[str, set[str]], log: collections.Counter):
    """The committed real tier, train split only."""
    for r in read_jsonl_gz(data_dir / "real_naranjo.jsonl.gz"):
        pm = r["provenance"]["pmcid"]
        log["real_naranjo:documents"] += 1
        if r["split"] != "train":
            log["real_naranjo:not_train_split"] += 1
            continue
        if _excluded(pm, r["provenance"].get("firstPublicationDate"), excl, log, "real_naranjo"):
            continue
        if not licence_ok(r["provenance"].get("licence_text")):
            log["real_naranjo:licence_rejected"] += 1
            continue
        table: dict[str, set[str]] = {}
        for f in r["facts"]:
            table.setdefault(f["predicate"], set()).add(f["value"])
        log["real_naranjo:admitted"] += 1
        yield Doc("real_naranjo", pm, "CC BY/CC BY-SA (per-document <license>)", r["text"],
                  r["provenance"].get("title"), table, {"first_publication_date": r["provenance"].get("firstPublicationDate")})


def _excluded(pm: str, date: str | None, excl: dict[str, set[str]], log: collections.Counter, corpus: str) -> bool:
    if pm in excl["adj106"]:
        log[f"{corpus}:excluded_adj106_benchmark"] += 1
        return True
    if pm in excl["adj105"]:
        log[f"{corpus}:excluded_adj105_benchmark"] += 1
        return True
    if date is not None and not date < CUTOFF:
        log[f"{corpus}:excluded_published_on_or_after_{CUTOFF}"] += 1
        return True
    return False


def iter_epmc_docs(epmc_dir: Path, real_ids: set[str], excl: dict[str, set[str]], log: collections.Counter):
    """Europe PMC XML candidates that are *not* in the real tier (those come from the tier itself).

    The licence is read from the XML's own ``<license>`` element per document; an NC/ND document
    is dropped; the case-report test and the train-split rule are the real tier's.
    """
    index = json.loads((epmc_dir / "index.json").read_text())["candidates"]
    for pm in sorted(index):
        meta = index[pm]
        log["epmc:candidates"] += 1
        path = epmc_dir / f"{pm}.xml"
        if not PMCID_RE.fullmatch(pm) or not path.exists():
            log["epmc:no_xml"] += 1
            continue
        if pm in real_ids:
            log["epmc:already_real_tier"] += 1
            continue
        if _excluded(pm, meta.get("firstPublicationDate") or "9999", excl, log, "epmc"):
            continue
        if split_of(pm) != "train":
            log["epmc:not_train_split"] += 1
            continue
        if case_typed(meta) is None:
            log["epmc:not_case_report"] += 1
            continue
        xml = path.read_bytes()
        if xml_reject_reason(xml):
            log["epmc:xml_rejected"] += 1
            continue
        try:
            lic = canon.license_of(xml)
            text = canon_tables.canonicalize(xml)
        except Exception:  # noqa: BLE001  (malformed XML: this document only)
            log["epmc:xml_parse_error"] += 1
            continue
        if not licence_ok(lic):
            log["epmc:licence_rejected_nc_nd_or_missing"] += 1
            continue
        log["epmc:admitted"] += 1
        yield Doc("epmc", pm, "CC BY/CC BY-SA (per-document <license>)", text, meta.get("title"), None,
                  {"first_publication_date": meta.get("firstPublicationDate")})


def iter_multicare_docs(path: Path, excl: dict[str, set[str]], log: collections.Counter):
    for r in read_jsonl_gz(path):
        pm = r["article_id"]
        log["multicare:cases_in_filtered_file"] += 1
        if pm in excl["adj106"] or pm in excl["adj105"]:
            log["multicare:excluded_benchmark"] += 1
            continue
        if split_of(pm) != "train":
            log["multicare:not_train_split"] += 1
            continue
        if r["licence"] not in ("CC BY", "CC BY-SA") or r["year"] >= 2026:
            log["multicare:licence_or_year_rejected"] += 1  # fetch_multicare already filters; belt and braces
            continue
        log["multicare:admitted"] += 1
        yield Doc("multicare", r["case_id"], r["licence"], r["text"], r.get("title"), None, {"year": r["year"], "article_id": pm})


# ---------------------------------------------------------------------------
# Context gates.  A cue grammar sees only words; "the drug was stopped" and "the catheter was
# stopped" look alike to it.  These gates demand that a sentence be about a *drug* and, for
# outcomes, about a *reaction*, and that the whole document be an adverse-drug-reaction report.
# ---------------------------------------------------------------------------
ADR_CONTEXT = re.compile(
    r"adverse (?:drug )?(?:reaction|event|effect)s?|side[- ]effects?|drug[- ]induced|\b[\w-]{1,40}-induced|hypersensitivity|"
    r"drug (?:reaction|eruption|allergy)|toxicit|allerg|suspected (?:drug|medication)|re-?challeng|de-?challeng|\badr\b", re.I)
DRUG_NOUN = re.compile(r"\{DRUG\}|\b(?:drugs?|medications?|medicines?|agents?|antibiotics?|therapy|treatment|dose|dosage)\b", re.I)
EVENT_NOUN = re.compile(r"\{AE\}|\b(?:reactions?|rash|eruptions?|symptoms?|lesions?|adverse|toxicity|side effects?|events?|manifestations?|"
                        r"hypersensitivity|allergic|abnormalit\w+|complications?)\b", re.I)
NOT_CLINICAL = re.compile(r"\b(?:mouse|mice|rats?|murine|in vitro|cell lines?|curve|colleagues|catheter|prosthesis|feeding|meals?|diet)\b", re.I)


def adr_context(doc: Doc) -> bool:
    """True if the document is plausibly an adverse-drug-reaction report: its title matches, or
    its text matches at least twice.  Applied before any sentence of the document is read."""
    if doc.corpus == "real_naranjo":
        return True
    if doc.title and ADR_CONTEXT.search(doc.title):
        return True
    return len(ADR_CONTEXT.findall(doc.text)) >= (2 if doc.corpus == "epmc" else 1)


def item_gate(pred: str, value: str, pattern: str, sentence: str) -> str | None:
    """Reason a labelled sentence is not about *this kind of drug reaction*, or None."""
    if NOT_CLINICAL.search(sentence):
        return "not_clinical_context"
    if pred != "prior_literature_reports" and not re.search(r"\b(?:was|were|had|did|has|have|\w{3,}ed)\b", sentence, re.I):
        return "gate_no_past_tense"
    if pred != "prior_literature_reports" and re.search(r"\b(?:has|have)\s+been\s+(?:associated|linked|shown|reported)\b", sentence, re.I):
        return "gate_generic_statement"
    if pred == "dose_response" and value == "yes" and not re.search(
            r"\bdos(?:e|age)\s+(?:was|were)\s+(?:reduced|decreased|lowered|increased|raised|escalated|tapered)\b|"
            r"\b(?:reduc|decreas|lower|increas|rais|taper)\w*\s+(?:of\s+|in\s+)?(?:the\s+)?dos(?:e|age)\b", sentence, re.I):
        return "gate_dose_response_needs_a_dose_change"
    drugish = bool(DRUG_NOUN.search(pattern))
    eventish = bool(EVENT_NOUN.search(pattern))
    if pred in ("dechallenge", "rechallenge", "drug_level_toxic", "dose_response") and not drugish:
        return "gate_no_drug"
    if pred in ("dechallenge", "rechallenge", "temporal_sequence", "objective_evidence") and value not in ("not_done", "incompatible") \
            and not eventish:
        return "gate_no_event"
    if pred == "drug_level_toxic" and not re.search(
            r"(?:serum|plasma|blood|trough|peak|whole[- ]blood)\s+(?:\{DRUG\}|drug)\s+(?:[a-z-]+\s+)?(?:levels?|concentrations?)|"
            r"(?:levels?|concentrations?)\s+of\s+(?:\{DRUG\}|the\s+drug)|\{DRUG\}\s+(?:trough\s+)?(?:levels?|concentrations?)|"
            r"\bdrug\s+(?:levels?|concentrations?)", pattern, re.I):
        return "gate_level_not_a_drug_level"
    if pred == "drug_level_toxic" and not re.search(r"\b(?:was|were|measured|obtained|revealed|showed|found|reached|noted|rose)\b", sentence, re.I):
        return "gate_level_not_a_measurement"
    if pred == "drug_level_toxic" and re.search(r"\b(?:risk|strategy|potential|to increase|monitoring)\b", sentence, re.I):
        return "gate_level_discussion"
    if pred == "temporal_sequence" and "{DRUG}" not in pattern:
        return "gate_temporal_needs_named_drug"
    if pred == "alternative_causes" and value == "present" and ("{DRUG}" in pattern or re.search(r"\bdrug\b", sentence, re.I)):
        return "gate_alt_cause_names_the_drug"
    if pred == "alternative_causes" and not re.search(
            r"\b(?:other|alternative|another|differential|etiolog\w*|aetiolog\w*|caus\w*|infection|viral|bacterial|malignan\w*|autoimmune)\b",
            sentence, re.I):
        return "gate_alt_cause_not_about_causes"
    if pred == "previous_similar_reaction" and not (drugish or re.search(r"\b(?:exposure|allerg\w*|hypersensitivity|reaction)\b", sentence, re.I)):
        return "gate_previous_not_drug"
    return None


# ---------------------------------------------------------------------------
# Sentence extraction
# ---------------------------------------------------------------------------
def doc_sentences(doc: Doc):
    """Yield (sentence, byte_start, byte_end, line_kind) for every narrative sentence of a document.

    Lines starting with ``#`` are headings (returned with kind ``"header"``), lines containing
    `` | `` are table rows (skipped), everything else is split into sentences.  Spans are UTF-8
    byte offsets into ``doc.text``.
    """
    # char offsets first, one conversion for the whole document
    spans: list[tuple[int, int, str]] = []
    pos = 0
    for line in doc.text.split("\n"):
        if line.startswith("#"):
            spans.append((pos, pos + len(line), "header"))
        elif " | " in line or not line.strip():
            pass
        else:
            for a, b in textutil.split_sentences(line):
                spans.append((pos + a, pos + b, "sentence"))
        pos += len(line) + 1
    bspans = char_to_byte_offsets(doc.text, [(a, b) for a, b, _ in spans])
    for (a, b, kind), (bs, be) in zip(spans, bspans, strict=True):
        yield doc.text[a:b], bs, be, kind


LEAK_NARROW = re.compile(
    r"\b(?:naranjo\w*|who[- ]?umc|umc|uppsala|causality|causal\w*|scores?|scored|scoring|algorithm\w*|criteria|scales?|"
    r"rumack|hartwig|karch|lasagna|unassessable|doubtful|definite(?:ly)?)\b|"
    r"\b(?:probabl[ey]|possibl[ey]|certain|unlikely|likely)\s+(?:\w+\s+){0,2}(?:cause[ds]?|causal|association|related|relationship|adr|"
    r"reaction|effect|culprit|drug)\b", re.I)
METHODS_WORDS = re.compile(r"\b(?:studies|study|trials?|randomi[sz]\w*|meta-analysis|reviews?|guidelines?|protocols?|cohort|survey)\b", re.I)
_EMPTY_BRACKETS = re.compile(r"\s*\[\s*(?:[,;–-]\s*)*\]|\s*\(\s*(?:[,;–-]\s*)*\)")


def clean_artifacts(s: str) -> str:
    """Remove the empty ``[]`` / ``( )`` left where the canonicalizer cut a citation marker, and the
    space it leaves before punctuation.  Nothing else is edited."""
    s = _EMPTY_BRACKETS.sub("", s)
    return re.sub(r"\s+([,.;])", r"\1", s)


def clean_ok(s: str) -> str | None:
    """Reason a sentence is unusable as a pattern at all, or None."""
    toks = tokens_of(s)
    if not (MIN_TOKENS <= len(toks) <= MAX_TOKENS):
        return "length"
    if not s[0].isupper() or s[-1] not in ".":
        return "not_a_full_sentence"
    if BAD_TOKENS.search(s) or "[" in s:
        return "bad_token"
    if LEAK_NARROW.search(s):
        return "leakage_word"
    if METHODS_WORDS.search(s):
        return "methods_or_review_sentence"
    if AGE_RE.search(s):
        return "age_or_year_inside"
    if DOSE_RE.search(s):
        return "dose_inside"
    if PRON_M.search(s) and PRON_F.search(s):
        return "both_pronouns"
    if SEXWORD.search(s):
        return "sex_word_inside"
    if s.count("(") != s.count(")"):
        return "unbalanced_paren"
    if re.search(r"[;:]", s) and len(toks) > 30:
        return "long_compound"
    return None


def residual_ok(pattern: str, lex: Lexicon) -> str | None:
    """Reason the *leftover* words of a pattern (slots removed) would be an unlabelled entity."""
    rest = re.sub(r"\{[A-Z]+\}|\[\[link\|[^\]]*\]\]", " ", pattern)
    words = re.findall(r"[A-Za-z][A-Za-z'-]*", rest)
    for i, w in enumerate(words):
        if i > 0 and w[0].isupper() and not w.isupper():
            return "proper_noun_left"
        if w.isupper() and len(w) >= 2 and w not in ABBR_OK:
            return "unknown_acronym_left"
        if ENTITY_SUFFIX.fullmatch(w):
            return "entity_like_word_left"
    if lex.has_entity_word(rest):
        return "lexicon_entity_left"
    for w in words:
        if len(w) >= 9 and WORD_FREQ.get(w.lower(), 0) < 6:
            return "rare_long_word_left"  # likely an entity the lexicon does not know
    return None


#: lower-cased token counts over every admitted document (filled in ``main``); rare long words are suspected entities
WORD_FREQ: collections.Counter = collections.Counter()

#: all-caps tokens that are allowed to remain (filled by ``mine_abbreviations``: defined >= 5 times in real text)
ABBR_OK: set[str] = set()


def gender_of(s: str) -> str | None:
    m, f = bool(PRON_M.search(s)), bool(PRON_F.search(s))
    return "m" if m and not f else "f" if f and not m else None


def slot_sentence(s: str, lex: Lexicon, suspect: str | None) -> tuple[str | None, str | None]:
    """Replace drug / event names by ``{DRUG}`` / ``{AE}``.

    Returns (pattern, None) or (None, reason).  At most one distinct drug (which must be the
    document's suspect drug) and one distinct event may appear.
    """
    d, e = lex.find(s)
    dnames = {x[2] for x in d}
    enames = {x[2] for x in e}
    if len(dnames) > 1:
        return None, "several_drugs"
    if len(enames) > 1:
        return None, "several_events"
    if dnames and (suspect is None or next(iter(dnames)) != suspect):
        return None, "drug_is_not_the_suspect"
    marks = sorted([(a, b, "{DRUG}") for a, b, _ in d] + [(a, b, "{AE}") for a, b, _ in e], reverse=True)
    out = s
    for a, b, slot in marks:
        out = out[:a] + slot + out[b:]
    if out.startswith(("{DRUG}", "{AE}")) is False and out[0].islower():
        return None, "starts_lowercase"
    return out, None


def suspect_drug(doc: Doc, lex: Lexicon) -> str | None:
    """The document's suspect drug: a lexicon drug named in the title, else the one named most
    often in the text when it is named at least three times and is the clear leader."""
    if doc.title:
        d, _ = lex.find(doc.title)
        if d:
            return d[0][2]
    counts: collections.Counter = collections.Counter(x[2] for x in lex.find(doc.text)[0])
    if not counts:
        return None
    (top, n), *rest = counts.most_common(2) + [(None, 0)]
    return top if n >= 3 and n >= 2 * (rest[0][1] if rest else 0) else None


# ---------------------------------------------------------------------------
# Mining passes
# ---------------------------------------------------------------------------
def src_block(doc: Doc, sentence: str, bs: int, be: int) -> dict:  # sentence = the *original* text of the span
    return {"corpus": doc.corpus, "doc_id": doc.doc_id, "licence": doc.licence, "byte_start": bs, "byte_end": be,
            "sentence_sha256": sha256_hex(sentence.encode("utf-8"))}


#: a defined abbreviation whose captured full form starts with one of these is a capture of the words *before*
#: the term ("and albumin (ALB)", "the tumor mutational burden (TMB)"); it stays a known acronym (``ABBR_OK``)
#: but is not written to the bank, so noise never swaps "and albumin" for "ALB"
ABBR_STOPWORDS = frozenset({"a", "an", "the", "and", "or", "nor", "but", "of", "in", "on", "at", "to", "for", "by",
                            "with", "from", "into", "as", "no", "not", "is", "was", "were", "be", "that", "this",
                            "than", "its", "their", "his", "her"})


def bank_abbreviations(rows: list[dict]) -> list[dict]:
    """The rows written to ``abbreviations.jsonl.gz``: full forms that start with a stopword are dropped."""
    return [r for r in rows if r["full"].split()[0] not in ABBR_STOPWORDS]


def mine_abbreviations(docs: list[Doc]) -> list[dict]:
    """Defined abbreviations ``full form (ABBR)`` seen in >= 5 different documents.

    The abbreviation's letters must be a subsequence of the full form that starts with its first
    letter (``intravenous`` -> ``IV``, ``computed tomography`` -> ``CT``).
    """
    seen: dict[tuple[str, str], set[str]] = collections.defaultdict(set)
    rx = re.compile(r"\b([a-z][a-z-]+(?: [a-z][a-z-]+){0,3}) \(([A-Z][A-Za-z]{1,5})\)")
    for doc in docs:
        for m in rx.finditer(doc.text):
            full, ab = m.group(1).lower(), m.group(2)
            letters = iter(full.replace(" ", "").replace("-", ""))
            if full[0] == ab[0].lower() and all(c in letters for c in ab.lower()):
                seen[(full, ab)].add(doc.doc_id)
    rows = []
    for (full, ab), ids in sorted(seen.items()):
        if len(ids) >= 5 and len(full) > len(ab) + 2:
            rows.append({"full": full, "abbr": ab, "n_docs": len(ids), "sources": sorted(ids)[:5], "method": "defined_abbreviation_in_real_text"})
    return rows


def mine_headers(docs: list[Doc]) -> list[dict]:
    seen: dict[str, set[str]] = collections.defaultdict(set)
    for doc in docs:
        for s, _, _, kind in doc_sentences(doc):
            if kind != "header":
                continue
            h = re.sub(r"^#+\s*(?:\d+(?:\.\d+)*\.?\s*)?", "", s).strip()
            low = h.lower()
            if 1 <= len(low.split()) <= 4 and not re.search(r"\d|[^a-z &/-]", low):
                seen[low].add(doc.doc_id)
    return [{"text": h, "n_docs": len(ids), "sources": sorted(ids)[:5], "method": "section_heading_in_real_text"}
            for h, ids in sorted(seen.items()) if len(ids) >= 8]


def mine_unlabelled(docs: list[Doc], lex: Lexicon, log: collections.Counter) -> tuple[list[dict], list[dict], list[dict], list[dict]]:
    """Item patterns, trap patterns, distractor patterns, and drug-event title pairs from narrative text."""
    items: list[dict] = []
    traps: list[dict] = []
    distractors: list[dict] = []
    pairs: list[dict] = []
    for doc in docs:
        if not adr_context(doc):
            log[f"{doc.corpus}:docs_not_adr_context"] += 1
            continue
        suspect = suspect_drug(doc, lex)
        log[f"{doc.corpus}:docs_with_suspect_drug" if suspect else f"{doc.corpus}:docs_without_suspect_drug"] += 1
        if doc.title and doc.corpus in ("real_naranjo", "epmc", "multicare"):
            p = title_pair(doc, lex)
            if p:
                pairs.append(p)
        for s, bs, be, kind in doc_sentences(doc):
            if kind != "sentence":
                continue
            raw_sentence = s
            s = clean_artifacts(s)
            why = clean_ok(s)
            if why:
                log[f"reject:{why}"] += 1
                continue
            hits, flags = cues.classify(s)
            if len(hits) > 1:
                log["reject:multi_item"] += 1
                continue
            if hits:
                pred, value, rid = hits[0]
                b_value, b_note = ls_checks.classify_item(pred, s)
                if b_value != value:
                    log[f"reject:second_classifier_disagrees:{pred}"] += 1
                    continue
                pattern, why = slot_sentence(s, lex, suspect)
                if why:
                    log[f"reject:{why}"] += 1
                    continue
                if pred == "prior_literature_reports" and not (
                        "{DRUG}" in pattern or "{AE}" in pattern or re.search(r"\b(?:adverse|side|reaction|effect|event|toxicity|complication)\b", s, re.I)):
                    log["reject:literature_sentence_not_about_a_reaction"] += 1
                    continue
                why = residual_ok(pattern, lex) or item_gate(pred, value, pattern, s)
                if why:
                    log[f"reject:{why}"] += 1
                    continue
                tv = doc.table.get(pred)
                corroborated: bool | None = None
                if tv is not None:
                    if value in tv:
                        corroborated = True
                    else:
                        log["reject:contradicts_authors_table"] += 1
                        continue
                items.append({"kind": "item", "predicate": pred, "value": value, "pattern": pattern, "gender": gender_of(s),
                              "neg": flags["neg"], "hedge": flags["hedge"], "table_corroborated": corroborated,
                              "method": "cue_grammar+second_classifier" + ("+authors_table" if corroborated else ""),
                              "rules": {"A": rid, "B": b_value}, "source": src_block(doc, raw_sentence, bs, be)})
                continue
            # no item fires: trap, or a neutral distractor sentence
            tk = cues.trap_kind(s)
            if tk:
                if any(ls_checks.classify_item(p, s)[0] for p in ITEM_PREDS):
                    log["reject:trap_but_second_classifier_fires"] += 1
                    continue
                pattern, why = slot_sentence(s, lex, suspect)
                if why or residual_ok(pattern, lex):
                    log["reject:trap_slotting_or_residual"] += 1
                    continue
                traps.append({"kind": "trap", "trap_kind": tk, "pattern": pattern, "gender": gender_of(s), "method": "trap_cue_no_outcome",
                              "source": src_block(doc, raw_sentence, bs, be)})
                continue
            if any(ls_checks.classify_item(p, s)[0] for p in ITEM_PREDS) or any(c.search(s) for c in ls_checks.NR_CUES.values()
                                                                               if c is not ls_checks.NR_CUES["objective_evidence"]):
                continue
            d, e = lex.find(s)
            if e:
                continue
            if LAB_RE.search(s) and not d:
                if re.search(r"\b(?:rash|reaction|symptom|adverse|toxic|elevat|abnormal|raised)\b", s, re.I):
                    continue
                pattern, why = slot_sentence(s, lex, suspect)
                if why is None and residual_ok(pattern, lex) is None:
                    distractors.append({"kind": "distractor", "distractor_kind": "lab", "pattern": pattern, "gender": gender_of(s),
                                        "method": "lab_sentence_without_item_cue", "source": src_block(doc, raw_sentence, bs, be)})
            elif d and len({x[2] for x in d}) == 1 and d[0][2] != suspect and OTHERDRUG_CUE.search(s) and PATIENTISH.search(s) \
                    and not NOT_CLINICAL.search(s):
                out = s[:d[0][0]] + "{CDRUG}" + s[d[0][1]:]
                if residual_ok(out, lex) is None and len(d) == 1:
                    distractors.append({"kind": "distractor", "distractor_kind": "other_drug", "pattern": out, "gender": gender_of(s),
                                        "method": "other_drug_sentence_without_item_cue", "source": src_block(doc, raw_sentence, bs, be)})
    return items, traps, distractors, pairs


TITLE_PAIR = re.compile(r"^(?P<drug>[A-Za-z][A-Za-z0-9 -]{3,40}?)[- ](?:induced|associated|related|triggered|caused)\s+(?P<ae>[A-Za-z][A-Za-z0-9 ,-]{3,60}?)(?::|;|\.|,| in | after | following | with | during |$)", re.I)


def title_pair(doc: Doc, lex: Lexicon) -> dict | None:
    """A (drug, event) pair read off a title shaped like "<drug>-induced <event>", kept only when
    the drug string is in the PHEE-derived drug lexicon (so the pair names a real drug)."""
    m = TITLE_PAIR.match(doc.title.strip())
    if not m:
        return None
    drug = m.group("drug").strip().lower()
    ae = m.group("ae").strip().lower()
    if drug not in lex.drugs or not (3 <= len(ae) <= 60) or re.search(r"\d", ae):
        return None
    t = doc.title.strip()
    return {"drug": drug, "ae": ae, "n": 1, "method": "title_drug_induced_event", "source": {
        "corpus": doc.corpus, "doc_id": doc.doc_id, "licence": doc.licence, "sentence_sha256": sha256_hex(t.encode("utf-8"))}}


# -- PHEE ---------------------------------------------------------------------------------
SLOT_OF = {("drug_mention", "suspect"): "DRUG", ("drug_mention", "concomitant"): "CDRUG", ("ae_mention", None): "AE",
           ("subject_age", None): "AGE", ("subject_sex", None): "SEX", ("route", None): "ROUTE", ("duration", None): "DUR",
           ("time_to_onset", None): "ONSET"}


def slot_for(f: dict) -> str | None:
    p, v = f["predicate"], f.get("value")
    if p == "subject_disorder":
        return "IND" if f["attrs"]["role"] == "indication" else "DIS"
    if p == "dose":
        return "DOSE" if f["attrs"]["aspect"] == "amount" else "FREQ"
    if p == "drug_ae_link":
        return "LINK"
    return SLOT_OF.get((p, v))


def mine_phee(rows: list[dict], lex: Lexicon, log: collections.Counter) -> tuple[list[dict], list[dict]]:
    """Structural patterns and slot values from PHEE's human-labelled spans (train split only)."""
    patterns: list[dict] = []
    values: list[dict] = []
    for r in rows:
        log["phee:records"] += 1
        text = r["text"]
        raw = text.encode("utf-8")
        if r["meta"]["n_events"] != 1:
            log["phee:reject:several_events"] += 1
            continue
        facts = sorted(r["facts"], key=lambda f: f["byte_start"])
        if any(slot_for(f) is None for f in facts):
            log["phee:reject:therapeutic_or_unmapped_span"] += 1
            continue
        if any(a["byte_end"] > b["byte_start"] for a, b in itertools.pairwise(facts)):
            log["phee:reject:overlapping_spans"] += 1
            continue
        # the sentence that holds every span
        sents = textutil.split_sentences(text)
        bsents = char_to_byte_offsets(text, sents)
        lo, hi = facts[0]["byte_start"], facts[-1]["byte_end"]
        home = [(sp, bs) for sp, bs in zip(sents, bsents, strict=True) if bs[0] <= lo and hi <= bs[1]]
        if not home:
            log["phee:reject:spans_cross_sentences"] += 1
            continue
        (a, b), (sb, se) = home[0]
        sent = text[a:b]
        why = clean_ok_phee(sent)
        if why:
            log[f"phee:reject:{why}"] += 1
            continue
        names: dict[tuple[str, str], str] = {}
        out: list[str] = []
        cur = sb
        slots: list[dict] = []
        bad = False
        for f in facts:
            slot = slot_for(f)
            out.append(raw[cur:f["byte_start"]].decode())
            q = raw[f["byte_start"]:f["byte_end"]].decode()
            if slot == "LINK":
                out.append(f"[[link|{q}]]")
            else:
                key = (slot, q.lower())
                if any(k[0] == slot and k[1] != q.lower() for k in names):
                    bad = True  # two different values for one slot type: ambiguous slot name
                names[key] = q
                out.append("{" + slot + "}")
                slots.append({"slot": slot, "orig": q, "shape": textutil.shape_of(q), "initial": f["byte_start"] == sb})
            cur = f["byte_end"]
        out.append(raw[cur:se].decode())
        if bad:
            log["phee:reject:duplicate_slot_type"] += 1
            continue
        pattern = "".join(out)
        why = residual_ok(pattern, lex) if not re.search(r"\d", re.sub(r"\{[A-Z]+\}|\[\[link\|[^\]]*\]\]", " ", pattern)) else "digit_left"
        if why:
            log[f"phee:reject:{why}"] += 1
            continue
        if LEAK_NARROW.search(pattern):
            log["phee:reject:leakage_word"] += 1
            continue
        patterns.append({"kind": "structural", "pattern": pattern, "slots": slots, "signature": sorted({s["slot"] for s in slots}),
                         "gender": gender_of(sent), "method": "phee_human_labelled_spans",
                         "source": {"corpus": "phee", "doc_id": r["id"], "licence": "MIT", "row": r["provenance"]["row"],
                                    "byte_start": sb, "byte_end": se, "sentence_sha256": sha256_hex(raw[sb:se])}})
        for s in slots:
            values.append({"slot": s["slot"], "value": s["orig"], "initial": s["initial"], "doc_id": r["id"]})
    return patterns, values


def clean_ok_phee(s: str) -> str | None:
    if not (MIN_TOKENS <= len(tokens_of(s)) <= MAX_TOKENS + 10):
        return "length"
    if BAD_TOKENS.search(s):
        return "bad_token"
    if PRON_M.search(s) and PRON_F.search(s):
        return "both_pronouns"
    return None


def build_values(raw_values: list[dict], keep_caps: set[str]) -> list[dict]:
    """One row per distinct (slot, normalised value): count and up to three source ids."""
    agg: dict[tuple[str, str], list] = {}
    for v in raw_values:
        val = textutil.normalise_casing(v["value"], sentence_initial=v["initial"], keep_caps=frozenset(keep_caps))
        if v["slot"] in ("AE", "DIS", "IND"):
            val = re.sub(r"^(?:an?|the)\s+", "", val, flags=re.I)
        if not val or len(val) > 80:
            continue
        e = agg.setdefault((v["slot"], val), [0, []])
        e[0] += 1
        if len(e[1]) < 3 and v["doc_id"] not in e[1]:
            e[1].append(v["doc_id"])
    rows = []
    for (slot, val), (n, srcs) in sorted(agg.items()):
        rows.append({"slot": slot, "value": val, "shape": textutil.shape_of(val), "count": n, "sources": srcs,
                     "corpus": "phee", "licence": "MIT", "method": "phee_human_labelled_span"})
    return rows


def build_pairs(phee_rows: list[dict], title_pairs: list[dict], lex: Lexicon, keep_caps: set[str], top: int) -> list[dict]:
    """Distinct (drug, event) pairs from PHEE's drug -> AE links plus real-tier titles; most frequent first."""
    counts: collections.Counter = collections.Counter()
    first: dict[tuple[str, str], str] = {}
    kc = frozenset(keep_caps)
    for r in phee_rows:
        if r["meta"]["n_events"] != 1:
            continue
        by = {f["id"]: f for f in r["facts"]}
        raw = r["text"].encode("utf-8")
        for f in r["facts"]:
            if f["predicate"] != "drug_ae_link" or f["polarity"] != "present":
                continue
            for did in f["args"]["drugs"]:
                for eid in f["args"]["events"]:
                    d, e = by[did], by[eid]
                    if d["value"] != "suspect":
                        continue
                    dn = textutil.normalise_casing(d["quote"], sentence_initial=d["byte_start"] == 0, keep_caps=kc)
                    en = re.sub(r"^(?:an?|the)\s+", "", textutil.normalise_casing(e["quote"], sentence_initial=e["byte_start"] == 0, keep_caps=kc), flags=re.I)
                    if not pair_ok(dn, en):
                        continue
                    counts[(dn, en)] += 1
                    first.setdefault((dn, en), r["id"])
                    _ = raw
    rows = []
    for (dn, en), n in counts.items():
        rows.append({"drug": dn, "ae": en, "n": n, "method": "phee_drug_ae_link", "source": {
            "corpus": "phee", "doc_id": first[(dn, en)], "licence": "MIT"}})
    for p in title_pairs:
        if pair_ok(p["drug"], p["ae"]):
            rows.append(p)
    merged: dict[tuple[str, str], dict] = {}
    for p in rows:
        k = (p["drug"].lower(), p["ae"].lower())
        if k in merged:
            merged[k]["n"] += p["n"]
            merged[k].setdefault("also_in", []).append(p["source"]["doc_id"])
        else:
            merged[k] = dict(p)
    ranked = sorted(merged.values(), key=lambda p: (-p["n"], p["drug"].lower(), p["ae"].lower()))
    return ranked[:top]


def pair_ok(drug: str, ae: str) -> bool:
    return (3 < len(drug) <= 40 and 3 < len(ae) <= 60 and not re.search(r"\d|[,;()]", drug) and not re.search(r"\d|[;()]", ae)
            and len(drug.split()) <= 3 and len(ae.split()) <= 6 and not re.search(r"\b(?:drugs?|agents?|therapy|inhibitors?|antibiotics?|class)\b", drug, re.I))


# ---------------------------------------------------------------------------
# Deduplication
# ---------------------------------------------------------------------------
PRIORITY = {"real_naranjo": 0, "epmc": 1, "multicare": 2, "phee": 3}


def dedup(rows: list[dict], group, threshold: float = 0.8) -> tuple[list[dict], int]:
    """Greedy near-duplicate removal inside each group: a pattern whose token-set Jaccard with an
    already kept pattern is >= threshold is dropped.  Order is (corpus priority, sentence sha), so the
    result does not depend on iteration order."""
    kept: list[dict] = []
    dropped = 0
    by_group: dict = collections.defaultdict(list)
    for r in sorted(rows, key=lambda r: (PRIORITY[r["source"]["corpus"]], r["source"]["sentence_sha256"], r["pattern"])):
        by_group[group(r)].append(r)
    for _, rs in sorted(by_group.items(), key=lambda kv: str(kv[0])):
        keys: list[frozenset[str]] = []
        for r in rs:
            k = dedup_key(r["pattern"])
            if any(jaccard(k, o) >= threshold for o in keys):
                dropped += 1
                continue
            keys.append(k)
            kept.append(r)
    return kept, dropped


def cap_pool(rows: list[dict], group, n: int) -> list[dict]:
    """Keep at most ``n`` rows per group, the ones with the smallest sentence sha256 (a fixed, content-based sample)."""
    by: dict = collections.defaultdict(list)
    for r in rows:
        by[group(r)].append(r)
    out: list[dict] = []
    for _, rs in sorted(by.items(), key=lambda kv: str(kv[0])):
        out += sorted(rs, key=lambda r: (r["source"]["sentence_sha256"], r["pattern"]))[:n]
    return out


def stamp_ids(rows: list[dict], kind: str) -> list[dict]:
    for r in rows:
        r["id"] = "pb-" + sha256_hex(f"{kind}|{r['pattern']}|{r['source']['sentence_sha256']}".encode())[:12]
    ids = [r["id"] for r in rows]
    if len(ids) != len(set(ids)):
        raise DataError(f"phrase-bank id collision in {kind}")
    return sorted(rows, key=lambda r: r["id"])


# ---------------------------------------------------------------------------
def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--data-dir", default=str(TRAINING / "data"))
    ap.add_argument("--epmc-dir", help="Europe PMC XML cache (raw/epmc); optional")
    ap.add_argument("--multicare", help="raw/multicare/cases_filtered.jsonl.gz; optional")
    ap.add_argument("--out", default=str(TRAINING / "data" / "phrasebank"))
    ap.add_argument("--pairs-top", type=int, default=400)
    a = ap.parse_args()
    data_dir, out = Path(a.data_dir), Path(a.out)
    log: collections.Counter = collections.Counter()
    for c in ("real_naranjo", "epmc"):  # zero counts are results too: make them explicit in stats.json
        for k in ("excluded_adj106_benchmark", "excluded_adj105_benchmark", f"excluded_published_on_or_after_{CUTOFF}"):
            log[f"{c}:{k}"] += 0
    log["multicare:excluded_benchmark"] += 0
    excl = load_exclusions()

    phee = list(read_jsonl_gz(data_dir / "phee_train.jsonl.gz"))
    if any(r["split"] != "train" for r in phee):
        raise DataError("phee_train.jsonl.gz holds a non-train record")
    lex = Lexicon(phee)
    log["lexicon:drugs"], log["lexicon:events"] = len(lex.drugs), len(lex.aes)

    docs: list[Doc] = list(iter_real_docs(data_dir, excl, log))
    all_real_ids = {r["provenance"]["pmcid"] for r in read_jsonl_gz(data_dir / "real_naranjo.jsonl.gz")}
    if a.epmc_dir:
        docs += list(iter_epmc_docs(Path(a.epmc_dir), all_real_ids, excl, log))
    if a.multicare:
        docs += list(iter_multicare_docs(Path(a.multicare), excl, log))

    for d in docs:
        WORD_FREQ.update(w.lower() for w in re.findall(r"[A-Za-z]{9,}", d.text))
    abbr = mine_abbreviations(docs)
    ABBR_OK.update(r["abbr"] for r in abbr)  # every defined acronym, before the stopword filter (unchanged rule)
    n_abbr = len(abbr)
    abbr = bank_abbreviations(abbr)
    log["abbreviations:dropped_full_form_starts_with_stopword"] = n_abbr - len(abbr)
    headers = mine_headers([d for d in docs if d.corpus != "multicare"])
    items, traps, distractors, title_pairs = mine_unlabelled(docs, lex, log)
    structural, raw_values = mine_phee(phee, lex, log)

    distractors = cap_pool(distractors, lambda r: r["distractor_kind"], 4000)
    traps = cap_pool(traps, lambda r: r["trap_kind"], 4000)
    n_before = collections.Counter((r["predicate"], r["value"]) for r in items)
    items, d1 = dedup(items, lambda r: (r["predicate"], r["value"]))
    traps, d2 = dedup(traps, lambda r: r["trap_kind"])
    distractors, d3 = dedup(distractors, lambda r: r["distractor_kind"])
    structural, d4 = dedup(structural, lambda r: tuple(r["signature"]), 0.9)
    log["dedup:items"], log["dedup:traps"], log["dedup:distractors"], log["dedup:structural"] = d1, d2, d3, d4

    values = build_values(raw_values, lex.keep_caps)
    pairs = build_pairs(phee, title_pairs, lex, lex.keep_caps, a.pairs_top)

    hashes = {}
    hashes["item_sentences"] = write_jsonl_gz(out / "item_sentences.jsonl.gz", stamp_ids(items, "item"))
    hashes["traps"] = write_jsonl_gz(out / "traps.jsonl.gz", stamp_ids(traps, "trap"))
    hashes["distractors"] = write_jsonl_gz(out / "distractors.jsonl.gz", stamp_ids(distractors, "distractor"))
    hashes["structural"] = write_jsonl_gz(out / "structural.jsonl.gz", stamp_ids(structural, "structural"))
    for r in values:
        r["id"] = "pv-" + sha256_hex(f"{r['slot']}|{r['value']}".encode())[:12]
    hashes["values"] = write_jsonl_gz(out / "values.jsonl.gz", values)
    for r in pairs:
        r["id"] = "pp-" + sha256_hex(f"{r['drug']}|{r['ae']}".encode())[:12]
    hashes["pairs"] = write_jsonl_gz(out / "pairs.jsonl.gz", pairs)
    for r in headers:
        r["id"] = "ph-" + sha256_hex(r["text"].encode())[:12]
    hashes["headers"] = write_jsonl_gz(out / "headers.jsonl.gz", headers)
    for r in abbr:
        r["id"] = "pa-" + sha256_hex(f"{r['full']}|{r['abbr']}".encode())[:12]
    hashes["abbreviations"] = write_jsonl_gz(out / "abbreviations.jsonl.gz", abbr)

    per_value: dict[str, dict] = {}
    for r in items:
        e = per_value.setdefault(f"{r['predicate']}={r['value']}", {"total": 0, "by_corpus": {}, "table_corroborated": 0, "neg": 0, "hedge": 0})
        e["total"] += 1
        e["by_corpus"][r["source"]["corpus"]] = e["by_corpus"].get(r["source"]["corpus"], 0) + 1
        e["table_corroborated"] += bool(r["table_corroborated"])
        e["neg"] += r["neg"]
        e["hedge"] += r["hedge"]
    for p, spec in naranjo.ITEM_PREDICATES.items():
        for v in spec[1]:
            per_value.setdefault(f"{p}={v}", {"total": 0, "by_corpus": {}, "table_corroborated": 0, "neg": 0, "hedge": 0})
    stats = {
        "cutoff": CUTOFF, "exclusions_file": "phrasebank/exclusions.json",
        "log": dict(sorted(log.items())),
        "bank_sizes": {
            "item_sentences": len(items), "traps": len(traps), "distractors": len(distractors), "structural": len(structural),
            "values": len(values), "pairs": len(pairs), "headers": len(headers), "abbreviations": len(abbr)},
        "item_sentences_per_predicate_value": dict(sorted(per_value.items())),
        "item_sentences_before_dedup": {f"{p}={v}": n for (p, v), n in sorted(n_before.items())},
        "structural_by_corpus": dict(collections.Counter(r["source"]["corpus"] for r in structural)),
        "structural_by_signature": dict(collections.Counter("+".join(r["signature"]) for r in structural).most_common(25)),
        "values_per_slot": dict(collections.Counter(r["slot"] for r in values)),
        "file_sha256": hashes,
        "second_classifier": "llm_synth/ls_checks.py classify_item (written for another purpose); first classifier: phrasebank/cues.py",
    }
    (out / "stats.json").write_text(json.dumps(stats, indent=1, sort_keys=True) + "\n")
    print(json.dumps(stats["bank_sizes"], sort_keys=True))


if __name__ == "__main__":
    main()

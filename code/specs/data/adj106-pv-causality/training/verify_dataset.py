"""verify_dataset.py -- re-check dataset files with no model and no network.

    python3 verify_dataset.py data/*.jsonl.gz [--xml-dir raw/epmc] [--phee-dir raw/phee] [--bank-dir DIR]
                              [--llm-specs specs.jsonl] [--allow-unchecked-real] [--allow-label-noise]

Per record: sha256 of the text; every fact's byte range equals its quote under the STRICT
check (``common.verify_span``: int offsets, not bool, 0 <= start < end <= len, non-empty
quote); every predicate/value/polarity in the closed vocabulary; item predicates only
``present``; ``not_reported`` never stored; link args point at drug / event facts; ids unique.

**Dispatch is fail-closed** (``check_record``).  A tier outside ``common.TIERS`` fails.  Every tier
has its own check, whatever the record's id or provenance claims:

* ``template`` -- the byte-attribution scan (``scan_template_record``, below);
* ``llm_synth`` -- ``llm_synth/ls_checks.record_problems`` (also run on anything with an ``ls-`` id or the
  ingest generator, whatever its tier): provenance shape (renderer_model, prompt/spec/raw-output sha256),
  split bound to ``sha256(id)``, no leakage words, every item quote classifies to its value,
  ``not_reported`` items never mentioned, literals/age/sex consistent, gold recomputed from the facts.  With
  ``--llm-specs specs.jsonl`` each record must also match its spec (hash, fact ids, predicates, values);
* ``real_naranjo`` -- a shape check (valid PMCID, canonical-text sha256, no template marker), and the
  source re-derivation below.  Any record carrying a real marker (``provenance.pmcid``, a ``real-`` id,
  ``kind: real_report``, a canonical hash) is re-derived too, whatever its tier;
* ``phee`` -- a shape check (MIT provenance, id ``phee-<split>-<row>``, no template or real marker) and,
  with ``--phee-dir``, a re-run of ``ingest_phee.convert_record`` on the raw row (the raw file's sha256
  must be the pinned one); the record must equal it exactly.  Without ``--phee-dir`` PHEE records are
  listed in a WARN (shape-checked only).

Template markers (a ``tpl-`` id, unit provenance, glue, generator ``synth.py``) on any non-template tier fail.

**Template records: every byte traced to a mined unit, a declared slot value or listed glue.**  The
generator's provenance (``render.assemble``) is replayed against the committed phrase bank, never trusted:

1. units tile the text in order, one listed separator (``templates.GLUE_SEPARATORS``: a space or a newline)
   between neighbours, none before the first or after the last;
2. each unit's ``bank_id`` is in the bank table of the unit's own ``kind``; headers take no fills, edits
   or facts;
3. fills match the pattern's slot tokens one to one, and each is a declared bank value of the slot's type
   (``fill_problem``: a mined drug-event pair for DRUG / AE / CDRUG, a value row of that slot -- and of the
   replaced span's shape where the generator demands it -- for the rest; AGE with its number replaced by an
   integer in [AGE_MIN, AGE_MAX]; SEX one of the words ``Case.fill`` picks, as noun or adjective like the word it
   replaces).  Free text fails;
4. each logged edit is one ``noise.py`` can make (``noise.edit_problem``: a one-letter slip in a whole word,
   a bank abbreviation for its full form, a dropped final full stop or ", "), lies inside one mined-text piece
   (or the full stop's own piece), never overlaps an earlier edit, and the per-record count of each kind stays
   within ``noise.RECORD_EDIT_LIMITS``;
5. the unit's bytes equal ``render.layout`` of the bank pattern with those fills and the edits replayed, and
   ``meta.noise.edited_items`` equals the replayed item quotes before the edits;
6. the unit's facts are derived from the bank entry (item label; one fact per slot / link token, typed by
   ``templates.SLOT_FACT``; link args = the unit's first drug and event) and must be in the record with the
   same predicate, polarity, value, attrs, args and byte span; every record fact belongs to exactly one unit.
   Label noise fails unless ``--allow-label-noise`` (then only listed flips from the bank value pass).

``real_naranjo`` source re-derivation (``--xml-dir``, a directory of ``PMC<id>.xml``):
  * the PMCID matches ``PMC[0-9]{1,10}`` *before* it is used in a path;
  * the XML has no ``<!ENTITY``, its sha256 equals the record, its ``<license>`` is cc by /
    cc by-sa and its date is before 2026-07-01;
  * ``canon_tables.canonicalize(xml)`` hashes to ``canonical_text_sha256`` and is the record's text;
  * every fact range is re-checked (strict) and the facts are recomputed from the XML by
    ``extract_real.extract_doc`` and must equal the stored facts exactly.
Without ``--xml-dir`` such records FAIL (they were not checked against the source) unless
``--allow-unchecked-real`` turns that into a WARN.  I/O errors fail the record, they do not abort the
run.  Exit 1 on any failure.
"""

from __future__ import annotations

import collections
import gzip
import json
import re
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "llm_synth"))
import ls_checks  # noqa: E402
from common import (  # noqa: E402
    ITEM_PREDICATES,
    PMCID_RE,
    TIERS,
    DataError,
    char_to_byte_offsets,
    sha256_hex,
    verify_record,
    verify_span,
    xml_reject_reason,
)
from noise import RECORD_EDIT_LIMITS, edit_kind, edit_problem  # noqa: E402
from phrasebank.bank import Bank  # noqa: E402
from render import ADJ_SEX, AGE_MAX, AGE_MIN, NOUN_SEX, TOKEN, YEAR_SHAPE, header_text, layout  # noqa: E402
from templates import GLUE_SEPARATORS, SLOT_FACT  # noqa: E402

MAX_LINE = 8 * 1024 * 1024  # one record; the largest genuine record is ~0.2 MB
MAX_TOTAL = 512 * 1024 * 1024  # decompressed bytes per run (a gzip bomb stops here)


def is_real(r: dict) -> bool:
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    return (r.get("tier") == "real_naranjo" or str(r.get("id", "")).startswith("real-")
            or prov.get("kind") == "real_report" or "pmcid" in prov or "canonical_text_sha256" in r)


def verify_source(r: dict, xml_dir: Path) -> list[str]:
    import canon_tables
    import extract_real as ex

    prov = r.get("provenance", {})
    pm = prov.get("pmcid")
    if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm):
        return ["bad_pmcid"]
    try:
        xml = (xml_dir / f"{pm}.xml").read_bytes()
    except OSError as e:
        return [f"io:{e.__class__.__name__}"]
    why = xml_reject_reason(xml)
    if why:
        return [why]
    if sha256_hex(xml) != prov.get("xml_sha256"):
        return ["xml_sha256"]
    import xml.etree.ElementTree as ET
    try:
        text = canon_tables.canonicalize(xml)
        lic = __import__("canon").license_of(xml)
    except (ET.ParseError, RecursionError):
        return ["xml_parse_error"]
    if not ex.licence_ok(lic):
        return ["licence"]
    if not (prov.get("firstPublicationDate") or "9999") < ex.CUTOFF:
        return ["date_not_before_cutoff"]
    if text != r.get("text") or sha256_hex(text.encode()) != r.get("canonical_text_sha256", prov.get("canonical_text_sha256")):
        return ["canonical_text"]
    bad = []
    raw = text.encode()
    for f in r["facts"]:
        if not verify_span(raw, f.get("byte_start"), f.get("byte_end"), f.get("quote")):
            bad.append(f"canon_range:{f.get('predicate')}")
    # The core is recomputed: run the deterministic extractor again on the source XML and
    # require the stored facts to be exactly what it produces (same rows, items, values, bytes).
    import collections

    again = ex.extract_doc(pm, xml, {k: prov.get(k) for k in ("firstPublicationDate", "pubType", "title", "doi", "journal")},
                           collections.Counter())
    if again is None:
        bad.append("not_reproducible")
    elif again["facts"] != r["facts"]:
        bad.append("facts_differ_from_recomputation")
    elif again != r:
        # Facts match, so something else was edited: the id, the split (moving a document
        # into or out of test) or meta (stated totals).  These are functions of the PMCID
        # and the source XML, so the whole record must recompute.  Limit: doi, title,
        # journal and pubType come from Europe PMC search metadata, not the XML, and are
        # fed back in from the record itself above, so they are not bound here.
        bad.append("record_differs_from_recomputation:" + ",".join(sorted(
            k for k in set(again) | set(r) if again.get(k) != r.get(k))))
    return bad


# ---------------------------------------------------------------------------
# Template tier: byte attribution against the phrase bank
# ---------------------------------------------------------------------------
UNIT_KINDS = ("header", "structural", "item", "trap", "distractor")
ENTITY_SLOTS = ("DRUG", "AE", "CDRUG")  # filled from the case's mined pair; the only slots outside structural units
SHAPED_SLOTS = ("AGE", "DOSE", "FREQ", "ROUTE", "DUR", "ONSET")  # value row must have the replaced span's shape
FILL_KEYS = {"slot", "value_id", "text"}
SEX_WORDS = {True: {"man", "woman", "boy", "girl"}, False: {"male", "female"}}  # noun slot / adjective slot (Case.fill)


class BankIndex:
    """The phrase bank, indexed the way the scan needs it: one table per unit kind (so an item sentence
    claimed as a trap is *not found*), pairs, value rows and the abbreviation map."""

    def __init__(self, bank: Bank):
        self.by_kind: dict[str, dict[str, dict]] = {
            "header": {r["id"]: r for r in bank.headers},
            "structural": {r["id"]: r for r in bank.structural},
            "item": {r["id"]: r for r in bank.item_rows},
            "trap": {r["id"]: r for r in bank.traps},
            "distractor": {r["id"]: r for r in bank.distractors},
        }
        self.pairs = {r["id"]: r for r in bank.pairs}
        self.values = {r["id"]: r for r in bank.value_rows}
        self.abbreviations: dict[str, set[str]] = collections.defaultdict(set)
        for a in bank.abbreviations:
            self.abbreviations[a["full"].lower()].add(a["abbr"])


_DEFAULT_BANK: list[BankIndex] = []


def default_bank() -> BankIndex:
    if not _DEFAULT_BANK:
        _DEFAULT_BANK.append(BankIndex(Bank.load()))
    return _DEFAULT_BANK[0]


def fill_problem(f: dict, kind: str, orig: dict | None, bank: BankIndex, case_pair: dict | None) -> str | None:
    """Why fill ``f`` is not a declared bank value of its slot's type, or None.  ``orig`` is the bank's
    record of the span the slot replaced (structural sentences only); ``case_pair`` the record's mined pair."""
    slot, vid, text = f["slot"], f["value_id"], f["text"]
    if kind != "structural" and slot not in ENTITY_SLOTS:
        return f"slot_not_allowed_in_{kind}:{slot}"
    if slot in ENTITY_SLOTS:
        pair = bank.pairs.get(vid)
        if pair is None:
            return f"fill_not_a_mined_pair:{slot}"
        if text != pair["ae" if slot == "AE" else "drug"]:
            return f"fill_text_differs_from_pair:{slot}"
        if case_pair is None:
            return "case_pair_not_in_bank"
        if slot == "CDRUG":
            return "concomitant_is_the_suspect" if pair["drug"].lower() == case_pair["drug"].lower() else None
        return None if vid == case_pair["id"] else f"fill_pair_differs_from_case:{slot}"
    row = bank.values.get(vid)
    if row is None or row.get("slot") != slot:
        return f"fill_not_a_declared_value:{slot}"
    if not isinstance(orig, dict) or orig.get("slot") != slot:
        return f"fill_without_bank_slot:{slot}"
    if slot in SHAPED_SLOTS and row.get("shape") != orig.get("shape"):
        return f"fill_shape_differs:{slot}"
    value = row["value"]
    if slot == "SEX":
        o = str(orig.get("orig", "")).lower()
        if o not in NOUN_SEX and o not in ADJ_SEX:
            return "fill_sex_slot_not_a_sex_word"
        return None if text == value and text in SEX_WORDS[o in NOUN_SEX] else "fill_sex_word"
    if slot == "AGE":
        if not YEAR_SHAPE.match(row["shape"]):
            return "fill_age_shape"
        m = re.search(r"\d+", value)
        if m is None:
            return None if text == value else "fill_text_differs_from_value:AGE"
        head, tail = value[:m.start()], value[m.end():]
        mid = text[len(head):len(text) - len(tail)] if len(text) >= len(head) + len(tail) else ""
        ok = (text.startswith(head) and text.endswith(tail) and re.fullmatch(r"[1-9][0-9]?", mid) is not None
              and AGE_MIN <= int(mid) <= AGE_MAX)
        return None if ok else "fill_age_not_the_value_with_a_sampled_age"
    return None if text == value else f"fill_text_differs_from_value:{slot}"


def replay_edits(pieces: list, edits: list, abbreviations: dict[str, set[str]], counts: collections.Counter) -> str | None:
    """Apply a unit's logged edits to its re-rendered pieces, accepting only edits ``noise.py`` can make;
    returns why not, or None.  Each edit must also lie inside one piece of the right kind: mined text for a
    typo, an abbreviation or a comma; the unit's own final-full-stop piece for a dropped full stop.  Never a
    slot fill or a link trigger."""
    if not isinstance(edits, list):
        return "edits_not_a_list"
    edited: list[tuple[int, int]] = []
    for e in edits:
        text = "".join(p.text for p in pieces)
        why = edit_problem(e, text, abbreviations, edited)
        if why:
            return why
        at, before, after = e["at"], e["before"], e["after"]
        kind = edit_kind(e)
        need = "punct" if kind == "punct:full_stop" else "bank"
        off, target = 0, None
        for q in pieces:
            if off <= at and at + len(before) <= off + len(q.text):
                target = q
                break
            off += len(q.text)
        if target is None or target.kind != need:
            return "edit_outside_mined_text"
        counts[kind] += 1
        if counts[kind] > RECORD_EDIT_LIMITS[kind]:
            return f"too_many_{kind}_edits_in_record"
        target.text = target.text[:at - off] + after + target.text[at - off + len(before):]
        d = len(after) - len(before)
        edited = [(s + d, x + d) if s >= at + len(before) else (s, x) for s, x in edited] + [(at, at + len(after))]
    return None


def _label_noise(prov: dict, allow: bool) -> tuple[dict[str, tuple], list[str]]:
    """{fact id: (from, to)} of accepted label flips, and problems.  Off unless ``allow``."""
    ln = prov.get("label_noise")
    if ln is None:
        return {}, []
    if not isinstance(ln, dict) or not isinstance(ln.get("flipped", []), list):
        return {}, ["label_noise_malformed"]
    rate, flipped = ln.get("rate", 0), ln.get("flipped", [])
    if not allow:
        bad = []
        if type(rate) not in (int, float) or rate != 0:
            bad.append("label_noise_rate_not_zero")
        if flipped:
            bad.append("label_noise_present")
        return {}, bad
    out = {}
    for x in flipped:
        if not (isinstance(x, dict) and isinstance(x.get("fact"), str)):
            return {}, ["label_noise_malformed"]
        out[x["fact"]] = (x.get("from"), x.get("to"))
    return out, []


def unit_problems(u: dict, raw: bytes, bank: BankIndex, by_id: dict[str, dict], claimed: dict[str, int], ui: int,
                  counts: collections.Counter, case_pair: dict | None, flips: dict[str, tuple],
                  clean_quotes: dict[str, str]) -> list[str]:
    """Replay one unit from the bank and compare bytes and labels (module doc, steps 2-6).  For an edited item
    sentence, the item quote as it was before the edits goes into ``clean_quotes`` (``meta.noise.edited_items``
    must be exactly these, so that field cannot carry text of its own either)."""
    kind, bid = u.get("kind"), u.get("bank_id")
    a, b = u["byte_start"], u["byte_end"]
    table = bank.by_kind.get(kind) if isinstance(kind, str) else None
    if table is None:
        return [f"unit_kind_unknown:{kind!r}"]
    entry = table.get(bid) if isinstance(bid, str) else None
    if entry is None:
        return [f"unit_not_in_bank:{kind}:{bid!r}"]
    if kind != "header" and entry.get("kind") != kind:
        return [f"unit_kind_differs_from_bank:{bid}"]
    fills, edits, fids = u.get("fills"), u.get("edits"), u.get("facts")
    if not (isinstance(fills, list) and all(isinstance(f, dict) and set(f) == FILL_KEYS and isinstance(f["text"], str)
                                            and isinstance(f["slot"], str) and isinstance(f["value_id"], str) for f in fills)):
        return [f"unit_fills_malformed:{bid}"]
    if not (isinstance(fids, list) and all(isinstance(x, str) for x in fids)):
        return [f"unit_facts_malformed:{bid}"]
    if kind == "header":
        if fills or edits or fids:
            return [f"header_with_fills_edits_or_facts:{bid}"]
        return [] if raw[a:b] == header_text(entry).encode("utf-8") else [f"unit_text_differs_from_bank:{bid}"]
    pattern = entry["pattern"]
    slot_tokens = [m.group(1) for m in TOKEN.finditer(pattern) if m.group(2) is None]
    if [f["slot"] for f in fills] != slot_tokens:
        return [f"fills_differ_from_pattern_slots:{bid}"]
    origs = entry.get("slots") or []
    if kind == "structural" and [o.get("slot") for o in origs] != slot_tokens:
        return [f"bank_slots_misaligned:{bid}"]
    bad = []
    for j, f in enumerate(fills):
        why = fill_problem(f, kind, origs[j] if kind == "structural" else None, bank, case_pair)
        if why:
            bad.append(f"{why}:{bid}")
    if bad:
        return bad
    try:
        pieces, tokens, _ = layout(pattern, [f["text"] for f in fills])
    except DataError as ex:
        return [f"layout:{ex}:{bid}"]
    body = [i for i, p in enumerate(pieces) if p.kind != "punct"]
    clean_item = "".join(pieces[i].text for i in range(body[0], body[-1] + 1)) if kind == "item" and body else None
    why = replay_edits(pieces, edits if edits is not None else [], bank.abbreviations, counts)
    if why:
        return [f"edit_rejected:{why}:{bid}"]
    unit_text = "".join(p.text for p in pieces)
    if raw[a:b] != unit_text.encode("utf-8"):
        return [f"unit_text_differs_from_bank:{bid}"]
    # character offsets of the pieces -> absolute byte offsets
    cuts, c = [], 0
    for p in pieces:
        cuts.append((c, c + len(p.text)))
        c += len(p.text)
    bspans = [(a + s, a + e) for s, e in char_to_byte_offsets(unit_text, cuts)]
    # the facts this unit must carry, derived from the bank entry (never from the record)
    want: list[tuple[str, str | None, dict | None, str | None, tuple[int, int]]] = []  # predicate, value, attrs, link?, span
    if kind == "item":
        want.append((entry["predicate"], entry["value"], None, None, (bspans[body[0]][0], bspans[body[-1]][1])))
    for slot, pi in tokens:
        if slot == "LINK":
            want.append(("drug_ae_link", None, None, "LINK", bspans[pi]))
        else:
            pred, value, attrs = SLOT_FACT[slot]
            want.append((pred, value, attrs, slot, bspans[pi]))
    if len(fids) != len(want):
        return [f"unit_labels_differ_from_bank:{bid}"]
    if kind == "item":
        bs, be = want[0][4]
        if raw[bs:be].decode("utf-8", "replace") != clean_item:
            clean_quotes[fids[0]] = clean_item
    first = {s: next((fid for fid, w in zip(fids, want, strict=True) if w[3] == s), None) for s in ("DRUG", "AE")}
    for fid, (pred, value, attrs, tag, (bs, be)) in zip(fids, want, strict=True):
        f = by_id.get(fid)
        if f is None:
            bad.append(f"unit_label_missing:{bid}")
            continue
        if fid in claimed:
            bad.append("fact_claimed_by_two_units")
        claimed[fid] = ui
        got_value = f.get("value")
        if pred in ITEM_PREDICATES and fid in flips:
            frm, to = flips[fid]
            if frm != value or to != got_value:
                bad.append(f"label_flip_not_from_bank_value:{bid}")
            got_value = value
        if (f.get("predicate"), f.get("polarity"), got_value) != (pred, "present", value):
            bad.append(f"fact_label_differs_from_bank:{bid}")
        if f.get("attrs") != attrs or ("attrs" in f and attrs is None):
            bad.append(f"fact_attrs_differ_from_bank:{bid}")
        want_args = {"drugs": [first["DRUG"]], "events": [first["AE"]]} if tag == "LINK" else None
        if f.get("args") != want_args or ("args" in f and want_args is None):
            bad.append(f"fact_args_differ:{bid}")
        if (f.get("byte_start"), f.get("byte_end")) != (bs, be):
            bad.append(f"fact_span_differs_from_bank:{bid}")
    return bad


def scan_template_record(r: dict, bank: BankIndex | None = None, allow_label_noise: bool = False) -> list[str]:
    """Trace every byte of a template record to a mined unit, a declared slot value or listed glue, and every
    label to the bank (module doc).  Returns the problems; empty means attributed."""
    bank = bank or default_bank()
    text = r.get("text")
    if type(text) is not str:
        return ["text"]
    raw = text.encode("utf-8")
    prov = r.get("provenance")
    if not (isinstance(prov, dict) and isinstance(prov.get("units"), list) and prov["units"]
            and isinstance(prov.get("glue"), list)):
        return ["template_without_unit_provenance"]
    facts = r.get("facts") if isinstance(r.get("facts"), list) else []
    by_id = {f["id"]: f for f in facts if isinstance(f, dict) and isinstance(f.get("id"), str)}
    meta = r.get("meta") if isinstance(r.get("meta"), dict) else {}
    pid = meta.get("pair_id")
    case_pair = bank.pairs.get(pid) if isinstance(pid, str) else None
    flips, bad = _label_noise(prov, allow_label_noise)
    units, glue = prov["units"], prov["glue"]
    # -- 1. layout: units tile the text with exactly one listed separator between neighbours ------------------
    if len(glue) != len(units) - 1:
        bad.append("glue_count_differs_from_unit_gaps")
    pos, ranges_ok = 0, True
    for i, u in enumerate(units):
        if i:
            g = glue[i - 1] if i - 1 < len(glue) else None
            if not (isinstance(g, list) and len(g) == 3 and type(g[0]) is int and type(g[1]) is int and isinstance(g[2], str)):
                bad.append("glue_malformed")
                ranges_ok = False
                break
            gs, ge, gt = g
            if gt not in GLUE_SEPARATORS:
                bad.append(f"glue_not_listed:{gt[:20]!r}")
            if gs != pos or ge != gs + len(gt.encode("utf-8")) or raw[gs:ge] != gt.encode("utf-8"):
                bad.append("glue_bytes_differ")
                ranges_ok = False
                break
            pos = ge
        if not (isinstance(u, dict) and type(u.get("byte_start")) is int and type(u.get("byte_end")) is int):
            bad.append("unit_malformed")
            ranges_ok = False
            break
        if u["byte_start"] != pos or not pos < u["byte_end"] <= len(raw):
            bad.append("units_do_not_tile_the_text")
            ranges_ok = False
            break
        pos = u["byte_end"]
    if ranges_ok and pos != len(raw):
        bad.append("unattributed_bytes_after_last_unit")
    if not ranges_ok:
        return bad
    # -- 2-6. every unit replayed from the bank -----------------------------------------------------------
    claimed: dict[str, int] = {}
    counts: collections.Counter = collections.Counter()
    clean_quotes: dict[str, str] = {}
    for ui, u in enumerate(units):
        bad += unit_problems(u, raw, bank, by_id, claimed, ui, counts, case_pair, flips, clean_quotes)
    noise_meta = meta.get("noise") if isinstance(meta.get("noise"), dict) else {}
    if noise_meta.get("edited_items", {}) != clean_quotes:
        bad.append("meta_edited_items_differ_from_replay")
    if set(by_id) - set(claimed) or len(by_id) != len(facts):
        bad.append("fact_without_a_bank_unit")
    if set(flips) - set(claimed):
        bad.append("label_flip_of_unknown_fact")
    return bad


# ---------------------------------------------------------------------------
# Shape checks for the tiers that are not scanned against the bank
# ---------------------------------------------------------------------------
SHA256_RE = re.compile(r"[0-9a-f]{64}")
PHEE_PROVENANCE = {"source": "mneb/phee", "upstream": "ZhaoyueSun/PHEE", "licence": "MIT"}
#: sha256 of the raw PHEE files (mneb/phee @ 2691a66f, as pinned in reproduce.sh)
PHEE_SHA256 = {"train": "10966bc3204b160904742d0d5cfece1f47ecb8aa5424a1b6cd34e9ad4619203d",
               "validation": "8412639db107123fca8e93be97aad9509c2d748473388a872e26cbba33cc8751",
               "test": "bb0c62089affb9c454cb314c3eae90f0c4f9d62707c37eace7d5e9666a58e90c"}


def template_markers(r: dict) -> bool:
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    return (str(r.get("id", "")).startswith("tpl-") or "units" in prov or "glue" in prov
            or prov.get("generator") == "synth.py")


def is_llm(r: dict) -> bool:
    rid, gen = r.get("id"), (r.get("provenance") or {}).get("generator") if isinstance(r.get("provenance"), dict) else None
    return r.get("tier") == "llm_synth" or (type(rid) is str and rid.startswith("ls-")) or gen == "llm_synth/ingest.py"


def real_record_problems(r: dict) -> list[str]:
    """A ``real_naranjo`` record skips the bank scan, so it must look like one thing only: a canonicalised
    open-access article (valid PMCID, canonical-text sha256) with no template marker."""
    bad = []
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    pm = prov.get("pmcid")
    if not (isinstance(pm, str) and PMCID_RE.fullmatch(pm)):
        bad.append("real_without_valid_pmcid")
    cs = prov.get("canonical_text_sha256")
    if not (isinstance(cs, str) and SHA256_RE.fullmatch(cs)):
        bad.append("real_without_canonical_text_sha256")
    if template_markers(r):
        bad.append("real_with_template_markers")
    return bad


def phee_record_problems(r: dict) -> list[str]:
    """A ``phee`` record skips the bank scan: its provenance must be exactly PHEE's and its id its row."""
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    row = prov.get("row")
    if {k: v for k, v in prov.items() if k != "row"} != PHEE_PROVENANCE or type(row) is not int or row < 0:
        return ["phee_provenance"]
    if r.get("id") != f"phee-{r.get('split')}-{row:05d}":
        return ["phee_id_not_its_row"]
    if template_markers(r) or is_real(r):
        return ["phee_with_template_or_real_markers"]
    return []


_PHEE_ROWS: dict[tuple[str, str], list[str] | None] = {}


def verify_phee_source(r: dict, phee_dir: Path) -> list[str]:
    """Re-run ``ingest_phee.convert_record`` on the raw row (pinned file hash) and require equality."""
    import ingest_phee

    split = r.get("split")
    if split not in PHEE_SHA256:
        return ["phee_split"]
    key = (str(phee_dir), split)
    if key not in _PHEE_ROWS:
        try:
            data = (phee_dir / f"{split}.jsonl").read_bytes()
        except OSError:
            _PHEE_ROWS[key] = None
        else:
            # the rows ingest_phee enumerated: text-mode lines (universal newlines), counted from 0
            _PHEE_ROWS[key] = (data.decode("utf-8").replace("\r\n", "\n").replace("\r", "\n").split("\n")
                               if sha256_hex(data) == PHEE_SHA256[split] else None)
    rows = _PHEE_ROWS[key]
    if rows is None:
        return ["phee_raw_missing_or_hash_differs"]
    row = r["provenance"]["row"]
    if row >= len(rows) or not rows[row].strip():
        return ["phee_row_missing"]
    again = ingest_phee.convert_record(json.loads(rows[row]), split, row, collections.Counter())
    return [] if again == r else ["phee_record_differs_from_source"]


def verify_against_spec(r: dict, spec: dict | None) -> list[str]:
    """A ``llm_synth`` record must be exactly what its spec asked for (hash, fact list, labels)."""
    import make_specs

    if spec is None:
        return ["no_spec_for_record"]
    stored = spec.get("spec_sha256")
    if make_specs.spec_hash(spec) != stored or r.get("provenance", {}).get("spec_sha256") != stored:
        return ["spec_sha256"]
    want = [(f["id"], f["predicate"], f["polarity"], f["value"], f.get("attrs"), f.get("args")) for f in spec["facts"]]
    have = [(f["id"], f["predicate"], f["polarity"], f["value"], f.get("attrs"), f.get("args")) for f in r["facts"]]
    out = [] if want == have else ["facts_differ_from_spec"]
    # The record's own meta drives the silence / literal / patient checks in ls_checks, so it
    # must be the spec's, not whatever a hand-edited record claims.
    meta, prov = r.get("meta", {}), r.get("provenance", {})
    if prov.get("spec_id") != spec.get("spec_id") or r.get("id") != spec.get("spec_id"):
        out.append("spec_id_not_bound")
    for k in ("not_reported", "patient", "bucket"):
        if meta.get(k) != spec.get(k):
            out.append(f"meta_{k}_differs_from_spec")
    want_must = {f["id"]: f["must_contain"] for f in spec["facts"] if "must_contain" in f}
    if meta.get("must_contain") != want_must:
        out.append("meta_must_contain_differs_from_spec")
    return out


def check_record(r: dict, xml_dir: Path | None, specs: dict[str, dict] | None = None, bank: BankIndex | None = None,
                 *, phee_dir: Path | None = None, allow_label_noise: bool = False) -> tuple[list[str], bool]:
    """Returns (problems, was_real_but_unchecked).  Dispatch is by tier and fail-closed (module doc)."""
    try:
        p = verify_record(r)
        unchecked = False
        tier = r.get("tier")
        if tier not in TIERS:
            p.append(f"tier_not_allowed:{tier!r}"[:80])
        if tier == "template":
            p += scan_template_record(r, bank, allow_label_noise)
        elif template_markers(r):
            p.append("template_markers_on_a_non_template_tier")
        if tier == "phee":
            p += phee_record_problems(r)
            if phee_dir is not None and not p:
                p += verify_phee_source(r, phee_dir)
        if tier == "real_naranjo":
            p += real_record_problems(r)
        # Run the llm_synth checks on anything that looks like one, whatever its stated tier,
        # so relabelling an ls- record as "template" does not skip them.
        if is_llm(r):
            p += ls_checks.record_problems(r)
            if specs is not None:
                p += verify_against_spec(r, specs.get(r.get("id")))
        if is_real(r):
            if xml_dir is None:
                unchecked = True
            else:
                p += verify_source(r, xml_dir)
        return p, unchecked
    except (KeyError, TypeError, AttributeError, ValueError, OSError, IndexError) as e:
        return [f"malformed:{e.__class__.__name__}"], False


def open_text(path: str):
    return gzip.open(path, "rt", encoding="utf-8") if path.endswith(".gz") else open(path, encoding="utf-8")


def main(argv: list[str]) -> int:
    args = list(argv)
    xml_dir = None
    if "--xml-dir" in args:
        i = args.index("--xml-dir")
        xml_dir = Path(args[i + 1])
        del args[i:i + 2]
    specs = None
    if "--llm-specs" in args:
        i = args.index("--llm-specs")
        specs = {}
        for ln in Path(args[i + 1]).read_text(encoding="utf-8").splitlines():
            if ln.strip():
                sp = json.loads(ln)
                specs[sp["spec_id"]] = sp
        del args[i:i + 2]
    bank_dir = None
    if "--bank-dir" in args:
        i = args.index("--bank-dir")
        bank_dir = Path(args[i + 1])
        del args[i:i + 2]
    phee_dir = None
    if "--phee-dir" in args:
        i = args.index("--phee-dir")
        phee_dir = Path(args[i + 1])
        del args[i:i + 2]
    # a real record that was not checked against its source XML FAILS unless this is passed
    allow_unchecked_real = "--allow-unchecked-real" in args
    allow_label_noise = "--allow-label-noise" in args
    args = [x for x in args if x not in ("--allow-unchecked-real", "--allow-label-noise")]
    bank = BankIndex(Bank.load(bank_dir)) if bank_dir is not None else None
    bad = n = nreal = unchecked = total = ntemplate = nphee = 0
    real_ids: set[str] = set()
    for path in args:
        try:
            fh = open_text(path)
        except OSError as e:
            bad += 1
            print(path, [f"io:{e.__class__.__name__}"])
            continue
        with fh:
            while True:
                try:
                    ln = fh.readline(MAX_LINE + 1)
                except (OSError, EOFError, UnicodeDecodeError, zlib.error) as e:
                    bad += 1
                    print(path, [f"read_error:{e.__class__.__name__}"])
                    break
                if not ln:
                    break
                total += len(ln)
                if total > MAX_TOTAL:
                    bad += 1
                    print(path, ["total_size_limit"])
                    return 1
                if len(ln) > MAX_LINE:
                    bad += 1
                    print(path, ["line_too_long"])
                    break  # the rest of the file cannot be framed reliably
                if not ln.strip():
                    continue
                n += 1
                try:
                    r = json.loads(ln)
                except (json.JSONDecodeError, RecursionError):  # deep nesting fails the line
                    bad += 1
                    print(f"{path}:{n}", ["json"])
                    continue
                if not isinstance(r, dict):
                    bad += 1
                    print(f"{path}:{n}", ["not_an_object"])
                    continue
                p, unc = check_record(r, xml_dir, specs, bank, phee_dir=phee_dir, allow_label_noise=allow_label_noise)
                if unc and not allow_unchecked_real:
                    p = [*p, "real_not_checked_against_source"]
                nreal += is_real(r)
                ntemplate += r.get("tier") == "template"
                nphee += r.get("tier") == "phee"
                if str(r.get("id", "")).startswith("real-"):
                    real_ids.add(r["id"])
                unchecked += unc
                if p:
                    bad += 1
                    print(repr(r.get("id")), p)  # repr: a tampered id cannot emit terminal escapes
    manifest = Path(__file__).resolve().parent / "data" / "real_naranjo_stats.json"
    if any(Path(p).name == "real_naranjo.jsonl.gz" for p in args):
        # Checked even when no real record was seen (all deleted) and when the stats file
        # is missing: either way the real tier is not what was committed.
        try:
            expected = set(json.loads(manifest.read_text()).get("ids", []))
        except (OSError, ValueError, AttributeError):
            expected = None
        if expected is None:
            bad += 1
            print("real ids: data/real_naranjo_stats.json missing or unreadable")
        elif real_ids != expected:  # a real record cannot silently disappear, appear or be renamed
            bad += 1
            print("real ids differ from data/real_naranjo_stats.json:", sorted(real_ids ^ expected)[:5])
    if unchecked:
        print(f"{'WARN' if allow_unchecked_real else 'FAIL'}: {unchecked} real_naranjo record(s) were NOT checked against "
              "the source XML (pass --xml-dir; --allow-unchecked-real makes this a warning)", file=sys.stderr)
    if nphee and phee_dir is None:
        print(f"WARN: {nphee} phee record(s) were shape-checked only, NOT re-derived from the raw PHEE rows "
              "(pass --phee-dir raw/phee)", file=sys.stderr)
    print(f"{n} examples ({nreal} real; {nreal - unchecked} checked against source; {ntemplate} template, each byte "
          f"traced to a mined unit, a declared slot value or listed glue; {nphee} phee, "
          f"{nphee if phee_dir is not None else 0} re-derived from raw PHEE), {bad} failing")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

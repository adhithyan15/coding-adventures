"""verify_dataset.py -- re-check dataset files with no model and no network.

    python3 verify_dataset.py data/*.jsonl.gz [--xml-dir raw/epmc] [--phee-dir raw/phee] [--bank-dir DIR]
                              [--silver-xml-dir DIR] [--allow-unchecked-silver]
                              [--llm-specs specs.jsonl] [--allow-unchecked-real] [--allow-unchecked-phee]
                              [--allow-llm-synth] [--allow-label-noise] [--allow-unpinned-files] [--allow-subset]

**The data directory is closed** (``data_tree_problems``, always run).  Every file under ``data/`` (walked
recursively, hidden files included, symlinks and special files refused) must be ``manifest.json`` itself or a file
the manifest pins: ``files_sha256``, ``aux_sha256`` (``phee_stats.json``, ``real_naranjo_stats.json``) or
``phrasebank_sha256`` (under ``phrasebank/``); every pinned file must exist; every ``aux_sha256`` file must be the
pinned bytes.  An extra phrase-bank table, a stats file with prose in it or a stray ``data/extra.jsonl`` fails even
though no check reads it.

**Every pinned file is checked** (``main``).  Each ``files_sha256`` entry must be among the files given on the command
line (by name, with the pinned bytes): deleting a pinned file, or leaving it off the command line, fails unless
``--allow-subset`` (a WARN, for tests and partial runs).  The real-id completeness check (below) runs whenever the
manifest pins ``real_naranjo.jsonl.gz``, not only when a real file or record is seen.

**Container first.**  Each file's bytes must be the ones ``data/manifest.json`` (``files_sha256``) pins under
its name (``file_pin_problems``; ``--allow-unpinned-files`` turns that into a WARN, for test and scratch files).
A ``.gz`` file must be one gzip member as ``gzip.GzipFile`` writes it (``gunzip_strict``: no FEXTRA, FCOMMENT,
FHCRC or reserved flags, an FNAME only if it is the file's own name, no second member, no trailing byte, CRC and
length right).  Every line must be strict JSON (duplicate keys and NaN / Infinity refused) and byte-for-byte
``common.dumps(record) + "\\n"`` (``parse_line``); a malformed line, including one whose integer overflows
``int`` parsing, fails that line and the run goes on.  Record ids are unique across all the files of a run.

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
  must be the pinned one); the record must equal it exactly.  Without ``--phee-dir`` PHEE records FAIL
  (``phee_not_checked_against_source``) unless ``--allow-unchecked-phee`` turns that into a WARN.

Template markers (a ``tpl-`` id, unit provenance, glue, generator ``synth.py``) on any non-template tier fail,
and so do real markers on any non-real tier.  ``llm_synth`` records fail (``llm_synth_not_allowed``) unless
``--allow-llm-synth``, which is refused without ``--llm-specs`` (exit 2).  Each record must sit in its own
tier's file (``file_problems``: ``template.jsonl``, ``real_naranjo.jsonl``, ``llm_synth.jsonl``,
``phee_<split>.jsonl``, each optionally ``.gz``).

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
   Label noise fails unless ``--allow-label-noise`` (then only listed flips from the bank value pass);
7. the schema is closed (``RECORD_KEYS``, ``META_KEYS``, ``PROVENANCE_KEYS``, ``UNIT_KEYS``, ``NOISE_KEYS``,
   ``OP_KEYS``, ``FACT_KEYS``; fills ``{slot, value_id, text}``) and nothing outside the bytes is trusted: the id
   and split are recomputed from seed and index, ``meta.pair_id`` must be a bank pair, ``meta.case`` gives the
   one age and sex every AGE / SEX fill and every gendered bank sentence must agree with, unit ``flags`` and
   ``meta.noise.ops`` are recomputed from the replay, and ``meta.gold`` (and ``gold_clean``, flips reversed) is
   recomputed by ``rulebook/naranjo.py`` from the facts, ``sampled_items`` / ``contradiction`` from the item
   units;
8. each phrase-bank file's sha256 (``stats.json`` included) equals ``data/manifest.json``, hashed from the very
   bytes ``Bank.load`` parsed (``bank_integrity``);
9. **regeneration**, an independent second check (``regeneration_problems``): the record must be byte-identical
   (``common.dumps``) to ``synth.build_one`` run again on that bank with the run pinned in ``data/manifest.json``
   (``template_run``: seed, n, noise profile, hard rate, label-noise rate) and the record's index (an ``int`` in
   ``[0, n)``).  This binds what the scan cannot see: fact ids, the seed and other integers, the likely / sparse
   flips, ``meta.case`` of a record with no age or sex word, and ``8.0`` / ``True`` look-alikes.

``real_naranjo`` manifest binding (always, with or without ``--xml-dir``): ``data/real_naranjo_stats.json`` must be
the bytes ``data/manifest.json`` pins (``aux_sha256``); the id is ``real-<pmcid>``, the pmcid is in it, and
``sha256(text)`` equals both its canonical sha256 and ``provenance.canonical_text_sha256``; the search metadata
(doi, title, journal, pubType, firstPublicationDate: the CC BY attribution and the cut-off date) equals its
per-PMCID pin (``provenance_metadata``), and the date is a ``YYYY-MM-DD`` before the cut-off; whenever a real
record is seen (whatever the file is called) the set of real ids must equal the stats'.

``real_naranjo`` source re-derivation (``--xml-dir``, a directory of ``PMC<id>.xml``):
  * the PMCID matches ``PMC[0-9]{1,10}`` *before* it is used in a path;
  * ``xml_dir/index.json`` (the fetch's own index, validated as ``extract_real.main`` does) has an entry for it:
    that entry, never the record, supplies the search metadata ``extract_doc`` copies and tests;
  * the XML has no ``<!ENTITY``, its sha256 equals the record, its ``<license>`` is cc by /
    cc by-sa and the index's date is before 2026-07-01;
  * ``canon_tables.canonicalize(xml)`` hashes to ``canonical_text_sha256`` and is the record's text;
  * every fact range is re-checked (strict) and the facts are recomputed from the XML by
    ``extract_real.extract_doc`` and must equal the stored facts exactly, then the whole record.
    "Equal" is ``common.dumps`` bytes (``recomputation_problems``), never Python ``==``: ``1``, ``1.0`` and ``true``
    are equal in Python, so ``==`` would let a bit ride in the type of a number.  ``verify_phee_source`` compares the
    same way.
Without ``--xml-dir`` such records FAIL (they were not checked against the source) unless
``--allow-unchecked-real`` turns that into a WARN.

``real_silver`` (README 12.6; ``silver_record_problems``, always): closed schema; id ``silver-<pmcid>`` and the
real tier's split rule; neither the PMCID nor the DOI is a ``benchmark/MANIFEST.json`` case (dev or test); the
PMCID, text sha256 and search metadata pinned in ``data/real_silver_stats.json``; the date before the cut-off; the
model output for the PMCID in ``data/real_silver_llm.jsonl`` (both files pinned in ``aux_sha256``) hashing to
``provenance.llm.output_sha256``, for this text, these asked items, the pinned model and the committed prompt
bundle; and the record byte-identical to ``build_silver.assemble`` re-run on (its text, its table answers, that
output), so every label is a quote the model gave that is a unique byte range of the narrative.  With
``--silver-xml-dir`` (``verify_silver_source``) the record is recomputed from the XML (guards, sha256, licence,
index date, text, ``extract_real.extract_doc`` gold); without it a silver record FAILS unless
``--allow-unchecked-silver``.  A silver marker (``silver-`` id, ``real_report_silver`` kind, an ``llm`` provenance
block) on any other tier fails, and the set of silver ids must equal the stats'.  I/O errors fail the record, they do
not abort the run.  Exit 1 on any failure.
"""

from __future__ import annotations

import collections
import hashlib
import json
import os
import re
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "llm_synth"))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "rulebook"))
import ls_checks  # noqa: E402
import naranjo  # noqa: E402
from common import (  # noqa: E402
    ITEM_PREDICATES,
    PMCID_RE,
    TIERS,
    DataError,
    char_to_byte_offsets,
    dumps,
    sha256_hex,
    verify_record,
    verify_span,
    xml_reject_reason,
)
from noise import PROFILES, RECORD_EDIT_LIMITS, edit_kind, edit_problem  # noqa: E402
from phrasebank.bank import Bank  # noqa: E402
from render import ADJ_SEX, AGE_MAX, AGE_MIN, NOUN_SEX, TOKEN, YEAR_SHAPE, header_text, layout  # noqa: E402
from templates import GLUE_SEPARATORS, SLOT_FACT  # noqa: E402

MAX_LINE = 8 * 1024 * 1024  # one record; the largest genuine record is ~0.2 MB
MAX_TOTAL = 512 * 1024 * 1024  # decompressed bytes per run (a gzip bomb stops here)


def is_silver(r: dict) -> bool:
    """A ``real_silver`` record, or anything carrying one of its markers (README 12.6), whatever its tier says."""
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    return (r.get("tier") == "real_silver" or str(r.get("id", "")).startswith("silver-")
            or prov.get("kind") == "real_report_silver" or "llm" in prov)


def is_real(r: dict) -> bool:
    """A ``real_naranjo`` record or anything with a real marker -- except a silver record, which carries a PMCID too and
    gets its own (stricter) branch; a silver marker on a ``real_naranjo`` record fails there."""
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    if is_silver(r) and r.get("tier") != "real_naranjo":
        return False
    return (r.get("tier") == "real_naranjo" or str(r.get("id", "")).startswith("real-")
            or prov.get("kind") == "real_report" or "pmcid" in prov or "canonical_text_sha256" in r)


def verify_source(r: dict, xml_dir: Path) -> list[str]:
    import canon_tables
    import extract_real as ex

    prov = r.get("provenance", {})
    pm = prov.get("pmcid")
    if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm):
        return ["bad_pmcid"]
    # The search metadata (date, pubType, title, doi, journal) comes from the fetch's own index, never from the
    # record: extract_doc copies it into provenance and tests the cut-off date and "is a case report" on it.
    docs = epmc_index(xml_dir)
    if docs is None:
        return ["epmc_index_missing_or_invalid"]
    meta = docs.get(pm)
    if not (isinstance(meta, dict) and meta.get("pmcid") == pm):
        return ["epmc_index_has_no_valid_entry_for_pmcid"]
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
    if not (isinstance(meta.get("firstPublicationDate"), str) and DATE_RE.fullmatch(meta["firstPublicationDate"])
            and meta["firstPublicationDate"] < ex.CUTOFF):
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

    again = ex.extract_doc(pm, xml, meta, collections.Counter())
    if again is None:
        bad.append("not_reproducible")
    else:
        bad += recomputation_problems(again, r)
    return bad


def recomputation_problems(again: dict, r: dict) -> list[str]:
    """A real record against its recomputation from the source, compared as ``common.dumps`` bytes (Python ``==``
    would accept ``1`` for ``1.0`` or ``true``).  Facts first, then the whole record: if the facts match, something
    else was edited -- the id, the split (moving a document into or out of test), meta (stated totals) or the search
    metadata (doi, title, journal, pubType, date: the CC BY attribution).  These are functions of the PMCID, the
    source XML and the fetch's index, so the whole record must recompute."""
    if dumps(again.get("facts")) != dumps(r.get("facts")):
        return ["facts_differ_from_recomputation"]
    if dumps(again) != dumps(r):
        return ["record_differs_from_recomputation:" + ",".join(sorted(
            k for k in set(again) | set(r) if dumps(again.get(k)) != dumps(r.get(k))))]
    return []


DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
_EPMC_INDEX: dict[str, dict | None] = {}


def epmc_index(xml_dir: Path) -> dict | None:
    """``xml_dir/index.json``'s ``docs`` (PMCID -> search metadata), validated as ``extract_real.main`` does: every
    key a PMCID and every entry an object naming that PMCID.  None if missing or malformed (each real record then
    fails: its metadata cannot be re-derived)."""
    key = str(Path(xml_dir).resolve())
    if key not in _EPMC_INDEX:
        try:
            docs = strict_json((Path(xml_dir) / "index.json").read_bytes().decode("utf-8")).get("docs")
            ok = isinstance(docs, dict) and all(
                isinstance(k, str) and PMCID_RE.fullmatch(k) and isinstance(v, dict) and v.get("pmcid") == k
                for k, v in docs.items())
            _EPMC_INDEX[key] = docs if ok else None
        except (OSError, ValueError, AttributeError, RecursionError):
            _EPMC_INDEX[key] = None
    return _EPMC_INDEX[key]


# ---------------------------------------------------------------------------
# Strict JSON: duplicate keys and non-finite numbers are refused (the last of two
# "text" keys would otherwise silently win, hiding the first in the file)
# ---------------------------------------------------------------------------
class DuplicateKeyError(ValueError):
    pass


class NonFiniteNumberError(ValueError):
    pass


def _object_no_duplicates(pairs: list[tuple[str, object]]) -> dict:
    d: dict = {}
    for k, v in pairs:
        if k in d:
            raise DuplicateKeyError(k)
        d[k] = v
    return d


def _no_constant(name: str) -> object:
    raise NonFiniteNumberError(name)


def strict_json(text: str) -> object:
    return json.loads(text, object_pairs_hook=_object_no_duplicates, parse_constant=_no_constant)


def parse_line(ln: str) -> tuple[dict | None, list[str]]:
    """One data line: strict JSON, an object, and byte-for-byte ``common.dumps(record) + "\\n"`` (every writer
    uses it), so nothing rides in whitespace, key order, escapes or number spelling.  A plain ``ValueError``
    (e.g. an integer over ``sys.int_max_str_digits``) fails the line, not the run."""
    try:
        r = strict_json(ln)
    except DuplicateKeyError:
        return None, ["json_duplicate_key"]
    except NonFiniteNumberError:
        return None, ["json_non_finite_number"]
    except (json.JSONDecodeError, RecursionError):  # deep nesting fails the line
        return None, ["json"]
    except ValueError:
        return None, ["json_value_error"]
    if not isinstance(r, dict):
        return None, ["not_an_object"]
    try:
        canonical = dumps(r) + "\n" == ln
    except (ValueError, RecursionError):
        return None, ["json_value_error"]
    return r, [] if canonical else ["line_not_canonical_json"]


# ---------------------------------------------------------------------------
# Container: the file's bytes are pinned and its gzip framing is the writers' own
# ---------------------------------------------------------------------------
GZ_FNAME = 0x08  # the only header flag the writers set (gzip.GzipFile records the file name)


def gunzip_strict(data: bytes, name: str, limit: int) -> tuple[bytes | None, list[str]]:
    """Decompress one gzip member written by ``gzip.GzipFile``.  Refused: FEXTRA / FCOMMENT / FHCRC / FTEXT or
    reserved flags (free bytes the reader would skip), an FNAME other than the file's own name, a second member or
    any trailing byte, a bad CRC or length, and more than ``limit`` decompressed bytes."""
    if len(data) < 18 or data[:3] != b"\x1f\x8b\x08":
        return None, ["gzip_header"]
    flg, pos = data[3], 10
    if flg & ~GZ_FNAME & 0xFF:
        return None, ["gzip_header_fields"]
    if flg & GZ_FNAME:
        end = data.find(b"\x00", pos)
        if end < 0 or data[pos:end] != name.removesuffix(".gz").encode("utf-8"):
            return None, ["gzip_header_fields"]
        pos = end + 1
    d = zlib.decompressobj(-zlib.MAX_WBITS)
    try:
        out = d.decompress(data[pos:], limit + 1)
    except zlib.error:
        return None, ["gzip_corrupt"]
    if len(out) > limit:
        return None, ["total_size_limit"]
    if not d.eof or len(d.unused_data) < 8:
        return None, ["gzip_truncated"]
    if len(d.unused_data) != 8:
        return None, ["gzip_extra_member_or_trailing_bytes"]
    crc, size = int.from_bytes(d.unused_data[:4], "little"), int.from_bytes(d.unused_data[4:], "little")
    if crc != zlib.crc32(out) or size != len(out) & 0xFFFFFFFF:
        return None, ["gzip_checksum"]
    return out, []


_MANIFEST: list[dict | None] = []


def manifest() -> dict | None:
    """``data/manifest.json`` (file pins, bank pins, the template run), or None if missing or malformed."""
    if not _MANIFEST:
        try:
            m = strict_json(_manifest_path().read_text(encoding="utf-8"))
            _MANIFEST.append(m if isinstance(m, dict) else None)
        except (OSError, ValueError, RecursionError):
            _MANIFEST.append(None)
    return _MANIFEST[0]


def data_dir() -> Path:
    return Path(__file__).resolve().parent / "data"


#: the manifest sections that pin files, and where their files live under data/
PIN_SECTIONS = (("files_sha256", ""), ("aux_sha256", ""), ("phrasebank_sha256", "phrasebank/"))


def pinned_paths(m: dict) -> dict[str, str] | None:
    """data/-relative path -> pinned sha256, over every pinning section; None if a section is missing."""
    out = {}
    for sec, prefix in PIN_SECTIONS:
        pins = m.get(sec)
        if not (isinstance(pins, dict) and pins and all(isinstance(k, str) and isinstance(v, str) for k, v in pins.items())):
            return None
        out.update({prefix + k: v for k, v in pins.items()})
    return out


def data_tree_problems(root: Path | None = None) -> list[str]:
    """The data directory is closed: every file under ``data/`` is ``manifest.json`` or a file the manifest pins, every
    pinned file exists, and the aux files (stats) are the pinned bytes.  Walked with ``os.walk`` (no symlinks followed;
    a symlink or a special file anywhere under data/ fails)."""
    root = Path(root) if root is not None else data_dir()
    m = manifest()
    pins = pinned_paths(m) if isinstance(m, dict) else None
    if pins is None:
        return ["data_tree:manifest_missing_or_without_pins"]
    bad: list[str] = []
    have: set[str] = set()
    # ``os.walk`` silently skips a directory it cannot list (onerror=None); an unreadable subdirectory would
    # then hide unpinned files and the closure check would pass.  Record every such error as a failure.
    def unreadable(err: OSError) -> None:
        bad.append(f"data_tree:unreadable:{err.filename!r}")

    for d, dirs, files in os.walk(root, followlinks=False, onerror=unreadable):
        for name in sorted(dirs + files):
            p = Path(d) / name
            rel = p.relative_to(root).as_posix()
            if p.is_symlink():
                bad.append(f"data_tree:symlink:{rel!r}")
            elif p.is_dir():
                continue
            elif not p.is_file():
                bad.append(f"data_tree:not_a_regular_file:{rel!r}")
            else:
                have.add(rel)
    want = set(pins) | {"manifest.json"}
    bad += [f"data_tree:file_not_pinned_by_manifest:{rel!r}" for rel in sorted(have - want)]
    bad += [f"data_tree:pinned_file_missing:{rel!r}" for rel in sorted(want - have)]
    for name, pin in sorted((m.get("aux_sha256") or {}).items()):
        if name in have and sha256_hex((root / name).read_bytes()) != pin:
            bad.append(f"data_tree:aux_sha256_differs:{name!r}")
    return bad


def file_pin_problems(name: str, data: bytes) -> list[str]:
    """A data file must be byte-for-byte the one ``data/manifest.json`` lists under its name."""
    pins = (manifest() or {}).get("files_sha256")
    if not isinstance(pins, dict) or name not in pins:
        return ["file_not_in_manifest"]
    return [] if hashlib.sha256(data).hexdigest() == pins[name] else ["file_sha256_differs_from_manifest"]


# ---------------------------------------------------------------------------
# Template tier: byte attribution against the phrase bank
# ---------------------------------------------------------------------------
UNIT_KINDS = ("header", "structural", "item", "trap", "distractor")
ENTITY_SLOTS = ("DRUG", "AE", "CDRUG")  # filled from the case's mined pair; the only slots outside structural units
SHAPED_SLOTS = ("AGE", "DOSE", "FREQ", "ROUTE", "DUR", "ONSET")  # value row must have the replaced span's shape
FILL_KEYS = {"slot", "value_id", "text"}
SEX_WORDS = {True: {"man", "woman", "boy", "girl"}, False: {"male", "female"}}  # noun slot / adjective slot (Case.fill)
CHILD_AGE = 16  # Case.fill: "boy"/"girl" below this age, "man"/"woman" from it


def sex_word(noun: bool, sex: str, age: int) -> str:
    """The one word ``Case.fill`` writes for a SEX slot (noun or adjective) of a case of this sex and age."""
    if not noun:
        return "male" if sex == "m" else "female"
    if age < CHILD_AGE:
        return "boy" if sex == "m" else "girl"
    return "man" if sex == "m" else "woman"


# The closed schema of a template record (``synth.build_one``).  Any other key, anywhere, fails: free text
# cannot ride along in a field the byte scan does not read.
RECORD_KEYS = {"id", "tier", "split", "text", "text_sha256", "facts", "meta", "provenance"}
FACT_KEYS = {"id", "predicate", "polarity", "value", "quote", "byte_start", "byte_end"}
FACT_OPTIONAL = {"attrs", "args"}
PROVENANCE_KEYS = {"generator", "seed", "index", "bank", "units", "glue", "label_noise", "hard_rate"}
META_KEYS = {"sampled_items", "contradiction", "likely", "sparse", "gold", "pair_id", "case", "noise"}
UNIT_KEYS = {"kind", "bank_id", "fills", "flags", "byte_start", "byte_end", "edits", "facts"}
NOISE_KEYS = {"profile", "ops", "edited_items"}
OP_KEYS = {"typo": {"op", "kind", "bank_id", "word_before", "word_after"}, "abbrev": {"op", "abbreviation_id", "bank_id"},
           "punct": {"op", "what", "bank_id"}, "distract": {"op", "bank_id", "kind", "at_section", "at_index"},
           "duplicate": {"op", "bank_id", "at_section", "at_index"}, "reorder": {"op", "what"}}
TYPO_KINDS = {"swap", "drop", "double", "neighbour"}
OP_MAX = {"distract": 2, "duplicate": 1, "reorder": 1}  # apply_noise: rng.choice([1, 1, 2]) distractors, one of the others


def _manifest_path() -> Path:
    return Path(__file__).resolve().parent / "data" / "manifest.json"


def bank_integrity(src: Bank | Path) -> list[str]:
    """The phrase-bank files must be exactly the ones ``data/manifest.json`` lists (sha256, ``stats.json``
    included): the scan is only as good as the bank it trusts.  Given a loaded ``Bank``, the hashes are of the very
    bytes it parsed (``Bank.file_sha256``), so the files cannot change between the check and the use."""
    want = (manifest() or {}).get("phrasebank_sha256")
    if not isinstance(want, dict) or not want:
        return ["bank_manifest_missing"]
    if isinstance(src, Bank):
        have = dict(src.file_sha256)
    else:
        files = [*sorted(Path(src).glob("*.jsonl.gz")), *[Path(src) / n for n in ("stats.json",) if (Path(src) / n).exists()]]
        have = {p.name: sha256_hex(p.read_bytes()) for p in files}
    return [f"bank_file_sha256_differs:{n}" for n in sorted(set(want) | set(have)) if want.get(n) != have.get(n)]


class BankIndex:
    """The phrase bank, indexed the way the scan needs it: one table per unit kind (so an item sentence
    claimed as a trap is *not found*), pairs, value rows and the abbreviation map.  ``integrity`` holds the
    problems found comparing the bank files with ``data/manifest.json`` (every template record fails on them)."""

    def __init__(self, bank: Bank, check_files: bool = True):
        self.bank = bank  # regeneration (``regeneration_problems``) runs the generator on this same bank
        self.integrity = bank_integrity(bank) if check_files else []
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
        self.abbreviation_ids: dict[tuple[str, str], str] = {}
        for a in bank.abbreviations:
            self.abbreviations[a["full"].lower()].add(a["abbr"])
            self.abbreviation_ids[(a["full"].lower(), a["abbr"])] = a["id"]


_DEFAULT_BANK: list[BankIndex] = []


def default_bank() -> BankIndex:
    if not _DEFAULT_BANK:
        _DEFAULT_BANK.append(BankIndex(Bank.load()))
    return _DEFAULT_BANK[0]


def fill_problem(f: dict, kind: str, orig: dict | None, bank: BankIndex, case_pair: dict | None,
                 case: dict | None = None) -> str | None:
    """Why fill ``f`` is not a declared bank value of its slot's type, or None.  ``orig`` is the bank's
    record of the span the slot replaced (structural sentences only); ``case_pair`` the record's mined pair;
    ``case`` the record's sampled ``{age, sex}`` (``meta.case``): one age and one sex per record."""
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
        if text != value or text not in SEX_WORDS[o in NOUN_SEX]:
            return "fill_sex_word"
        if case is not None and text != sex_word(o in NOUN_SEX, case["sex"], case["age"]):
            return "fill_sex_word_differs_from_case"  # wrong sex, or boy/girl at 16+ / man/woman under 16
        return None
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
        if not ok:
            return "fill_age_not_the_value_with_a_sampled_age"
        return None if case is None or int(mid) == case["age"] else "fill_age_differs_from_case"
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


def _number(x: object) -> bool:
    return type(x) in (int, float) and x == x  # not bool, not NaN


def _label_noise(prov: dict, allow: bool) -> tuple[dict[str, tuple], list[str]]:
    """{fact id: (from, to)} of accepted label flips, and problems.  Off unless ``allow``."""
    ln = prov.get("label_noise")
    if not (isinstance(ln, dict) and set(ln) == {"rate", "flipped"} and isinstance(ln["flipped"], list)
            and _number(ln["rate"]) and 0 <= ln["rate"] <= 1):
        return {}, ["label_noise_malformed"]
    rate, flipped = ln["rate"], ln["flipped"]
    if not allow:
        bad = []
        if rate != 0:
            bad.append("label_noise_rate_not_zero")
        if flipped:
            bad.append("label_noise_present")
        return {}, bad
    out = {}
    for x in flipped:
        if not (isinstance(x, dict) and set(x) == {"fact", "from", "to"} and isinstance(x["fact"], str)) or x["fact"] in out:
            return {}, ["label_noise_malformed"]
        out[x["fact"]] = (x["from"], x["to"])
    return out, []


class Replay:
    """What the unit-by-unit replay of one record found, for the record-level checks (ops, meta)."""

    def __init__(self) -> None:
        self.claimed: dict[str, int] = {}
        self.counts: collections.Counter = collections.Counter()  # edits per kind (RECORD_EDIT_LIMITS)
        self.clean_quotes: dict[str, str] = {}
        self.edit_ops: collections.Counter = collections.Counter()  # what meta.noise.ops must say about the edits
        self.distractors: collections.Counter = collections.Counter()  # (bank id, distractor kind)
        self.duplicates: list[str] = []  # bank ids of units that are noise duplicates
        self.items: list[tuple[str, str]] = []  # (predicate, bank value) of every item unit
        self.n_edits = 0


def unit_problems(u: dict, raw: bytes, bank: BankIndex, by_id: dict[str, dict], ui: int, case_pair: dict | None,
                  case: dict | None, flips: dict[str, tuple], rp: Replay) -> list[str]:
    """Replay one unit from the bank and compare bytes, labels and flags (module doc, steps 2-6).  For an edited
    item sentence, the item quote as it was before the edits goes into ``rp.clean_quotes``
    (``meta.noise.edited_items`` must be exactly these, so that field cannot carry text of its own either)."""
    if set(u) != UNIT_KEYS:
        return ["unit_keys"]
    kind, bid = u.get("kind"), u.get("bank_id")
    a, b = u["byte_start"], u["byte_end"]
    table = bank.by_kind.get(kind) if isinstance(kind, str) else None
    if table is None:
        return [f"unit_kind_unknown:{kind!r}"[:80]]
    entry = table.get(bid) if isinstance(bid, str) else None
    if entry is None:
        return [f"unit_not_in_bank:{kind}:{bid!r}"[:80]]
    if kind != "header" and entry.get("kind") != kind:
        return [f"unit_kind_differs_from_bank:{bid}"]
    fills, edits, fids, flags = u["fills"], u["edits"], u["facts"], u["flags"]
    if not (isinstance(fills, list) and all(isinstance(f, dict) and set(f) == FILL_KEYS and isinstance(f["text"], str)
                                            and isinstance(f["slot"], str) and isinstance(f["value_id"], str) for f in fills)):
        return [f"unit_fills_malformed:{bid}"]
    if not (isinstance(fids, list) and all(isinstance(x, str) for x in fids)):
        return [f"unit_facts_malformed:{bid}"]
    if not isinstance(edits, list) or not isinstance(flags, dict):
        return [f"unit_edits_or_flags_malformed:{bid}"]
    if case is not None and entry.get("gender") not in (None, case["sex"]):
        return [f"unit_gender_differs_from_case:{bid}"]  # Case.usable never picks a sentence about the other sex
    if kind == "header":
        if fills or edits or fids:
            return [f"header_with_fills_edits_or_facts:{bid}"]
        if flags != {"initial_cap": entry["text"][:1].islower()}:
            return [f"unit_flags_differ_from_replay:{bid}"]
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
        why = fill_problem(f, kind, origs[j] if kind == "structural" else None, bank, case_pair, case)
        if why:
            bad.append(f"{why}:{bid}")
    if bad:
        return bad
    try:
        pieces, tokens, layout_flags = layout(pattern, [f["text"] for f in fills])
    except DataError as ex:
        return [f"layout:{ex}:{bid}"]
    body = [i for i, p in enumerate(pieces) if p.kind != "punct"]
    clean_item = "".join(pieces[i].text for i in range(body[0], body[-1] + 1)) if kind == "item" and body else None
    why = replay_edits(pieces, edits, bank.abbreviations, rp.counts)
    if why:
        return [f"edit_rejected:{why}:{bid}"]
    # flags are recomputed, never read: layout's mechanical edits, the edit ops in order, the duplicate marker
    want_flags = dict(layout_flags)
    if edits:
        want_flags["edited"] = [e["op"] for e in edits]
    if "duplicate_of" in flags:
        if flags["duplicate_of"] != bid or kind not in ("structural", "item", "trap"):
            return [f"unit_flags_differ_from_replay:{bid}"]
        want_flags["duplicate_of"] = bid
        rp.duplicates.append(bid)
    if flags != want_flags:
        return [f"unit_flags_differ_from_replay:{bid}"]
    for e in edits:
        k = edit_kind(e)
        if k == "typo":
            rp.edit_ops[("typo", bid, e["before"], e["after"])] += 1
        elif k == "abbrev":
            rp.edit_ops[("abbrev", bid, bank.abbreviation_ids.get((e["before"].lower(), e["after"])))] += 1
        else:
            rp.edit_ops[("punct", bid, "full_stop" if k == "punct:full_stop" else "comma")] += 1
    rp.n_edits += len(edits)
    if kind == "distractor":
        rp.distractors[(bid, entry.get("distractor_kind"))] += 1
    if kind == "item":
        rp.items.append((entry["predicate"], entry["value"]))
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
            rp.clean_quotes[fids[0]] = clean_item
    first = {s: next((fid for fid, w in zip(fids, want, strict=True) if w[3] == s), None) for s in ("DRUG", "AE")}
    for fid, (pred, value, attrs, tag, (bs, be)) in zip(fids, want, strict=True):
        f = by_id.get(fid)
        if f is None:
            bad.append(f"unit_label_missing:{bid}")
            continue
        if fid in rp.claimed:
            bad.append("fact_claimed_by_two_units")
        rp.claimed[fid] = ui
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


def template_split(seed: int, index: int) -> str:
    """``synth.build_one``'s split rule: sha256 of ``adj106-split:<seed>:<index>`` mod 100 (5% test, 5% validation)."""
    h = int(sha256_hex(f"adj106-split:{seed}:{index}".encode())[:8], 16) % 100
    return "test" if h < 5 else "validation" if h < 10 else "train"


def _jsonable(x: object) -> object:
    return json.loads(json.dumps(x))


def gold_of(facts: list[dict]) -> dict:
    return _jsonable({"naranjo": naranjo.assess_naranjo(facts), "who_umc": naranjo.assess_who_umc(facts)})


def ops_problems(ops: object, rp: Replay, profile: str) -> list[str]:
    """``meta.noise.ops`` must be a closed log that agrees with the replay: one typo / abbrev / punct op per
    replayed edit, one distract op per distractor unit, one duplicate op per duplicated unit, at most one
    reorder; every field an enumerated value or a bank id.  No free text."""
    if not isinstance(ops, list) or not all(isinstance(o, dict) and o.get("op") in OP_KEYS for o in ops):
        return ["noise_ops_malformed"]
    if profile == "none" and (ops or rp.n_edits or rp.distractors or rp.duplicates):
        return ["noise_profile_none_but_noise"]
    logged: collections.Counter = collections.Counter()
    distract: collections.Counter = collections.Counter()
    dup: list[str] = []
    n = collections.Counter(o["op"] for o in ops)
    for o in ops:
        op = o["op"]
        keys = OP_KEYS[op] | ({"index"} if op == "reorder" and o.get("what") == "adjacent_sentences" else set())
        if set(o) != keys:
            return [f"noise_op_keys:{op}"]
        if any(k in o and not (type(o[k]) is int and o[k] >= 0) for k in ("at_section", "at_index", "index")):
            return [f"noise_op_position:{op}"]
        if op == "typo":
            if o["kind"] not in TYPO_KINDS:
                return ["noise_op_typo_kind"]
            logged[("typo", o["bank_id"], o["word_before"], o["word_after"])] += 1
        elif op == "abbrev":
            logged[("abbrev", o["bank_id"], o["abbreviation_id"])] += 1
        elif op == "punct":
            logged[("punct", o["bank_id"], o["what"])] += 1
        elif op == "distract":
            distract[(o["bank_id"], o["kind"])] += 1
        elif op == "duplicate":
            dup.append(o["bank_id"])
        elif o["what"] not in ("sections", "adjacent_sentences"):
            return ["noise_op_reorder_what"]
    bad = [f"noise_too_many:{k}" for k, m in OP_MAX.items() if n[k] > m]
    if logged != rp.edit_ops:
        bad.append("noise_ops_differ_from_replayed_edits")
    if distract != rp.distractors:
        bad.append("noise_ops_differ_from_distractor_units")
    if sorted(dup) != sorted(rp.duplicates):
        bad.append("noise_ops_differ_from_duplicate_units")
    return bad


def meta_problems(r: dict, meta: dict, prov: dict, rp: Replay, flips: dict[str, tuple], facts: list[dict]) -> list[str]:
    """Every ``meta`` field is recomputed from the facts and the replay, or is a closed value (module doc)."""
    bad = []
    rate = prov["label_noise"]["rate"]
    want_keys = META_KEYS | ({"gold_clean"} if rate > 0 else set())
    if set(meta) != want_keys:
        return ["meta_keys"]
    if type(meta["likely"]) is not bool or type(meta["sparse"]) is not bool:
        bad.append("meta_likely_sparse_not_bool")
    # gold: recomputed from the stored facts by the rulebook
    try:
        if meta["gold"] != gold_of(facts):
            bad.append("meta_gold_differs_from_rulebook")
        if rate > 0:
            clean = [dict(f, value=flips[f["id"]][0]) if f.get("id") in flips else f for f in facts]
            if meta["gold_clean"] != gold_of(clean):
                bad.append("meta_gold_clean_differs_from_rulebook")
    except (KeyError, TypeError, ValueError, AttributeError):
        bad.append("meta_gold_not_recomputable")
    # sampled items: one value per item predicate present, each the bank value of one of its item units
    values: dict[str, set[str]] = collections.defaultdict(set)
    for p, v in rp.items:
        values[p].add(v)
    si = meta["sampled_items"]
    if not (isinstance(si, dict) and set(si) == set(values) and all(si[p] in values[p] for p in si)):
        bad.append("meta_sampled_items_differ_from_item_units")
    # contradiction: the one item predicate whose units answer differently (yes / no / don't know), else None
    answer = {pred: vmap for _, pred, vmap in naranjo.ITEMS}
    split = sorted(p for p, vs in values.items() if len({answer[p].get(v) for v in vs}) > 1)
    if meta["contradiction"] != (split[0] if len(split) == 1 else None) or len(split) > 1:
        bad.append("meta_contradiction_differs_from_item_units")
    return bad


def scan_template_record(r: dict, bank: BankIndex | None = None, allow_label_noise: bool = False) -> list[str]:
    """Trace every byte of a template record to a mined unit, a declared slot value or listed glue, every label
    to the bank, and every other field to a closed schema or a recomputation (module doc).  Returns the problems;
    empty means attributed."""
    bank = bank or default_bank()
    bad = list(bank.integrity)
    if set(r) != RECORD_KEYS:
        bad.append("record_keys")
    text = r.get("text")
    if type(text) is not str:
        return [*bad, "text"]
    raw = text.encode("utf-8")
    prov = r.get("provenance")
    if not (isinstance(prov, dict) and isinstance(prov.get("units"), list) and prov["units"]
            and isinstance(prov.get("glue"), list)):
        return [*bad, "template_without_unit_provenance"]
    # -- 0. closed schema: provenance, id and split are functions of (seed, index) ----------------------------
    if set(prov) != PROVENANCE_KEYS:
        return [*bad, "provenance_keys"]
    seed, index = prov["seed"], prov["index"]
    if not (prov["generator"] == "synth.py" and prov["bank"] == "data/phrasebank" and type(seed) is int
            and type(index) is int and seed >= 0 and 0 <= index <= 99999 and _number(prov["hard_rate"])
            and 0 <= prov["hard_rate"] <= 1):
        return [*bad, "provenance_values"]
    if r.get("id") != f"tpl-{seed}-{index:05d}":
        bad.append("id_not_its_seed_and_index")
    if r.get("split") != template_split(seed, index):
        bad.append("split_not_its_seed_and_index")
    facts = r.get("facts") if isinstance(r.get("facts"), list) else []
    if not all(isinstance(f, dict) and FACT_KEYS <= set(f) <= FACT_KEYS | FACT_OPTIONAL for f in facts):
        bad.append("fact_keys")
    by_id = {f["id"]: f for f in facts if isinstance(f, dict) and isinstance(f.get("id"), str)}
    meta = r.get("meta") if isinstance(r.get("meta"), dict) else {}
    pid = meta.get("pair_id")
    case_pair = bank.pairs.get(pid) if isinstance(pid, str) else None
    if case_pair is None:
        bad.append("meta_pair_id_not_a_bank_pair")
    case = meta.get("case")
    if not (isinstance(case, dict) and set(case) == {"age", "sex"} and type(case["age"]) is int
            and AGE_MIN <= case["age"] <= AGE_MAX and case["sex"] in ("m", "f")):
        bad.append("meta_case_malformed")
        case = None
    flips, lbad = _label_noise(prov, allow_label_noise)
    bad += lbad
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
    rp = Replay()
    for ui, u in enumerate(units):
        bad += unit_problems(u, raw, bank, by_id, ui, case_pair, case, flips, rp)
    if set(by_id) - set(rp.claimed) or len(by_id) != len(facts):
        bad.append("fact_without_a_bank_unit")
    if set(flips) - set(rp.claimed):
        bad.append("label_flip_of_unknown_fact")
    # -- 7. meta: recomputed or closed ----------------------------------------------------------------------
    noise_meta = meta.get("noise")
    if not (isinstance(noise_meta, dict) and set(noise_meta) == NOISE_KEYS and noise_meta["profile"] in PROFILES):
        bad.append("meta_noise_malformed")
    else:
        if noise_meta["edited_items"] != rp.clean_quotes:
            bad.append("meta_edited_items_differ_from_replay")
        bad += ops_problems(noise_meta["ops"], rp, noise_meta["profile"])
    if not lbad:
        bad += meta_problems(r, meta, prov, rp, flips, facts)
    return bad


# ---------------------------------------------------------------------------
# Shape checks for the tiers that are not scanned against the bank
# ---------------------------------------------------------------------------
SHA256_RE = re.compile(r"[0-9a-f]{64}")
RUN_KEYS = {"seed", "n", "noise", "hard_rate", "label_noise"}


def pinned_template_run() -> dict | None:
    """``data/manifest.json`` ``template_run``: the one generator run the template tier is."""
    run = (manifest() or {}).get("template_run")
    return run if isinstance(run, dict) and set(run) == RUN_KEYS else None


def regeneration_problems(r: dict, bank: BankIndex, run: dict | None) -> list[str]:
    """The second, independent template check: run the generator again (``synth.build_one``) with the pinned run
    parameters and the record's index, and require the record to be byte-identical (``common.dumps``) to what
    comes out.  This binds everything the attribution scan cannot: fact ids, the seed and other integers, the
    likely / sparse coin flips, ``meta.case`` for a record with no age or sex word, and ``8.0`` / ``True``
    look-alikes of ``8`` / ``1``."""
    import synth

    if run is None:
        return ["template_run_missing_from_manifest"]
    prov = r.get("provenance")
    idx = prov.get("index") if isinstance(prov, dict) else None
    if type(idx) is not int or not 0 <= idx < run["n"]:
        return ["template_index_outside_pinned_run"]
    if not isinstance(prov, dict) or dumps(prov.get("seed")) != dumps(run["seed"]):
        return ["template_seed_not_the_pinned_run"]
    try:
        again = synth.build_one(bank.bank, run["seed"], idx, run["noise"], run["hard_rate"], run["label_noise"])
    except (DataError, KeyError, ValueError, IndexError, TypeError):
        return ["template_not_regenerable"]
    return [] if dumps(again) == dumps(r) else ["template_differs_from_regeneration"]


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


_REAL_STATS: dict[str, dict | None] = {}


def real_stats() -> dict | None:
    """``data/real_naranjo_stats.json`` (ids, per-PMCID canonical-text sha256 and search metadata), or None if
    unreadable, malformed or not the bytes ``data/manifest.json`` pins (``aux_sha256``)."""
    path = Path(__file__).resolve().parent / "data" / "real_naranjo_stats.json"
    key = str(path)
    if key not in _REAL_STATS:
        try:
            data = path.read_bytes()
            pin = ((manifest() or {}).get("aux_sha256") or {}).get(path.name)
            st = strict_json(data.decode("utf-8")) if hashlib.sha256(data).hexdigest() == pin else None
            ok = (isinstance(st, dict) and isinstance(st.get("ids"), list)
                  and isinstance(st.get("canonical_text_sha256"), dict) and isinstance(st.get("provenance_metadata"), dict))
            _REAL_STATS[key] = st if ok else None
        except (OSError, ValueError, AttributeError, RecursionError):
            _REAL_STATS[key] = None
    return _REAL_STATS[key]


#: copied from Europe PMC search metadata (``extract_real.INDEX_META_FIELDS``); pinned per PMCID
REAL_META_FIELDS = ("doi", "firstPublicationDate", "journal", "pubType", "title")
REAL_CUTOFF = "2026-07-01"  # extract_real.CUTOFF (test_verifier asserts they agree)


def real_record_problems(r: dict) -> list[str]:
    """A ``real_naranjo`` record skips the bank scan, so it must be one thing only: a committed canonicalised
    open-access article.  Checked with or without ``--xml-dir``: valid PMCID; id ``real-<PMCID>``; the PMCID is
    in ``data/real_naranjo_stats.json``; sha256 of the text equals both the stats' canonical-text hash and the
    record's own; doi, title, journal, pubType and firstPublicationDate equal the stats' pin for that PMCID;
    the date is a ``YYYY-MM-DD`` before the cut-off; no template marker."""
    bad = []
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    pm = prov.get("pmcid")
    if not (isinstance(pm, str) and PMCID_RE.fullmatch(pm)):
        bad.append("real_without_valid_pmcid")
        pm = None
    cs = prov.get("canonical_text_sha256")
    if not (isinstance(cs, str) and SHA256_RE.fullmatch(cs)):
        bad.append("real_without_canonical_text_sha256")
    if template_markers(r):
        bad.append("real_with_template_markers")
    if pm is not None and r.get("id") != f"real-{pm}":
        bad.append("real_id_not_its_pmcid")
    st = real_stats()
    if st is None:
        bad.append("real_stats_missing_or_unreadable")
    elif pm is not None:
        if f"real-{pm}" not in st["ids"] or pm not in st["canonical_text_sha256"]:
            bad.append("real_pmcid_not_in_manifest")
        elif not (isinstance(r.get("text"), str)
                  and sha256_hex(r["text"].encode("utf-8")) == st["canonical_text_sha256"][pm] == cs):
            bad.append("real_text_differs_from_manifest_canonical_sha256")
        # the attribution (doi, title, journal) and the cut-off date are pinned too, so they hold offline
        pin = st["provenance_metadata"].get(pm)
        if not (isinstance(pin, dict) and all(dumps(prov.get(k)) == dumps(pin.get(k)) for k in REAL_META_FIELDS)):
            bad.append("real_provenance_metadata_differs_from_manifest")
    date = prov.get("firstPublicationDate")
    if not (isinstance(date, str) and DATE_RE.fullmatch(date) and date < REAL_CUTOFF):
        bad.append("real_publication_date_not_a_date_before_cutoff")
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


# ---------------------------------------------------------------------------
# real_silver (README 12.6): every label re-derived from the pinned model output; the source re-derived from the XML
# ---------------------------------------------------------------------------
SILVER_PROVENANCE_KEYS = {"kind", "pmcid", "doi", "title", "journal", "pubType", "firstPublicationDate", "licence_text",
                          "case_typed_by", "xml_sha256", "canonicalizer", "canonical_text_sha256", "gold_text_sha256",
                          "gold_from", "llm"}
SILVER_META_KEYS = {"item_answers", "stated_total", "computed_total", "n_items", "asked", "quotes", "truncated"}
BENCHMARK_MANIFEST = Path(__file__).resolve().parent.parent / "benchmark" / "MANIFEST.json"
_SILVER: dict[str, object] = {}


def _silver_module():
    if "B" not in _SILVER:
        sys.path.insert(0, str(Path(__file__).resolve().parent / "silver"))
        import build_silver

        _SILVER["B"] = build_silver
    return _SILVER["B"]


def _pinned_aux(name: str) -> bytes | None:
    """The bytes of ``data/<name>`` if and only if they are the ones ``data/manifest.json`` pins in ``aux_sha256``."""
    try:
        data = (data_dir() / name).read_bytes()
    except OSError:
        return None
    pin = ((manifest() or {}).get("aux_sha256") or {}).get(name)
    return data if isinstance(pin, str) and hashlib.sha256(data).hexdigest() == pin else None


def silver_stats() -> dict | None:
    """``data/real_silver_stats.json`` (ids, per-PMCID text sha256 and search metadata), pinned bytes only."""
    if "stats" not in _SILVER:
        st = None
        data = _pinned_aux("real_silver_stats.json")
        if data is not None:
            try:
                st = strict_json(data.decode("utf-8"))
            except (ValueError, RecursionError):
                st = None
            if not (isinstance(st, dict) and isinstance(st.get("ids"), list)
                    and isinstance(st.get("canonical_text_sha256"), dict)
                    and isinstance(st.get("provenance_metadata"), dict)):
                st = None
        _SILVER["stats"] = st
    return _SILVER["stats"]


def silver_wall_complete(st: dict, keys: tuple[set[str], set[str]] | None) -> bool:
    """The build recorded a whole benchmark wall: no unreadable cache file, one shingled text per excluded PMCID,
    and at least every benchmark case.  A wall built from a missing or partial cache cannot verify."""
    w = st.get("wall")
    if not isinstance(w, dict) or keys is None:
        return False
    n_texts, n_pmcids, unreadable = w.get("n_texts"), w.get("n_pmcids"), w.get("unreadable")
    if not all(isinstance(x, int) and not isinstance(x, bool) for x in (n_texts, n_pmcids, unreadable)):
        return False
    return unreadable == 0 and n_texts == n_pmcids and n_pmcids >= len(keys[0])


def silver_llm_lines() -> dict[str, dict] | None:
    """``data/real_silver_llm.jsonl``: the model's raw outputs, one canonical JSON line per PMCID (pinned bytes only;
    a duplicate PMCID, a non-canonical line or a malformed line makes the whole file unusable)."""
    if "llm" not in _SILVER:
        out: dict[str, dict] | None = {}
        data = _pinned_aux("real_silver_llm.jsonl")
        if data is None:
            out = None
        else:
            for ln in data.decode("utf-8").split("\n")[:-1]:
                d, p = parse_line(ln + "\n")
                pm = d.get("pmcid") if isinstance(d, dict) else None
                if p or not (isinstance(pm, str) and PMCID_RE.fullmatch(pm)) or pm in out:
                    out = None
                    break
                out[pm] = d
        _SILVER["llm"] = out
    return _SILVER["llm"]


def benchmark_keys() -> tuple[set[str], set[str]] | None:
    """(PMCIDs, DOIs) of every benchmark case, dev and test (``leakage.manifest_keys``: only those two fields)."""
    if "bench" not in _SILVER:
        sys.path.insert(0, str(Path(__file__).resolve().parent / "silver"))
        import leakage

        try:
            _SILVER["bench"] = leakage.manifest_keys(BENCHMARK_MANIFEST.read_bytes())
        except (OSError, ValueError, KeyError, TypeError):
            _SILVER["bench"] = None
    return _SILVER["bench"]


def silver_record_problems(r: dict) -> list[str]:
    """Checked with or without ``--silver-xml-dir``: shape, the stats pin, the benchmark wall (PMCID and DOI), the
    pinned model output, and the record recomputed from (its text, its table answers, that output) by
    ``build_silver.assemble``: a span the model did not point at, a moved span, another value, an added or dropped fact,
    another split or another quote count all fail."""
    B = _silver_module()
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    meta = r.get("meta") if isinstance(r.get("meta"), dict) else {}
    bad = []
    if set(r) != RECORD_KEYS or set(prov) != SILVER_PROVENANCE_KEYS or set(meta) != SILVER_META_KEYS:
        return ["silver_schema"]
    pm = prov.get("pmcid")
    if not (isinstance(pm, str) and PMCID_RE.fullmatch(pm)):
        return ["silver_without_valid_pmcid"]
    if r.get("id") != f"silver-{pm}" or prov.get("kind") != "real_report_silver":
        bad.append("silver_id_not_its_pmcid")
    if r.get("split") != B.split_of(pm):
        bad.append("silver_split_not_its_pmcid")
    if template_markers(r):
        bad.append("silver_with_template_markers")
    keys = benchmark_keys()
    if keys is None:
        bad.append("silver_benchmark_manifest_unreadable")
    else:
        sys.path.insert(0, str(Path(__file__).resolve().parent / "silver"))
        import leakage

        if pm in keys[0]:
            bad.append("silver_pmcid_is_a_benchmark_case")
        if leakage.norm_doi(prov.get("doi")) and leakage.norm_doi(prov.get("doi")) in keys[1]:
            bad.append("silver_doi_is_a_benchmark_case")
    st = silver_stats()
    text = r.get("text")
    if st is None:
        bad.append("silver_stats_missing_or_not_pinned")
    elif f"silver-{pm}" not in st["ids"] or pm not in st["canonical_text_sha256"]:
        bad.append("silver_pmcid_not_in_stats")
    elif not silver_wall_complete(st, keys):
        bad.append("silver_benchmark_wall_incomplete")
    else:
        if not (isinstance(text, str) and sha256_hex(text.encode("utf-8")) == st["canonical_text_sha256"][pm]
                == prov.get("canonical_text_sha256")):
            bad.append("silver_text_differs_from_stats")
        pin = st["provenance_metadata"].get(pm)
        if not (isinstance(pin, dict) and all(dumps(prov.get(k)) == dumps(pin.get(k)) for k in REAL_META_FIELDS)):
            bad.append("silver_provenance_metadata_differs_from_stats")
    date = prov.get("firstPublicationDate")
    if not (isinstance(date, str) and DATE_RE.fullmatch(date) and date < REAL_CUTOFF):
        bad.append("silver_publication_date_not_a_date_before_cutoff")
    lines = silver_llm_lines()
    line = lines.get(pm) if lines is not None else None
    llm = prov.get("llm") if isinstance(prov.get("llm"), dict) else {}
    if lines is None:
        bad.append("silver_llm_outputs_missing_or_not_pinned")
    elif line is None:
        bad.append("silver_no_model_output_for_pmcid")
    elif not (isinstance(line.get("raw"), str) and sha256_hex(line["raw"].encode("utf-8")) == llm.get("output_sha256")):
        bad.append("silver_model_output_sha256")
    if bad or not isinstance(text, str):
        return bad
    # recompute the record from its own text and table answers and the pinned model output
    gold = {"meta": {k: meta[k] for k in ("item_answers", "stated_total", "computed_total", "n_items")},
            "text_sha256": prov.get("gold_text_sha256")}
    index_meta = {k: prov.get(k) for k in REAL_META_FIELDS}
    try:
        again, _, why = B.assemble(pm, text, gold, index_meta, prov.get("xml_sha256"), prov.get("licence_text"), line,
                                   B.prompt_bundle()["bundle"])
    except DataError as e:
        return [f"silver_model_output_not_bound:{str(e)[:120]}"]
    if again is None:
        return [f"silver_not_reproducible:{why}"]
    return recomputation_problems(again, r)


def verify_silver_source(r: dict, xml_dir: Path) -> list[str]:
    """``--silver-xml-dir``: the XML (index entry, guards, sha256, licence, date) and the whole record recomputed from it
    by ``build_silver.build_record``: text, table answers (``extract_real.extract_doc``) and facts."""
    import extract_real as ex

    B = _silver_module()
    pm = (r.get("provenance") or {}).get("pmcid")
    if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm):
        return ["bad_pmcid"]
    docs = epmc_index(xml_dir)
    if docs is None:
        return ["silver_index_missing_or_invalid"]
    meta = docs.get(pm)
    if not (isinstance(meta, dict) and meta.get("pmcid") == pm):
        return ["silver_index_has_no_valid_entry_for_pmcid"]
    try:
        xml = (xml_dir / f"{pm}.xml").read_bytes()
    except OSError as e:
        return [f"io:{e.__class__.__name__}"]
    why = xml_reject_reason(xml)
    if why:
        return [why]
    if sha256_hex(xml) != r["provenance"].get("xml_sha256"):
        return ["xml_sha256"]
    # the article's own DOI, not only the search index's, must not be a benchmark case (security review, phase 2c)
    keys = benchmark_keys()
    if keys is None:
        return ["silver_benchmark_manifest_unreadable"]
    sys.path.insert(0, str(Path(__file__).resolve().parent / "silver"))
    import leakage

    xml_doi = leakage.norm_doi(leakage.xml_title_doi(xml)[1])
    if xml_doi and xml_doi in keys[1]:
        return ["silver_xml_doi_is_a_benchmark_case"]
    import xml.etree.ElementTree as ET
    try:
        lic = __import__("canon").license_of(xml)
    except (ET.ParseError, RecursionError):
        return ["xml_parse_error"]
    if not ex.licence_ok(lic):
        return ["licence"]
    if not (isinstance(meta.get("firstPublicationDate"), str) and DATE_RE.fullmatch(meta["firstPublicationDate"])
            and meta["firstPublicationDate"] < ex.CUTOFF):
        return ["date_not_before_cutoff"]
    lines = silver_llm_lines() or {}
    if pm not in lines:
        return ["silver_no_model_output_for_pmcid"]
    try:
        again, _, why = B.build_record(pm, xml, meta, lines[pm], B.prompt_bundle()["bundle"])
    except DataError as e:
        return [f"silver_model_output_not_bound:{str(e)[:120]}"]
    if again is None:
        return [f"silver_not_reproducible_from_source:{why}"]
    return recomputation_problems(again, r)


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
    # dumps bytes, not ==: 1 / 1.0 / true are == in Python, so == would let a bit ride in a number's type
    return [] if dumps(again) == dumps(r) else ["phee_record_differs_from_source"]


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
                 *, phee_dir: Path | None = None, allow_label_noise: bool = False,
                 allow_llm_synth: bool = False, template_run: dict | None = None,
                 silver_xml_dir: Path | None = None) -> tuple[list[str], bool]:
    """Returns (problems, was_real_but_unchecked).  Dispatch is by tier and fail-closed (module doc).
    ``template_run`` overrides the manifest's pinned run (tests regenerating records of another seed)."""
    try:
        p = verify_record(r)
        unchecked = False
        tier = r.get("tier")
        if tier not in TIERS:
            p.append(f"tier_not_allowed:{tier!r}"[:80])
        if tier == "template":
            p += scan_template_record(r, bank, allow_label_noise)
            p += regeneration_problems(r, bank or default_bank(), template_run or pinned_template_run())
        elif template_markers(r):
            p.append("template_markers_on_a_non_template_tier")
        if is_real(r) and tier != "real_naranjo":
            p.append("real_markers_on_a_non_real_tier")
        if is_silver(r) and tier != "real_silver":
            p.append("silver_markers_on_a_non_silver_tier")
        if tier == "phee":
            p += phee_record_problems(r)
            if phee_dir is not None and not p:
                p += verify_phee_source(r, phee_dir)
        if tier == "real_naranjo":
            p += real_record_problems(r)
        if tier == "real_silver":
            p += silver_record_problems(r)
            if silver_xml_dir is None:
                unchecked = True
            elif not p:
                p += verify_silver_source(r, silver_xml_dir)
        # Run the llm_synth checks on anything that looks like one, whatever its stated tier,
        # so relabelling an ls- record as "template" does not skip them.  Its prose rests on a
        # self-declared renderer, so it fails unless explicitly allowed, and then only against specs.
        if is_llm(r):
            if not allow_llm_synth:
                p.append("llm_synth_not_allowed")
            p += ls_checks.record_problems(r)
            if specs is None:
                if allow_llm_synth:
                    p.append("llm_synth_without_specs")
            else:
                p += verify_against_spec(r, specs.get(r.get("id")))
        if is_real(r):
            if xml_dir is None:
                unchecked = True
            else:
                p += verify_source(r, xml_dir)
        return p, unchecked
    except (KeyError, TypeError, AttributeError, ValueError, OSError, IndexError) as e:
        return [f"malformed:{e.__class__.__name__}"], False


#: the file each tier lives in (``.jsonl`` or ``.jsonl.gz``); a record in any other file fails
TIER_FILES = {"template": {"template"}, "real_naranjo": {"real_naranjo"}, "llm_synth": {"llm_synth"},
              "real_silver": {"real_silver"},
              "phee": {"phee_train", "phee_validation", "phee_test"}}


def file_stem(path: str) -> str:
    name = Path(path).name
    for ext in (".jsonl.gz", ".jsonl"):
        if name.endswith(ext):
            return name[:-len(ext)]
    return name


def file_problems(r: dict, path: str) -> list[str]:
    """A record must sit in its own tier's file (a PHEE record in the file of its own split)."""
    stem, tier = file_stem(path), r.get("tier")
    allowed = TIER_FILES.get(tier, set()) if isinstance(tier, str) else set()
    if stem not in allowed:
        return ["record_not_in_its_tiers_file"]
    if tier == "phee" and stem != f"phee_{r.get('split')}":
        return ["phee_record_not_in_its_splits_file"]
    return []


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
    silver_xml_dir = None
    if "--silver-xml-dir" in args:
        i = args.index("--silver-xml-dir")
        silver_xml_dir = Path(args[i + 1])
        del args[i:i + 2]
    phee_dir = None
    if "--phee-dir" in args:
        i = args.index("--phee-dir")
        phee_dir = Path(args[i + 1])
        del args[i:i + 2]
    # a real record that was not checked against its source XML FAILS unless this is passed
    flags = ("--allow-unchecked-real", "--allow-unchecked-phee", "--allow-label-noise", "--allow-llm-synth",
             "--allow-unpinned-files", "--allow-subset", "--allow-unchecked-silver")
    (allow_unchecked_real, allow_unchecked_phee, allow_label_noise, allow_llm_synth,
     allow_unpinned_files, allow_subset, allow_unchecked_silver) = (f in args for f in flags)
    args = [x for x in args if x not in flags]
    if allow_llm_synth and specs is None:
        print("--allow-llm-synth needs --llm-specs specs.jsonl: an llm_synth record is checked against its spec",
              file=sys.stderr)
        return 2
    bank = BankIndex(Bank.load(bank_dir)) if bank_dir is not None else None
    bad = n = nreal = unchecked = total = ntemplate = nphee = nllm = unpinned = nsilver = silver_unchecked = 0
    real_ids: set[str] = set()
    silver_ids: set[str] = set()
    seen_ids: set[str] = set()
    checked_pinned: set[str] = set()  # names of files whose bytes are the manifest's pin
    # the data directory is closed: nothing in it that the manifest does not pin (always, whatever the arguments)
    for why in data_tree_problems():
        bad += 1
        print(why)
    for path in args:
        name = Path(path).name
        try:
            with open(path, "rb") as fh:
                data = fh.read(MAX_TOTAL + 1)
        except OSError as e:
            bad += 1
            print(repr(path), [f"io:{e.__class__.__name__}"])
            continue
        # the container: the file's bytes are the ones data/manifest.json pins under its name
        pin = file_pin_problems(name, data)
        if not pin:
            checked_pinned.add(name)
        if pin:
            unpinned += 1
            if not allow_unpinned_files:
                bad += 1
                print(repr(path), pin)
        if name.endswith(".gz"):
            body, why = gunzip_strict(data, name, MAX_TOTAL - total)
        else:
            body, why = (data, []) if len(data) <= MAX_TOTAL - total else (None, ["total_size_limit"])
        if body is None:
            bad += 1
            print(repr(path), why)
            if why == ["total_size_limit"]:
                return 1
            continue
        total += len(body)
        try:
            text = body.decode("utf-8")
        except UnicodeDecodeError as e:
            bad += 1
            print(repr(path), [f"read_error:{e.__class__.__name__}"])
            continue
        lines = text.split("\n")
        last = lines.pop()  # "" when the file ends with a newline, as every writer's does
        lines = [ln + "\n" for ln in lines] + ([last] if last else [])
        for lineno, ln in enumerate(lines, 1):
            n += 1
            if len(ln) > MAX_LINE:
                bad += 1
                print(f"{path}:{lineno}", ["line_too_long"])
                continue
            r, p = parse_line(ln)
            if r is None:
                bad += 1
                print(f"{path}:{lineno}", p)
                continue
            p += check_record(r, xml_dir, specs, bank, phee_dir=phee_dir, allow_label_noise=allow_label_noise,
                              allow_llm_synth=allow_llm_synth, silver_xml_dir=silver_xml_dir)[0]
            unc = is_real(r) and xml_dir is None
            if r.get("tier") == "real_silver" or is_silver(r):
                nsilver += 1
                if isinstance(r.get("id"), str):
                    silver_ids.add(r["id"])
                if silver_xml_dir is None:
                    silver_unchecked += 1
                    if not allow_unchecked_silver:
                        p = [*p, "silver_not_checked_against_source"]
            p += file_problems(r, path)
            key = dumps(r.get("id"))
            if key in seen_ids:  # across every file of the run
                p.append("duplicate_id")
            seen_ids.add(key)
            if unc and not allow_unchecked_real:
                p = [*p, "real_not_checked_against_source"]
            if r.get("tier") == "phee" and phee_dir is None and not allow_unchecked_phee:
                p = [*p, "phee_not_checked_against_source"]
            nreal += is_real(r)
            ntemplate += r.get("tier") == "template"
            nphee += r.get("tier") == "phee"
            nllm += is_llm(r)
            if isinstance(r.get("id"), str) and r["id"].startswith("real-"):
                real_ids.add(r["id"])
            unchecked += unc
            if p:
                bad += 1
                print(repr(r.get("id")), p)  # repr: a tampered id cannot emit terminal escapes
    # every file the manifest pins must have been checked (a deleted or omitted pinned file is not a pass)
    pinned = (manifest() or {}).get("files_sha256")
    not_checked = sorted(set(pinned) - checked_pinned) if isinstance(pinned, dict) else ["<manifest files_sha256>"]
    if not_checked:
        if not allow_subset:
            bad += 1
        print(f"{'WARN' if allow_subset else 'FAIL'}: pinned file(s) not checked: {not_checked} "
              "(each data/manifest.json files_sha256 entry must be given; --allow-subset makes this a warning)")
    pins_real = isinstance(pinned, dict) and "real_naranjo.jsonl.gz" in pinned
    real_given = any(file_stem(p) == "real_naranjo" for p in args) or bool(real_ids)
    if pins_real and not real_given and allow_subset:
        print("WARN: real ids not checked against data/real_naranjo_stats.json (no real file given; --allow-subset)")
    elif pins_real or real_given:
        # Checked whenever the manifest pins the real tier, even when no real record was seen (all
        # deleted) and when the stats file is missing: either way the real tier is not what was committed.
        st = real_stats()
        if st is None:
            bad += 1
            print("real ids: data/real_naranjo_stats.json missing, unreadable or not the manifest's")
        elif real_ids != set(st["ids"]):  # a real record cannot silently disappear, appear or be renamed
            bad += 1
            print("real ids differ from data/real_naranjo_stats.json:", sorted(real_ids ^ set(st["ids"]))[:5])
    pins_silver = isinstance(pinned, dict) and "real_silver.jsonl.gz" in pinned
    silver_given = any(file_stem(p) == "real_silver" for p in args) or bool(silver_ids)
    if pins_silver and not silver_given and allow_subset:
        print("WARN: silver ids not checked against data/real_silver_stats.json (no silver file given; --allow-subset)")
    elif pins_silver or silver_given:
        st = silver_stats()
        if st is None:
            bad += 1
            print("silver ids: data/real_silver_stats.json missing, unreadable or not the manifest's")
        elif silver_ids != set(st["ids"]):  # a silver record cannot silently disappear, appear or be renamed
            bad += 1
            print("silver ids differ from data/real_silver_stats.json:", sorted(silver_ids ^ set(st["ids"]))[:5])
    if silver_unchecked:
        print(f"{'WARN' if allow_unchecked_silver else 'FAIL'}: {silver_unchecked} real_silver record(s) were NOT re-derived "
              "from the source XML (pass --silver-xml-dir; --allow-unchecked-silver makes this a warning; the labels were "
              "still re-derived from the pinned model output)", file=sys.stderr)
    if unpinned:
        print(f"{'WARN' if allow_unpinned_files else 'FAIL'}: {unpinned} file(s) are not the bytes data/manifest.json "
              "pins under their name (--allow-unpinned-files makes this a warning)", file=sys.stderr)
    if unchecked:
        print(f"{'WARN' if allow_unchecked_real else 'FAIL'}: {unchecked} real_naranjo record(s) were NOT checked against "
              "the source XML (pass --xml-dir; --allow-unchecked-real makes this a warning)", file=sys.stderr)
    if nphee and phee_dir is None:
        print(f"{'WARN' if allow_unchecked_phee else 'FAIL'}: {nphee} phee record(s) were NOT re-derived from the raw "
              "PHEE rows (pass --phee-dir raw/phee; --allow-unchecked-phee makes this a warning)", file=sys.stderr)
    if nllm:
        print(f"{'WARN' if allow_llm_synth else 'FAIL'}: {nllm} llm_synth record(s): their prose rests on a "
              "self-declared local renderer, checked only against specs and ls_checks "
              "(--allow-llm-synth --llm-specs specs.jsonl admits them)", file=sys.stderr)
    print(f"{n} examples ({nreal} real; {nreal - unchecked} checked against source; {ntemplate} template, each byte "
          f"traced to a mined unit, a declared slot value or listed glue; {nphee} phee, "
          f"{nphee if phee_dir is not None else 0} re-derived from raw PHEE; {nllm} llm_synth; {nsilver} real_silver, "
          f"{nsilver - silver_unchecked} re-derived from source XML"
          f"{' (allowed)' if allow_llm_synth else ''}), {bad} failing")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

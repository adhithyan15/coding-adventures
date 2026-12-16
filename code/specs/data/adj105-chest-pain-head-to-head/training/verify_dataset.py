"""verify_dataset.py -- re-check a dataset file with no model and no network.

    python3 verify_dataset.py train.jsonl dev.jsonl [--xml-dir DIR]

Per example: sha256 of the text; every fact's byte range equals its quote under the
STRICT check (`common.verify_span`: int offsets, not bool, 0 <= start < end <= len,
non-empty quote -- Python slicing alone would accept negative, reversed, clamped or
boolean ranges); every predicate in the closed vocabulary; "pending" only on "unmapped".

Real-tier records (anything carrying ``provenance.pmcid`` or a ``canon_*`` field,
whatever its ``tier`` says) are additionally checked against phase 0's canonical text
when ``--xml-dir`` (a directory of ``PMC<id>.xml``) is given:
  * the PMCID matches ``PMC[0-9]{1,10}`` before it is used in a path;
  * XML sha256 == record, ``canon.canonicalize(xml)`` hashes to ``canonical_text_sha256``;
  * ``text`` is the byte slice ``canonical[excerpt_start : excerpt_start + len(text)]``;
  * for every fact ``canon_byte_start - excerpt_start == byte_start`` (same for the end)
    and the canonical range equals the quote (strict).
Without ``--xml-dir`` such records FAIL (they were NOT checked against the canonical text)
unless ``--allow-unchecked-real`` is passed, which turns the failure into a WARN.  A tier-"real"
record must carry a valid PMCID and canonical-text sha256 and no template marker (unit provenance,
glue, a ``synth-`` id), because it is not scanned against the phrase banks.  I/O errors fail
the record, they do not abort the run.  Exit 1 on
any failure.

Template-tier records (phase 1b: built from mined phrase banks) are additionally *scanned*
against the banks (``--bank-dir``, default ``data/phrasebank``):
  * every byte of ``text`` is covered by exactly one mined unit or one listed glue string
    (``templates.GLUE``: a space or a newline) -- nothing else may appear in a training record;
  * each unit's bytes equal its bank entry's sentence with the unit's logged noise edits
    replayed; a unit that is not in the bank fails;
  * the logged edits are not trusted: each must be an edit ``noise.py`` can make (one-letter typo
    in one word, a bank abbreviation for its full form, a dropped final full stop or comma;
    ``noise.edit_problem``), at most ``noise.MAX_EDITS_PER_UNIT`` per unit;
  * the unit's kind is the bank row's kind; every fact of the bank row is labelled exactly once
    (headers, traps and distractors carry none), with the same predicate and polarity, at the
    bank's own span carried through the edits.
Fail closed: a record whose ``tier`` is not "template" or "real" fails, and every record that is not
tier "real" is scanned as a template, whatever its id says.
Files may be ``.jsonl`` or ``.jsonl.gz``.
"""

from __future__ import annotations

import collections
import gzip
import json
import re
import sys
from pathlib import Path

from assemble import verify
from common import sha256_hex, verify_span
from noise import MAX_EDITS_PER_UNIT, RECORD_EDIT_LIMITS, edit_kind, edit_problem
from phrasebank.bank import Bank
from phrasebank.mine import xml_reject_reason
from render import RenderError
from templates import GLUE_STRINGS

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

PMCID_RE = re.compile(r"PMC[0-9]{1,10}")


def is_real(r: dict) -> bool:
    # Any one marker makes a record "real": the tier label, the id prefix, the
    # provenance kind, or any canonical field.  A tamperer must therefore strip
    # *every* marker to dodge the canonical check, and a record with none of them
    # is just a template-shaped record, checked against its own text only.
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    return (r.get("tier") == "real" or str(r.get("id", "")).startswith("real-")
            or prov.get("kind") == "real_report"
            or "pmcid" in prov or "canonical_text_sha256" in r
            or any(isinstance(f, dict) and any(k.startswith("canon_") for k in f) for f in r.get("facts", [])))


def verify_canonical(r: dict, xml_dir: Path) -> list[str]:
    import canon as phase0

    pm = r.get("provenance", {}).get("pmcid")
    if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm):
        return ["bad_pmcid"]
    try:
        xml = (xml_dir / f"{pm}.xml").read_bytes()
    except OSError as ex:
        return [f"io:{ex.__class__.__name__}"]
    why = xml_reject_reason(xml)  # the miner's guard: BOMs, NUL bytes, non-"<" start, <!ENTITY (any case)
    if why:
        return [f"xml_refused:{why}"]
    if sha256_hex(xml) != r["provenance"].get("xml_sha256"):
        return ["xml_sha256"]
    cb = phase0.canonicalize(xml).encode()
    if sha256_hex(cb) != r.get("canonical_text_sha256"):
        return ["canonical_text_sha256"]
    tb = r["text"].encode()
    es = r.get("excerpt_start_in_canonical")
    if type(es) is not int or es < 0 or cb[es:es + len(tb)] != tb or len(tb) == 0:
        return ["excerpt_not_canonical_slice"]
    bad = []
    for f in r["facts"]:
        cs, ce = f.get("canon_byte_start"), f.get("canon_byte_end")
        if not verify_span(cb, cs, ce, f.get("quote")):
            bad.append(f"canon_range:{f.get('predicate')}")
        elif cs - es != f["byte_start"] or ce - es != f["byte_end"]:
            bad.append(f"canon_local_mismatch:{f.get('predicate')}")
    return bad


UNIT_KINDS = {"fact", "trap", "distractor", "header"}  # bank row kinds a record may copy (not "abbreviation")


def replay_checked(text: str, edits: object, abbreviations: dict[str, set[str]],
                   counts: collections.Counter | None = None) -> tuple[str, list[tuple[int, int, int]]]:
    """Replay a unit's logged edits on its bank sentence, accepting only edits ``noise.py`` can make
    (``noise.edit_problem``).  Returns the edited text and, per edit, (at, len(before), len(after)) so
    that a bank fact's character span can be carried through the edits.  Raises ``RenderError``.

    The verifier is no looser than the generator: a stretch an earlier edit wrote is never edited again
    (four valid one-letter typos would otherwise turn "without" into "with" and invert a fact), and
    ``counts`` (shared by every unit of one record) may not exceed ``noise.RECORD_EDIT_LIMITS``."""
    if not isinstance(edits, list):
        raise RenderError("edits_not_a_list")
    if len(edits) > MAX_EDITS_PER_UNIT:
        raise RenderError("too_many_edits")
    counts = collections.Counter() if counts is None else counts
    shifts: list[tuple[int, int, int]] = []
    edited: list[tuple[int, int]] = []  # [start, end) of the current text written by an edit
    for e in edits:
        why = edit_problem(e, text, abbreviations, edited)
        if why:
            raise RenderError(why)
        at, before, after = e["at"], e["before"], e["after"]
        kind = edit_kind(e)
        counts[kind] += 1
        if counts[kind] > RECORD_EDIT_LIMITS[kind]:
            raise RenderError(f"too_many_{kind}_edits_in_record")
        text = text[:at] + after + text[at + len(before):]
        d = len(after) - len(before)
        edited = [(s + d, x + d) if s >= at + len(before) else (s, x) for s, x in edited] + [(at, at + len(after))]
        shifts.append((at, len(before), len(after)))
    return text, shifts


def shift_position(p: int, shifts: list[tuple[int, int, int]]) -> int:
    """Where character position ``p`` of the bank sentence lands after the edits.  A position before an
    edit stays; one after it moves by the length change; one strictly inside an edited stretch has no
    image (noise only edits inside one piece, so no fact boundary can be there)."""
    for at, lb, la in shifts:
        if p <= at:
            continue
        if p >= at + lb:
            p += la - lb
        else:
            raise RenderError("fact_boundary_inside_edit")
    return p


def scan_template_record(r: dict, bank: Bank) -> list[str]:
    """Attribute every byte of a template record to a bank unit or to listed glue (see module doc)."""
    bad: list[str] = []
    raw = r["text"].encode("utf-8")
    prov = r.get("provenance")
    if not isinstance(prov, dict) or not isinstance(prov.get("units"), list) or not isinstance(prov.get("glue"), list):
        return ["template_without_unit_provenance"]
    facts = r["facts"]
    cover = bytearray(len(raw))
    owner: dict[int, tuple[int, int]] = {}
    counts: collections.Counter = collections.Counter()  # edits of each kind across the whole record
    for u in prov["units"]:
        if not isinstance(u, dict):
            bad.append("unit_not_an_object")
            continue
        a, b = u.get("byte_start"), u.get("byte_end")
        if not (type(a) is int and type(b) is int and 0 <= a <= b <= len(raw)):
            bad.append("unit_range")
            continue
        for i in range(a, b):
            cover[i] = min(cover[i] + 1, 2)
        entry = bank.by_id.get(u.get("bank_id"))
        if entry is None:
            bad.append(f"unit_not_in_bank:{u.get('bank_id')}")
            continue
        if entry.get("kind") not in UNIT_KINDS or u.get("kind") != entry["kind"]:
            bad.append(f"unit_kind_differs_from_bank:{u['bank_id']}")
            continue
        flags = u.get("flags", {})
        edits = flags.get("edits", []) if isinstance(flags, dict) else None
        if entry["kind"] == "header" and edits:
            bad.append(f"header_edited:{u['bank_id']}")
            continue
        try:
            want, shifts = replay_checked(entry["text"], edits, bank.abbrev_map, counts)
        except RenderError as ex:
            bad.append(f"edit_rejected:{ex}:{u['bank_id']}")
            continue
        if raw[a:b] != want.encode("utf-8"):
            bad.append(f"unit_text_differs_from_bank:{u['bank_id']}")
            continue
        # every fact of the bank entry is labelled, once (a label cannot be dropped silently);
        # headers, traps and distractors carry none
        bank_facts = entry.get("facts", [])
        links = u.get("facts", [])
        if not (isinstance(links, list) and all(isinstance(x, list) and len(x) == 2 and type(x[0]) is int
                                                 and type(x[1]) is int for x in links)):
            bad.append("unit_fact_index")
            continue
        if sorted(bj for _, bj in links) != list(range(len(bank_facts))):
            bad.append(f"unit_labels_differ_from_bank_facts:{u['bank_id']}")
            continue
        for fi, bj in links:
            if not 0 <= fi < len(facts):
                bad.append("unit_fact_index")
                continue
            f, e = facts[fi], bank_facts[bj]
            if (f["predicate"], f["polarity"]) != (e["predicate"], e["polarity"]):
                bad.append(f"fact_label_differs_from_bank:{u['bank_id']}")
            try:
                cs, ce = shift_position(e["start"], shifts), shift_position(e["end"], shifts)
            except RenderError as ex:
                bad.append(f"{ex}:{u['bank_id']}")
                continue
            fs = a + len(want[:cs].encode("utf-8"))
            fe = a + len(want[:ce].encode("utf-8"))
            if (f["byte_start"], f["byte_end"]) != (fs, fe):
                bad.append(f"fact_span_differs_from_bank:{u['bank_id']}")
            if fi in owner:
                bad.append("fact_claimed_by_two_units")
            owner[fi] = (a, b)
    for g in prov["glue"]:
        if not (isinstance(g, list) and len(g) == 3 and type(g[0]) is int and type(g[1]) is int
                and 0 <= g[0] <= g[1] <= len(raw)):
            bad.append("glue_range")
            continue
        a, b, t = g
        if t not in GLUE_STRINGS or raw[a:b] != t.encode("utf-8"):
            bad.append(f"glue_not_listed:{t!r}")
        for i in range(a, b):
            cover[i] = min(cover[i] + 1, 2)
    if any(c == 0 for c in cover):
        bad.append("unattributed_bytes")
    if any(c > 1 for c in cover):
        bad.append("bytes_attributed_twice")
    if len(owner) != len(facts):
        bad.append("fact_without_a_bank_unit")
    return bad


#: the only tiers a training record may carry.  Fail closed: anything that is not "real" is scanned
#: against the phrase banks, whatever its id or provenance says; any other tier (e.g. the excluded
#: "paraphrase" tier) fails outright.
ALLOWED_TIERS = {"template", "real"}


def is_template(r: dict) -> bool:
    """Every record that is not tier "real" is held to the template standard (byte attribution)."""
    return r.get("tier") != "real"


_DEFAULT_BANK: list[Bank] = []


def default_bank() -> Bank:
    if not _DEFAULT_BANK:
        _DEFAULT_BANK.append(Bank.load())
    return _DEFAULT_BANK[0]


SHA256_RE = re.compile(r"[0-9a-f]{64}")


def real_record_problems(r: dict) -> list[str]:
    """A tier-"real" record skips the bank scan, so it must look like one and only one thing: a slice of
    phase 0's canonical text.  It needs a valid PMCID and canonical-text hash and carries no template
    marker (unit provenance, glue, a ``synth-`` id)."""
    bad = []
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    pm = prov.get("pmcid")
    if not (isinstance(pm, str) and PMCID_RE.fullmatch(pm)):
        bad.append("real_without_valid_pmcid")
    cs = r.get("canonical_text_sha256")
    if not (isinstance(cs, str) and SHA256_RE.fullmatch(cs)):
        bad.append("real_without_canonical_text_sha256")
    if "units" in prov or "glue" in prov or str(r.get("id", "")).startswith("synth-"):
        bad.append("real_with_template_markers")
    return bad


def check_record(r: dict, xml_dir: Path | None, bank: Bank | None = None) -> tuple[list[str], bool]:
    """Returns (problems, was_real_but_unchecked).  Template records are scanned against ``bank``
    (default: the committed ``data/phrasebank``)."""
    try:
        p = verify(r)
        if r.get("tier") not in ALLOWED_TIERS:
            p.append(f"tier_not_allowed:{r.get('tier')!r}")
        if is_template(r):
            p += scan_template_record(r, bank or default_bank())
        else:
            p += real_record_problems(r)
        unchecked = False
        if is_real(r):
            if xml_dir is None:
                unchecked = True
            else:
                p += verify_canonical(r, xml_dir)
        return p, unchecked
    except (KeyError, TypeError, AttributeError, ValueError, OSError) as ex:
        return [f"malformed:{ex.__class__.__name__}"], False


if __name__ == "__main__":
    args = sys.argv[1:]
    xml_dir = None
    if "--xml-dir" in args:
        i = args.index("--xml-dir")
        xml_dir = Path(args[i + 1])
        del args[i:i + 2]
    bank_dir = Path(__file__).resolve().parent / "data" / "phrasebank"
    if "--bank-dir" in args:
        i = args.index("--bank-dir")
        bank_dir = Path(args[i + 1])
        del args[i:i + 2]
    # a real record that was not checked against phase 0's canonical text FAILS unless this is passed
    allow_unchecked_real = "--allow-unchecked-real" in args
    args = [x for x in args if x != "--allow-unchecked-real"]
    bank = Bank.load(bank_dir)
    ntemplate = 0
    bad = n = nreal = unchecked = 0
    for path in args:
        with (gzip.open(path, "rt", encoding="utf-8") if path.endswith(".gz") else open(path, encoding="utf-8")) as fh:
            for ln in fh:
                if not ln.strip():
                    continue
                n += 1
                try:
                    r = json.loads(ln)
                except json.JSONDecodeError:
                    bad += 1
                    print(f"{path}:{n}", ["json"])
                    continue
                if not isinstance(r, dict):  # valid JSON but not a record
                    bad += 1
                    print(f"{path}:{n}", ["not_an_object"])
                    continue
                p, unc = check_record(r, xml_dir, bank)
                nreal += is_real(r)
                ntemplate += is_template(r)
                unchecked += unc
                if unc and not allow_unchecked_real:
                    p = [*p, "real_not_checked_against_canonical_text"]
                if p:
                    bad += 1
                    print(r.get("id"), p)
    if unchecked:
        print(f"{'WARN' if allow_unchecked_real else 'FAIL'}: {unchecked} real-tier record(s) were NOT checked "
              "against the phase-0 canonical text (pass --xml-dir; --allow-unchecked-real makes this a warning)",
              file=sys.stderr)
    print(f"{n} examples ({nreal} real; {nreal - unchecked} checked against phase-0 canonical text; "
          f"{ntemplate} non-real, each scanned for byte attribution to a mined unit or listed glue), {bad} failing")
    sys.exit(1 if bad else 0)

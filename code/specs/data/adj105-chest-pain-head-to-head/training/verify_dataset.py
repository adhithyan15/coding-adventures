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
Without ``--xml-dir`` such records are listed in a WARN: they were NOT checked against
the canonical text.  I/O errors fail the record, they do not abort the run.  Exit 1 on
any failure.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

from assemble import verify
from common import sha256_hex, verify_span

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
    if b"<!ENTITY" in xml:
        return ["entity_declaration"]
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


def check_record(r: dict, xml_dir: Path | None) -> tuple[list[str], bool]:
    """Returns (problems, was_real_but_unchecked)."""
    try:
        p = verify(r)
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
    bad = n = nreal = unchecked = 0
    for path in args:
        with open(path, encoding="utf-8") as fh:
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
                p, unc = check_record(r, xml_dir)
                nreal += is_real(r)
                unchecked += unc
                if p:
                    bad += 1
                    print(r.get("id"), p)
    if unchecked:
        print(f"WARN: {unchecked} real-tier record(s) were NOT checked against the phase-0 canonical text "
              "(pass --xml-dir)", file=sys.stderr)
    print(f"{n} examples ({nreal} real; {nreal - unchecked} checked against phase-0 canonical text), {bad} failing")
    sys.exit(1 if bad else 0)

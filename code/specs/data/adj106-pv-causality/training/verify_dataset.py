"""verify_dataset.py -- re-check dataset files with no model and no network.

    python3 verify_dataset.py data/*.jsonl.gz [--xml-dir raw/epmc]

Per record: sha256 of the text; every fact's byte range equals its quote under the STRICT
check (``common.verify_span``: int offsets, not bool, 0 <= start < end <= len, non-empty
quote); every predicate/value/polarity in the closed vocabulary; item predicates only
``present``; ``not_reported`` never stored; link args point at drug / event facts; ids unique.

``real_naranjo`` records (any record with ``provenance.pmcid``, a ``real-`` id, or tier
``real_naranjo``) are additionally re-derived from the source when ``--xml-dir`` (a
directory of ``PMC<id>.xml``) is given:
  * the PMCID matches ``PMC[0-9]{1,10}`` *before* it is used in a path;
  * the XML has no ``<!ENTITY``, its sha256 equals the record, its ``<license>`` is cc by /
    cc by-sa and its date is before 2026-07-01;
  * ``canon_tables.canonicalize(xml)`` hashes to ``canonical_text_sha256`` and is the record's text;
  * every fact range is re-checked (strict) and the facts are recomputed from the XML by
    ``extract_real.extract_doc`` and must equal the stored facts exactly.
Without ``--xml-dir`` such records are listed in a WARN: they were NOT checked against the
source.  I/O errors fail the record, they do not abort the run.  Exit 1 on any failure.
"""

from __future__ import annotations

import gzip
import json
import re
import sys
from pathlib import Path

from common import sha256_hex, verify_record, verify_span

PMCID_RE = re.compile(r"PMC[0-9]{1,10}")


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
    if b"<!ENTITY" in xml:
        return ["entity_declaration"]
    if sha256_hex(xml) != prov.get("xml_sha256"):
        return ["xml_sha256"]
    import xml.etree.ElementTree as ET
    try:
        text = canon_tables.canonicalize(xml)
        lic = __import__("canon").license_of(xml)
    except ET.ParseError:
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
    return bad


def check_record(r: dict, xml_dir: Path | None) -> tuple[list[str], bool]:
    """Returns (problems, was_real_but_unchecked)."""
    try:
        p = verify_record(r)
        unchecked = False
        if is_real(r):
            if xml_dir is None:
                unchecked = True
            else:
                p += verify_source(r, xml_dir)
        return p, unchecked
    except (KeyError, TypeError, AttributeError, ValueError, OSError) as e:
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
    bad = n = nreal = unchecked = 0
    for path in args:
        with open_text(path) as fh:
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
                if not isinstance(r, dict):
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
        print(f"WARN: {unchecked} real_naranjo record(s) were NOT checked against the source XML (pass --xml-dir)",
              file=sys.stderr)
    print(f"{n} examples ({nreal} real; {nreal - unchecked} checked against source), {bad} failing")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

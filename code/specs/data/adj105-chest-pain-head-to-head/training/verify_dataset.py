"""verify_dataset.py -- re-check a dataset file with no model and no network.

    python3 verify_dataset.py train.jsonl dev.jsonl [--xml-dir DIR]

For every example: sha256 of the text, every fact's byte range equals its quote,
every predicate is in the closed vocabulary, "pending" only on "unmapped".

With ``--xml-dir`` (a directory of ``PMC<id>.xml`` files) real-tier examples are
also checked against phase 0's canonical text: the XML sha256 must match the
record, ``canon.canonicalize(xml)`` must hash to ``canonical_text_sha256``, and
every ``canon_byte_start/end`` range must equal the quote.  Exit status 1 on any
failure.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

from assemble import verify
from common import sha256_hex

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))


def verify_canonical(r: dict, xml_dir: Path) -> list[str]:
    import canon as phase0

    pm = r["provenance"]["pmcid"]
    xml = (xml_dir / f"{pm}.xml").read_bytes()
    if sha256_hex(xml) != r["provenance"]["xml_sha256"]:
        return ["xml_sha256"]
    cb = phase0.canonicalize(xml).encode()
    if sha256_hex(cb) != r["canonical_text_sha256"]:
        return ["canonical_text_sha256"]
    return [f"canon_range:{f['predicate']}" for f in r["facts"]
            if cb[f["canon_byte_start"]:f["canon_byte_end"]] != f["quote"].encode()]


if __name__ == "__main__":
    args = sys.argv[1:]
    xml_dir = None
    if "--xml-dir" in args:
        i = args.index("--xml-dir")
        xml_dir = Path(args[i + 1])
        del args[i:i + 2]
    bad = n = nc = 0
    for path in args:
        for ln in open(path):
            r = json.loads(ln)
            n += 1
            p = verify(r)
            if xml_dir and r["tier"] == "real":
                nc += 1
                p += verify_canonical(r, xml_dir)
            if p:
                bad += 1
                print(r["id"], p)
    print(f"{n} examples ({nc} real checked against phase-0 canonical text), {bad} failing")
    sys.exit(1 if bad else 0)

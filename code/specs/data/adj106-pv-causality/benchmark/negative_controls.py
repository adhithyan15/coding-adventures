#!/usr/bin/env python3
"""negative_controls.py -- prove that ``verify`` and the leakage audit REJECT bad input.

A verifier that has only ever been shown good data proves little.  Each control below
corrupts one thing in a copy of the manifest (or the cached XML) and asserts that
``fetch_cases.py verify --xml-dir`` reports BAD for exactly that case (or the manifest) and
keeps going, and that ``leakage_audit.py`` flags the same input instead of crashing.  The
untouched manifest must still verify completely.

Run:  python3 negative_controls.py --xml-dir <cache of <PMCID>.xml files>
"""

from __future__ import annotations

import argparse
import copy
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import canon  # noqa: E402


def run(script: str, *args: str) -> tuple[int, str]:
    p = subprocess.run([sys.executable, str(HERE / script), *args], capture_output=True, text=True, timeout=900)
    return p.returncode, p.stdout + p.stderr


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--xml-dir", required=True)
    args = ap.parse_args()
    xml_dir = Path(args.xml_dir).resolve()
    manifest = json.loads((HERE / "MANIFEST.json").read_text())
    first = manifest["cases"][0]
    pm = first["pmcid"]
    empty = hashlib.sha256(b"").hexdigest()
    failures: list[str] = []

    def mutated(fn) -> dict:
        m = copy.deepcopy(manifest)
        m["cases"] = [copy.deepcopy(first)]
        fn(m, m["cases"][0])
        return m

    def expect_bad(name: str, m: dict, xdir: Path = xml_dir, ids: str | None = None) -> None:
        with tempfile.TemporaryDirectory() as td:
            mp = Path(td) / "m.json"
            mp.write_text(json.dumps(m))
            code, out = run("fetch_cases.py", "verify", "--manifest", str(mp), "--xml-dir", str(xdir))
            ok = code != 0 and "BAD" in out and "Traceback" not in out
            # leakage_audit must also fail cleanly (non-zero, no traceback) on the same manifest
            acode, aout = run("leakage_audit.py", "--manifest", str(mp), "--xml", str(xdir), "--out", str(Path(td) / "r.json"))
            aok = acode != 0 and "Traceback" not in aout
        status = "PASS" if (ok and aok) else "FAIL"
        print(f"{status} control {name}: verify exit={code} audit exit={acode}")
        if status == "FAIL":
            failures.append(name)
            print(out[-400:], aout[-400:])

    def set_pres(v):
        def f(m, c):
            c["presentation"]["ranges"] = v
        return f

    def empty_pres(m, c):
        c["presentation"]["ranges"] = []
        c["presentation"]["text_sha256"] = empty

    def empty_cites(m, c):
        c["ground_truth"]["citations"] = {}

    def bool_off(m, c):
        r = c["presentation"]["ranges"][0]
        r[0] = False if r[0] == 0 else True  # True == 1 as an offset
        c["presentation"]["ranges"][0] = [True, r[1]]

    def float_off(m, c):
        r = c["presentation"]["ranges"][0]
        c["presentation"]["ranges"][0] = [float(r[0]), r[1]]

    def three_item(m, c):
        r = c["presentation"]["ranges"][0]
        c["presentation"]["ranges"][0] = [r[0], r[1], 0]

    def canon_mismatch(m, c):
        m["canonicalizer"]["sha256"] = "0" * 64

    def traversal(m, c):
        c["pmcid"] = "../x"

    raw = canon.canonicalize((xml_dir / f"{pm}.xml").read_bytes()).encode()
    non_ascii = next((i for i, b in enumerate(raw) if b >= 0xC0), None)
    controls = [
        ("empty presentation ranges + sha256('')", mutated(empty_pres)),
        ("empty citations", mutated(empty_cites)),
        ("bool offset", mutated(bool_off)),
        ("float offset", mutated(float_off)),
        ("3-item range", mutated(three_item)),
        ("canonicalizer hash mismatch", mutated(canon_mismatch)),
        ("path-traversal PMCID '../x'", mutated(traversal)),
    ]
    if non_ascii is not None:
        controls.append(("range ending inside a UTF-8 character",
                         mutated(set_pres([[0, non_ascii + 1]]))))
    for name, m in controls:
        expect_bad(name, m)

    # hostile XML documents under the first case's PMCID
    with tempfile.TemporaryDirectory() as td:
        hostile = {
            "UTF-16 document with an entity": b"\xff\xfe" + "<!ENTITY x 'y'><a/>".encode("utf-16-le"),
            "mixed-case <!Entity": b"<?xml version='1.0'?><!DOCTYPE a [<!Entity x 'y'>]><a/>",
            "NUL byte": b"<a>\x00</a>",
            "not starting with '<'": b"junk<a/>",
            "deeply nested document": b"<article><body>" + b"<sec>" * 200000 + b"</sec>" * 200000 + b"</body></article>",
        }
        for name, body in hostile.items():
            # the manifest hash would mismatch anyway, so also prove the *parser guard* itself fires
            try:
                canon.canonicalize(body)
                guard = False
            except canon.UnparseableDocument:
                guard = True
            print(f"{'PASS' if guard else 'FAIL'} canon.canonicalize rejects {name}")
            if not guard:
                failures.append(f"guard {name}")
            (Path(td) / f"{pm}.xml").write_bytes(body)
            expect_bad(f"hostile XML: {name}", mutated(lambda m, c: None), Path(td))

    # the untouched manifest still verifies completely
    code, out = run("fetch_cases.py", "verify", "--xml-dir", str(xml_dir))
    last = out.strip().splitlines()[-1]
    good = code == 0 and last == f"{len(manifest['cases'])}/{len(manifest['cases'])} verified"
    print(f"{'PASS' if good else 'FAIL'} untouched manifest: {last}")
    if not good:
        failures.append("untouched")
    print("ALL CONTROLS PASSED" if not failures else f"FAILED: {failures}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())

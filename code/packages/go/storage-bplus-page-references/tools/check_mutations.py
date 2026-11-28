#!/usr/bin/env python3
"""Run separate named clean controls and two bounded semantic mutations."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "references.go"
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOPROXY": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})


def run(test: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "./..."],
        cwd=PACKAGE,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def main() -> None:
    original = SOURCE.read_bytes()
    original_digest = hashlib.sha256(original).hexdigest()
    controls = (
        (
            "TestInspectCompletesTreeValidationAfterCandidateMatch",
            "late tree validation",
            "candidateReached := false",
            "if candidateID == catalogID {\n\t\treturn Report{CatalogPresent: true, Protected: true}, nil\n\t}\n\tcandidateReached := false",
            "ErrTreeLeafLink",
        ),
        (
            "TestInspectFromUsesCompleteCallerViewEvenAfterCandidate",
            "extra candidate read",
            "catalog, err := read(catalogID)",
            "if _, err := read(candidateID); err != nil {\n\t\treturn Report{}, err\n\t}\n\tcatalog, err := read(catalogID)",
            "reads=",
        ),
    )
    controls += (
        (
            "TestInspectFromAdmitsCatalogAddressAndWidthBeforeTreeWalk",
            "accept smaller valid-size tree catalog",
            "if int64(len(catalog)) != catalogSpan.BytesPerPage {\n\t\treturn Report{}, ErrCatalogWidth\n\t}",
            "if int64(len(catalog)) != catalogSpan.BytesPerPage && len(catalog) < 0 {\n\t\treturn Report{}, ErrCatalogWidth\n\t}",
            "smaller catalog=",
        ),
        (
            "TestInspectFromRejectsEveryOutOfLayoutReachableAddressBeforeForwarding",
            "forward out-of-layout child address",
            "if _, spanErr := data.Span(pageID); spanErr != nil {\n\t\t\treturn nil, spanErr\n\t\t}",
            "",
            "out-of-layout callback forwarded",
        ),
    )
    for test, label, anchor, replacement, witness in controls:
        clean = run(test)
        marker = f"--- PASS: {test}"
        if clean.returncode != 0 or marker not in clean.stdout:
            raise SystemExit(f"clean control failed: {test}\n{clean.stdout}")
        print(f"clean control PASS: {marker}")
        if original.count(anchor.encode()) != 1:
            raise SystemExit(f"mutation anchor not unique: {label}")
        try:
            SOURCE.write_bytes(original.replace(anchor.encode(), replacement.encode(), 1))
            mutant = run(test)
            fail_marker = f"--- FAIL: {test}"
            if mutant.returncode == 0 or fail_marker not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutation survived or witness missing: {label}\n{mutant.stdout}")
            print(f"mutant killed: {label}; {fail_marker}; assertion={witness}")
        finally:
            SOURCE.write_bytes(original)
        if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != original_digest:
            raise SystemExit(f"source not restored after {label}")
    print(f"DB13f9e5a1 controls passed; runtime sha256={original_digest}")


if __name__ == "__main__":
    main()

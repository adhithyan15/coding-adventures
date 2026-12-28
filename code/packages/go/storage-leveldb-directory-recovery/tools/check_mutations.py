#!/usr/bin/env python3
"""Check directory refusal order without modifying production files."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "recovery.go"
PHYSICAL_PACKAGE = Path(os.environ.get("GO_PACKAGE", PACKAGE)).resolve()
PHYSICAL_SOURCE = PHYSICAL_PACKAGE / "recovery.go"
TEST_SOURCE = PHYSICAL_PACKAGE / "recovery_test.go"
DRAFT_TEST = PACKAGE / "recovery_test.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-directory-recovery-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "recovery.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(PHYSICAL_SOURCE): str(mutated), str(TEST_SOURCE): str(DRAFT_TEST)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
            cwd=PHYSICAL_PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or f"--- FAIL: {test}" not in result.stdout or marker not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "manifest-refusal-stops-before-listing",
    "if err != nil {\n\t\treturn Discovery{}, nil, err\n\t}\n\tentries, err := directory.ReadDir(\".\")",
    "if false {\n\t\treturn Discovery{}, nil, err\n\t}\n\tentries, err := directory.ReadDir(\".\")",
    "TestRecoverManifestRefusalStopsBeforeListing",
    "listing=",
)
mutation(
    "table-binding-refusal-precedes-WAL-selection",
    "if err != nil {\n\t\treturn Discovery{}, err\n\t}\n\tlogs, err := storageleveldbwalcatalog.Select",
    "if false {\n\t\treturn Discovery{}, err\n\t}\n\tlogs, err := storageleveldbwalcatalog.Select",
    "TestLiveTableBindingRefusalPrecedesWALOpen",
    "Recover=",
)
mutation(
    "discover-single-listing",
    'entries, err := directory.ReadDir(".")',
    'entries, err := directory.ReadDir(".")\n\tif err == nil { _, _ = directory.ReadDir(".") }',
    "TestDiscoverReturnsDetachedCatalogWithoutWALReads",
    "events=",
)


mutation(
    "file-name-api-lists-once",
    'entries, err := directory.ReadDir(".")',
    'entries, err := directory.ReadDir(".")\n\tif err == nil { _, _ = directory.ReadDir(".") }',
    "TestDiscoverWithFileNamesPreservesFullListingAndCatalog",
    "ReadDir calls=2",
)
mutation(
    "file-name-api-preserves-unbound-names",
    "return discovery, names, nil\n}\n\n// DiscoverBounded",
    "return discovery, nil, nil\n}\n\n// DiscoverBounded",
    "TestDiscoverWithFileNamesPreservesFullListingAndCatalog",
    "names=[]",
)
mutation(
    "file-name-api-refusal-does-not-publish-partial-names",
    "name := entry.Name()\n\t\tif !validBasename(name) {\n\t\t\treturn Discovery{}, nil, ErrInvalidEntryBasename\n\t\t}",
    "name := entry.Name()\n\t\tif !validBasename(name) {\n\t\t\treturn Discovery{}, names, ErrInvalidEntryBasename\n\t\t}",
    "TestDiscoverWithFileNamesRefusalReturnsNoNames",
    "DiscoverWithFileNames=",
)

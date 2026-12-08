#!/usr/bin/env python3
"""Check that opening a selected MANIFEST applies required physical repair."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "reopen.go"
GO = os.environ.get("GO", "go")

before = "snapshot, receipt, err := storageleveldbmanifesttailrestore.Restore(manifest, size, comparatorName, limits)"
after = """snapshot, _, err := storageleveldbheldversionrecovery.RecoverView(manifest, size, comparatorName, limits)
	receipt := storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageReady, AppendEnd: size}"""
unused_import = '\tstorageleveldbmanifesttailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-tail-restore"\n'
source = SOURCE.read_text(encoding="utf-8")
if source.count(before) != 1:
    raise SystemExit("skip-required-manifest-tail-repair: source anchor is not unique")
if source.count(unused_import) != 1:
    raise SystemExit("skip-required-manifest-tail-repair: import anchor is not unique")

with tempfile.TemporaryDirectory(prefix="leveldb-manifest-linux-reopen-") as temporary:
    root = Path(temporary)
    mutated = root / "reopen.go"
    overlay = root / "overlay.json"
    mutated.write_text(source.replace(before, after, 1).replace(unused_import, "", 1), encoding="utf-8")
    overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
    result = subprocess.run(
        [GO, "test", f"-overlay={overlay}", "-count=1", "-run", "^TestOpenRepairsTornSelectedManifestOnly$", "./..."],
        cwd=PACKAGE,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
        timeout=90,
    )
    if result.returncode == 0 or "opened pointer=" not in result.stdout:
        print(result.stdout, file=sys.stderr)
        raise SystemExit("skip-required-manifest-tail-repair: focused witness did not kill mutant")
    print("PASS skip-required-manifest-tail-repair")

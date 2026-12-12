#!/usr/bin/env python3
"""Run named clean witnesses and two isolated, controlled mutations."""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile


PACKAGE = Path(__file__).resolve().parents[1]
REPO_GO = Path("/workspace/scratch/db-go.09H7UF/go/bin/go")
GO = str(REPO_GO)


def run(test_name: str, overlay: Path | None = None) -> subprocess.CompletedProcess[str]:
    command = [GO, "test", "-count=1", "-v", "-run", f"^{test_name}$"]
    if overlay is not None:
        command.extend(["-overlay", str(overlay)])
    return subprocess.run(
        command,
        cwd=PACKAGE,
        env={
            **os.environ,
            "GOTOOLCHAIN": "local",
            "GOWORK": "off",
            "GOPROXY": "off",
            "GOMAXPROCS": "2",
            "GOFLAGS": "-p=1",
            "GOTMPDIR": "/tmp",
        },
        text=True,
        errors="replace",
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def require_clean(name: str) -> None:
    result = run(name)
    marker = f"--- PASS: {name}"
    if result.returncode != 0 or marker not in result.stdout:
        raise RuntimeError(f"clean witness {name} failed:\n{result.stdout}")
    print(f"CLEAN PASS {name}")


def require_killed(name: str, source: Path, content: str, marker: str) -> None:
    with tempfile.TemporaryDirectory(prefix="db14c3b1-mutation-") as scratch:
        replacement = Path(scratch) / source.name
        replacement.write_text(content, encoding="utf-8")
        overlay = Path(scratch) / "overlay.json"
        overlay.write_text(
            json.dumps({"Replace": {str(source): str(replacement)}}),
            encoding="utf-8",
        )
        result = run(name, overlay)
        if result.returncode == 0 or marker not in result.stdout:
            raise RuntimeError(
                f"mutation {name} was not killed by {marker!r}:\n{result.stdout}"
            )
        print(f"MUTANT KILLED {name}: {marker}")


def main() -> None:
    lower = PACKAGE.parent / "storage-register-history" / "history.go"
    lower_source = lower.read_text(encoding="utf-8")
    anchor = "if operation.Value != current {"
    if lower_source.count(anchor) != 1:
        raise RuntimeError("stale-read mutation anchor is not unique")
    require_clean("TestRejectsInjectedStaleSuccessfulRead")
    require_killed(
        "TestRejectsInjectedStaleSuccessfulRead",
        lower,
        lower_source.replace(anchor, "if false {", 1),
        "injected stale successful read was admitted",
    )

    helper = PACKAGE / "fixture_support_test.go"
    helper_source = helper.read_text(encoding="utf-8")
    helper_anchor = "\toperations[index] = operation"
    if helper_source.count(helper_anchor) != 1:
        raise RuntimeError("recorded-write mutation anchor is not unique")
    require_clean("TestMemoryReadyConcurrentClientHistoryBatches")
    require_killed(
        "TestMemoryReadyConcurrentClientHistoryBatches",
        helper,
        helper_source.replace(
            helper_anchor,
            "\tif operation.Kind == storageregisterhistory.Put || operation.Kind == storageregisterhistory.Delete {\n"
            "\t\toperation.Kind = storageregisterhistory.Get\n"
            "\t}\n"
            "\toperations[index] = operation",
            1,
        ),
        "history not admitted",
    )


if __name__ == "__main__":
    main()

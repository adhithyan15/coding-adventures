#!/usr/bin/env python3
"""Run focused projection and selected-bit mutation controls."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "page_read.go"
GO = os.environ.get("GO") or "go"


def run_control(name: str, anchor: str, replacement: str, test_name: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(anchor) != 1:
        raise RuntimeError(f"{name}: expected exactly one source anchor")
    with tempfile.TemporaryDirectory(prefix=f"nand-block-read-{name}-") as temporary:
        directory = Path(temporary)
        mutant = directory / "page_read.go"
        overlay = directory / "overlay.json"
        mutant.write_text(source.replace(anchor, replacement, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8"
        )
        result = subprocess.run(
            [GO, "test", "-count=1", f"-overlay={overlay}", "-run", f"^{test_name}$", "./..."],
            cwd=ROOT,
            check=False,
            capture_output=True,
            text=True,
        )
        output = result.stdout + result.stderr
        if result.returncode == 0 or marker not in output:
            raise RuntimeError(
                f"{name}: expected failing witness containing {marker!r}; "
                f"exit={result.returncode}\n{output}"
            )
        print(f"{name}: killed by {test_name} ({marker})")


def main() -> None:
    run_control(
        "transpose-rows",
        "strings[bitLine][ordinal] = cell",
        "strings[ordinal][bitLine] = cell",
        "TestIndependentColumnTransposeAndLowestPassBlockers",
        "read observation=",
    )
    run_control(
        "selected-ordinal",
        "nandwordlinebyte.Sense(strings, page, passMilliVolts)",
        "nandwordlinebyte.Sense(strings, 0, passMilliVolts)",
        "TestEveryPageAtMaximumWidthAndAddressPrecedence",
        "page 1 byte=",
    )
    run_control(
        "blocked-selected-one",
        "return nandwordlinebyte.Sense(strings, page, passMilliVolts)",
        "observation, err := nandwordlinebyte.Sense(strings, page, passMilliVolts)\n"
        "\tif err == nil && observation.Strings[0].HasPassBlock {\n"
        "\t\tobservation.Byte |= observation.Strings[0].SelectedBit\n"
        "\t}\n"
        "\treturn observation, err",
        "TestIndependentColumnTransposeAndLowestPassBlockers",
        "blocked selected one leaked into byte",
    )


if __name__ == "__main__":
    main()

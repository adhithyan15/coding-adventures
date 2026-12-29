"""The negative control for the suites: a broken check must fail them.

For each suite the BUILD runs, under ``PYTHONOPTIMIZE=1``:

1. no ``assert`` statement is left in any test source, and
2. a copy of the suite with one false check added fails, and names it.

A gate that cannot fail says nothing when it passes.
"""

from __future__ import annotations

import ast
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from checks import check

TESTS = Path(__file__).resolve().parent
SUITES = (
    "test_board_vm_native.py",
    "test_serial_and_program.py",
    "test_sim.py",
    "test_refusals.py",
    "test_reset_vm.py",
)
MAIN = '\nif __name__ == "__main__":'
BROKEN = """
def test_zz_negative_control():
    check(False, "the negative control")
"""


def main() -> None:
    for source in sorted(TESTS.glob("*.py")):
        tree = ast.parse(source.read_text(encoding="utf-8"))
        lines = [node.lineno for node in ast.walk(tree) if isinstance(node, ast.Assert)]
        check(not lines, f"{source.name} has assert statements at lines {lines}")

    path = os.pathsep.join([str(TESTS), os.environ.get("PYTHONPATH", "")])
    env = {**os.environ, "PYTHONOPTIMIZE": "1", "PYTHONPATH": path}
    for name in SUITES:
        head, main_block, tail = (TESTS / name).read_text(encoding="utf-8").partition(MAIN)
        check(main_block, f"{name} has no main block")
        with tempfile.TemporaryDirectory() as scratch:
            broken = Path(scratch) / name
            broken.write_text(head + BROKEN + main_block + tail, encoding="utf-8")
            ran = subprocess.run(
                [sys.executable, str(broken)],
                env=env,
                capture_output=True,
                text=True,
                timeout=600,
                check=False,
            )
        failed = [line for line in ran.stdout.splitlines() if line.startswith("not ok")]
        check(
            ran.returncode != 0
            and len(failed) == 1
            and failed[0].endswith("test_zz_negative_control"),
            f"{name}: status {ran.returncode}, {failed}, {ran.stderr[-2000:]}",
        )
        print(f"control: {name} fails on a broken check with assertions off")


if __name__ == "__main__":
    main()

"""The negative control for ``check_release.py``.

Run while ``src/`` still holds the probe-enabled library: the check must fail
on it, and fail for that reason, with assertions switched off.  A check that
cannot fail shows nothing about the release library it passes later.
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

check = Path(__file__).with_name("check_release.py")
ran = subprocess.run(
    [sys.executable, str(check)],
    env={**os.environ, "PYTHONOPTIMIZE": "1"},
    capture_output=True,
    text=True,
    check=False,
)
if ran.returncode == 0 or "has the panic probe" not in ran.stderr:
    raise SystemExit(
        "the release check did not refuse a probe-enabled library: "
        f"status {ran.returncode}, {ran.stdout}{ran.stderr}"
    )
print("control: the release check refuses a probe-enabled library")

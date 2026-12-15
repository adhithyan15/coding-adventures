"""CI probe (diagnostic, not for merge): find the unix-tools test module that
removes the repository's root .cargo/config.toml on Windows."""

from __future__ import annotations

import importlib
import sys
from pathlib import Path

from _harness import register_module
from coding_adventures_test_bootstrap import Suite, run_main

TARGET = Path(__file__).resolve().parents[5] / ".cargo" / "config.toml"
print(f"PROBE target={TARGET} present={TARGET.exists()}", flush=True)
tests_dir = Path(__file__).resolve().parent
skip = {"test_chmod", "test_chown", "test_env", "test_ls", "test_realpath", "test_tty"}
for path in sorted(tests_dir.glob("test_*.py")):
    name = path.stem
    if sys.platform == "win32" and name in skip:
        continue
    suite = Suite()
    register_module(suite, importlib.import_module(name))
    try:
        run_main(suite)
    except SystemExit:
        pass
    present = TARGET.exists()
    print(f"PROBE module={name} present_after={present}", flush=True)
    if not present:
        print(f"PROBE-CULPRIT {name}", flush=True)
        raise SystemExit(1)
print("PROBE all modules ran; file still present", flush=True)

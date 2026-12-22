#!/usr/bin/env python3
"""Run every portfolio check registered in ``code/scripts/portfolio_checks.d/``.

Why this exists
===============

Each portfolio check (privacy lint, benchmark-content guard, claims lint,
statistics drift, README drift, ...) used to be a few lines appended to the
``contracts`` job in ``.github/workflows/ci.yml``. That had two costs:

* **Every new check edited ci.yml.** The build tool's CI-gate selection runs
  *every* gate when ci.yml changes (``-ci-gates`` fails open on a workflow
  edit), so a pull request that only added a Python lint ran the full 34-job
  matrix, including five macOS jobs. The repository is public on GitHub's free
  hosted runners (about 20 concurrent jobs, five of them macOS), so those
  pull requests waited most of a day for runners.
* **Checks collided.** Several pull requests appended their step at the same
  place in ci.yml, so each merge left the others conflicting.

Now ci.yml runs one fixed command, ``python3 code/scripts/portfolio_checks.py``,
and each check is one small JSON file in ``portfolio_checks.d/``. Adding a check
adds one file: ci.yml is untouched, so the full matrix is not triggered, and two
pull requests adding two checks never edit the same lines.

Registry format
===============

``portfolio_checks.d/<name>.json``::

    {
      "description": "One sentence: what the check protects.",
      "commands": [
        ["code/scripts/benchmark_content_guard.py"],
        ["-m", "unittest", "discover", "-s", "code/scripts/tests",
         "-p", "test_benchmark_content_guard.py"]
      ]
    }

Each command is the argument list for the Python interpreter running this
script (``sys.executable``); no shell is involved. Either the first argument is
a ``.py`` file under ``code/scripts/`` that must exist, or the arguments are
exactly ``-m unittest discover -s code/scripts/tests -p test_*.py`` naming a
test file that must exist. Anything else is rejected, so a registry file can
only run repository Python checks, never an arbitrary program. A malformed
file, an unknown key, a missing script or an empty registry is an error: the
runner fails closed rather than quietly running fewer checks.

Commands run from the repository root, in file-name order, and every check
runs even after an earlier one fails, so one CI log shows every problem.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
REGISTRY_DIR = Path("code/scripts/portfolio_checks.d")

#: Registry file names: lowercase words joined by dashes, like lessons.d.
NAME_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*\.json$")
#: A script argument: a Python file directly under code/scripts/.
SCRIPT_RE = re.compile(r"^code/scripts/[A-Za-z0-9_]+\.py$")
#: A unittest file directly under code/scripts/tests/.
TEST_RE = re.compile(r"^test_[A-Za-z0-9_]+\.py$")
UNITTEST_PREFIX = ["-m", "unittest", "discover", "-s", "code/scripts/tests", "-p"]
ALLOWED_KEYS = {"description", "commands"}
MAX_COMMANDS = 16


class RegistryError(Exception):
    """A registry file is malformed; the runner refuses to continue."""


@dataclass(frozen=True)
class Check:
    name: str
    description: str
    commands: tuple[tuple[str, ...], ...]


def _validate_command(name: str, command: object, repo_root: Path) -> tuple[str, ...]:
    if not isinstance(command, list) or not command:
        raise RegistryError(f"{name}: each command must be a non-empty list of strings")
    if not all(isinstance(part, str) and part for part in command):
        raise RegistryError(f"{name}: command arguments must be non-empty strings")
    if command[:6] == UNITTEST_PREFIX:
        if len(command) != 7 or not TEST_RE.fullmatch(command[6]):
            raise RegistryError(
                f"{name}: unittest commands must be exactly {UNITTEST_PREFIX + ['test_<name>.py']}"
            )
        target = repo_root / "code/scripts/tests" / command[6]
    else:
        if not SCRIPT_RE.fullmatch(command[0]):
            raise RegistryError(
                f"{name}: a command must start with a code/scripts/<name>.py file "
                f"or be a unittest discover command, got {command[0]!r}"
            )
        target = repo_root / command[0]
    if not target.is_file() or target.is_symlink():
        raise RegistryError(f"{name}: {target.relative_to(repo_root)} does not exist")
    return tuple(command)


def load_registry(repo_root: Path = REPO_ROOT) -> list[Check]:
    """Load and validate every registry file; raise on anything unexpected."""

    directory = repo_root / REGISTRY_DIR
    if not directory.is_dir():
        raise RegistryError(f"{REGISTRY_DIR} is missing")
    checks: list[Check] = []
    for path in sorted(directory.iterdir()):
        if path.name == "README.md":
            continue
        if not NAME_RE.fullmatch(path.name) or path.is_symlink() or not path.is_file():
            raise RegistryError(
                f"{path.name}: not a lowercase-dashed .json registry file"
            )
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
            raise RegistryError(f"{path.name}: unreadable ({error})") from error
        if not isinstance(data, dict) or set(data) != ALLOWED_KEYS:
            raise RegistryError(
                f"{path.name}: keys must be exactly {sorted(ALLOWED_KEYS)}"
            )
        description, commands = data["description"], data["commands"]
        if not isinstance(description, str) or not description.strip():
            raise RegistryError(f"{path.name}: description must be a non-empty string")
        if not isinstance(commands, list) or not 0 < len(commands) <= MAX_COMMANDS:
            raise RegistryError(
                f"{path.name}: commands must list 1 to {MAX_COMMANDS} commands"
            )
        name = path.name[: -len(".json")]
        checks.append(
            Check(
                name,
                description.strip(),
                tuple(_validate_command(path.name, c, repo_root) for c in commands),
            )
        )
    if not checks:
        raise RegistryError(f"{REGISTRY_DIR} has no checks; refusing to report success")
    return checks


def run(checks: list[Check], repo_root: Path = REPO_ROOT) -> list[str]:
    """Run every command of every check; return the names of failed commands."""

    failures: list[str] = []
    for check in checks:
        print(
            f"::group::portfolio check: {check.name} ({check.description})", flush=True
        )
        for command in check.commands:
            # Scripts run isolated (-I: no PYTHON* variables, no user site, no
            # script directory on sys.path), as the old ci.yml steps did.
            # unittest discover needs the test directory importable, so it
            # keeps the default path handling.
            isolate = [] if command[0] == "-m" else ["-I"]
            # A parent's -B is not inherited; isolated children also ignore
            # PYTHON* variables. Make no-bytecode imports explicit in both modes.
            argv = [sys.executable, *isolate, "-B", *command]
            print("$ python3 " + " ".join(command), flush=True)
            result = subprocess.run(argv, cwd=repo_root, check=False)
            if result.returncode != 0:
                failures.append(
                    f"{check.name}: python3 {' '.join(command)} (exit {result.returncode})"
                )
        print("::endgroup::", flush=True)
    return failures


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run the registered portfolio checks.")
    parser.add_argument("--list", action="store_true", help="list the checks and exit")
    options = parser.parse_args(argv)
    try:
        checks = load_registry()
    except RegistryError as error:
        print(f"portfolio_checks: registry error: {error}", file=sys.stderr)
        return 2
    if options.list:
        for check in checks:
            print(f"{check.name}: {check.description}")
        return 0
    failures = run(checks)
    if failures:
        print("portfolio_checks: FAILED", file=sys.stderr)
        for failure in failures:
            print(f"  {failure}", file=sys.stderr)
        return 1
    print(f"portfolio_checks: {len(checks)} check(s) passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

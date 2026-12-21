#!/usr/bin/env python3
"""Rust BUILD test policy gate (CI-S17 phase 1).

Why this exists
===============

A test that is never run reads as coverage.  ``mosaic-compile`` had 34
tests and a BUILD file that said only ``cargo build -p mosaic-compile``,
so no build ever ran them (#22275).  This script finds every Rust crate
whose tests no BUILD file runs.  ``code/specs/CI-S17-rust-builds-run-their-tests.md``
has the rules (R1-R4); this is their mechanical half.

How a crate is judged
=====================

::

    crate dir ──► has tests? ──no──► fine (nothing to run)
                     │yes
                     ▼
         any BUILD / BUILD_<platform> runs *this* crate's tests?
                     │                     │
                    yes                    no
                     ▼                     ▼
                   fine                 finding

"Runs this crate's tests" (R3), per BUILD file:

=========================================  ===================================
BUILD line                                  counts for crate ``foo``?
=========================================  ===================================
``load(".../rust_library.star", ...)``      yes (the rule runs cargo test -p)
``cargo test -p foo -- --nocapture``        yes
``cargo test``                              yes (no package named: this dir)
``cargo test -p bar -p foo``                yes (``foo`` is among them)
``cargo test -p bar``                       no  (R4: another crate's tests)
``cargo build -p foo``                      no  (builds, never tests)
``sh tools/run-tests.sh``                   whatever that script's lines say
=========================================  ===================================

The ratchet
===========

Findings are keyed by the crate's repo-relative directory.  The allowlist
(``code/specs/data/rust-build-tests/allowlist.json``) follows CI-S15:

* an unlisted finding fails, so a new untested crate is rejected;
* a listed crate that is no longer a finding fails, so the entry is
  deleted in the change that fixes it and the crate cannot quietly regress;
* with ``--base-ref REF`` the allowlist may not gain entries relative to
  the one at ``REF``.

Usage::

    python3 code/scripts/rust_build_test_policy.py check [--base-ref origin/main]
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

import tomllib

ALLOWLIST = Path("code/specs/data/rust-build-tests/allowlist.json")

# The trees R1 scans.  Each is walked for directories holding a Cargo.toml.
SCAN_ROOTS = ("code/packages", "code/programs")

# Directories that never hold a crate of their own and are expensive to walk.
SKIP_DIRS = frozenset({"target", "node_modules", ".git", ".build", "build"})

# R2: `#[test]`, `#[tokio::test]`, `#[async_std::test]` ... but not
# `#[test_case(...)]` alone (that crate also needs `#[test]` to run) and not
# `#[cfg(test)]`, which only gates compilation.
TEST_ATTRIBUTE = re.compile(r"#\[\s*(?:[A-Za-z_]\w*\s*::\s*)*test\s*[\]\(]")

# R3: the commands that run Rust tests.  `\b` keeps `cargo testify` out.
TEST_COMMAND = re.compile(
    r"\bcargo\s+(?:\+\S+\s+)?(?:test|nextest|llvm-cov|tarpaulin)\b"
    r"|\bwasm-pack\s+test\b"
)

# `-p foo`, `-pfoo`, `--package foo`, `--package=foo`.
PACKAGE_FLAG = re.compile(r"(?:^|\s)(?:-p\s*|--package(?:\s+|=))([A-Za-z0-9_-]+)")

# A Starlark BUILD that loads one of the Rust rules.  Both rules generate
# `cargo test -p <name>` for the crate they describe.
STARLARK_RUST_RULE = re.compile(
    r'^\s*load\(\s*"[^"]*/rust_(?:library|binary)\.star"', re.MULTILINE
)

# A script the BUILD runs: `sh tools/x.sh`, `bash ./x.sh`, `./x.sh`.
SCRIPT_CALL = re.compile(r"(?:^|[\s;&|])(?:(?:ba)?sh\s+)?((?:\./)?[\w./-]+\.sh)\b")


class PolicyError(Exception):
    """A problem with the inputs (bad allowlist, unknown ref), not a finding."""


@dataclass(frozen=True)
class Finding:
    """One crate whose tests no BUILD runs."""

    crate_dir: str  # repo-relative, forward slashes: the allowlist key
    package: str
    detail: str


# ---------------------------------------------------------------------------
# R1 / R2: what is a crate, and does it have tests?
# ---------------------------------------------------------------------------


def build_files(crate: Path) -> list[Path]:
    """`BUILD` and every `BUILD_<platform>` in the crate directory."""
    return sorted(
        p
        for p in crate.iterdir()
        if p.is_file() and (p.name == "BUILD" or p.name.startswith("BUILD_"))
    )


def package_name(crate: Path) -> str | None:
    """`[package].name`, or None for a workspace-only manifest (R1)."""
    try:
        manifest = tomllib.loads((crate / "Cargo.toml").read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as error:
        raise PolicyError(f"{crate / 'Cargo.toml'}: {error}") from error
    package = manifest.get("package")
    if not isinstance(package, dict):
        return None
    name = package.get("name")
    return name if isinstance(name, str) else None


def rust_files(directory: Path):
    """Every `.rs` file below `directory`, skipping build output."""
    for dirpath, dirnames, filenames in os.walk(directory):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for filename in filenames:
            if filename.endswith(".rs"):
                yield Path(dirpath) / filename


def has_tests(crate: Path) -> bool:
    """R2: an integration test file, or a test attribute in `src/`."""
    tests = crate / "tests"
    if tests.is_dir() and any(rust_files(tests)):
        return True
    src = crate / "src"
    if not src.is_dir():
        return False
    for path in rust_files(src):
        if TEST_ATTRIBUTE.search(path.read_text(encoding="utf-8", errors="replace")):
            return True
    return False


# ---------------------------------------------------------------------------
# R3 / R4: does a BUILD file run this crate's tests?
# ---------------------------------------------------------------------------


def line_runs_tests_of(line: str, package: str) -> bool | str:
    """True if `line` runs `package`'s tests.

    Returns the other package names (a string) when the line runs tests but
    only for other crates (R4), so the finding can say so.  False when the
    line runs no tests at all.
    """
    code = line.split("#", 1)[0]  # a shell comment is not a command
    if not TEST_COMMAND.search(code):
        return False
    named = PACKAGE_FLAG.findall(code)
    if not named or package in named:
        return True
    return ", ".join(named)


def text_runs_tests_of(text: str, package: str, others: list[str]) -> bool:
    for line in text.splitlines():
        verdict = line_runs_tests_of(line, package)
        if verdict is True:
            return True
        if verdict:
            others.append(verdict)
    return False


def scripts_called(text: str, crate: Path) -> list[Path]:
    """Shell scripts inside the crate that `text` runs (one level, R3)."""
    found = []
    for line in text.splitlines():
        code = line.split("#", 1)[0]
        for match in SCRIPT_CALL.finditer(code):
            path = (crate / match.group(1)).resolve()
            # Stay inside the crate: `../other/run.sh` is not this crate's.
            if path.is_file() and crate.resolve() in path.parents:
                found.append(path)
    return found


def build_runs_tests_of(build: Path, crate: Path, package: str, others: list[str]) -> bool:
    text = build.read_text(encoding="utf-8", errors="replace")
    if STARLARK_RUST_RULE.search(text):
        return True
    if text_runs_tests_of(text, package, others):
        return True
    for script in scripts_called(text, crate):
        script_text = script.read_text(encoding="utf-8", errors="replace")
        if text_runs_tests_of(script_text, package, others):
            return True
    return False


def judge(crate: Path, root: Path) -> Finding | None:
    """The finding for one directory, or None if it is fine or no crate."""
    if not (crate / "Cargo.toml").is_file():
        return None
    builds = build_files(crate)
    if not builds:
        return None
    package = package_name(crate)
    if package is None or not has_tests(crate):
        return None
    others: list[str] = []
    for build in builds:
        if build_runs_tests_of(build, crate, package, others):
            return None
    names = ", ".join(b.name for b in builds)
    if others:
        detail = f"{names} run tests only for other packages ({'; '.join(others)})"
    else:
        detail = f"no test command in {names}"
    return Finding(crate.relative_to(root).as_posix(), package, detail)


def scan(root: Path) -> list[Finding]:
    findings = []
    for scan_root in SCAN_ROOTS:
        top = root / scan_root
        if not top.is_dir():
            continue
        for dirpath, dirnames, filenames in os.walk(top):
            dirnames[:] = sorted(
                d for d in dirnames if d not in SKIP_DIRS and not d.startswith(".")
            )
            if "Cargo.toml" in filenames:
                finding = judge(Path(dirpath), root)
                if finding:
                    findings.append(finding)
    return sorted(findings, key=lambda f: f.crate_dir)


# ---------------------------------------------------------------------------
# The ratchet
# ---------------------------------------------------------------------------


def parse_allowlist(text: str, origin: str) -> dict[str, dict]:
    try:
        data = json.loads(text)
    except json.JSONDecodeError as error:
        raise PolicyError(f"{origin}: not JSON ({error})") from error
    if not isinstance(data, dict) or data.get("schema") != 1:
        raise PolicyError(f"{origin}: expected an object with \"schema\": 1")
    entries = data.get("entries")
    if not isinstance(entries, list):
        raise PolicyError(f"{origin}: \"entries\" must be a list")
    out: dict[str, dict] = {}
    for entry in entries:
        if not isinstance(entry, dict):
            raise PolicyError(f"{origin}: every entry must be an object")
        key = entry.get("crate")
        for field in ("crate", "reason", "reference"):
            value = entry.get(field)
            if not isinstance(value, str) or not value.strip():
                raise PolicyError(f"{origin}: entry {key!r} needs a non-empty {field!r}")
        if key in out:
            raise PolicyError(f"{origin}: {key!r} is listed twice")
        out[key] = entry
    return out


def git(root: Path, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["git", *args], cwd=root, capture_output=True, text=True, check=False
    )


def load_base_allowlist(root: Path, ref: str) -> dict[str, dict] | None:
    """The allowlist at `ref`, or None if it did not exist there yet.

    None means "no growth check": the change that creates the allowlist
    cannot have grown it.  An unknown ref is an error, never None, so a
    typo cannot switch the growth check off.
    """
    # Refuse a ref that git could read as an option (CWE-88).
    if not ref or ref.startswith("-") or any(c.isspace() for c in ref):
        raise PolicyError(f"invalid base ref {ref!r}")
    commit = git(root, "rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}")
    if commit.returncode != 0:
        raise PolicyError(f"cannot resolve base ref {ref!r}")
    sha = commit.stdout.strip()
    spec = f"{sha}:{ALLOWLIST.as_posix()}"
    if git(root, "cat-file", "-e", spec).returncode != 0:
        return None
    shown = git(root, "show", spec)
    if shown.returncode != 0:
        raise PolicyError(f"cannot read the allowlist at {ref!r}: {shown.stderr.strip()}")
    return parse_allowlist(shown.stdout, f"{ref}:{ALLOWLIST}")


def compare(
    findings: list[Finding],
    allowed: dict[str, dict],
    base: dict[str, dict] | None,
) -> list[str]:
    """Every ratchet violation, as a printable line.  Empty means pass."""
    problems = []
    found = {f.crate_dir: f for f in findings}
    for key, finding in found.items():
        if key not in allowed:
            problems.append(
                f"{key} ({finding.package}): its tests run in no BUILD: {finding.detail}. "
                f"Add `cargo test -p {finding.package}` to its BUILD."
            )
    for key in allowed:
        if key not in found:
            problems.append(
                f"{key}: listed in {ALLOWLIST} but no longer a finding; delete the entry."
            )
    if base is not None:
        for key in sorted(set(allowed) - set(base)):
            problems.append(f"{key}: added to {ALLOWLIST}; the allowlist may only shrink.")
    return problems


def check(root: Path, base_ref: str | None) -> int:
    allowlist_path = root / ALLOWLIST
    allowed = parse_allowlist(allowlist_path.read_text(encoding="utf-8"), str(ALLOWLIST))
    base = load_base_allowlist(root, base_ref) if base_ref else None
    findings = scan(root)
    problems = compare(findings, allowed, base)
    if problems:
        print("CI-S17: Rust crates whose tests no BUILD runs:", file=sys.stderr)
        for problem in problems:
            print(f"  - {problem}", file=sys.stderr)
        return 1
    print(f"CI-S17: ok ({len(findings)} allow-listed crate(s), all still findings)")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    check_parser = sub.add_parser("check", help="scan the repository and apply the ratchet")
    check_parser.add_argument("--root", type=Path, default=Path.cwd())
    check_parser.add_argument("--base-ref", help="fail if the allowlist grew relative to REF")
    args = parser.parse_args(argv)
    try:
        return check(args.root.resolve(), args.base_ref)
    except PolicyError as error:
        print(f"CI-S17: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())

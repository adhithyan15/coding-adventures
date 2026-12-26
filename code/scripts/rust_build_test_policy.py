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
``cargo build -p foo && cargo test -p bar`` no  (each statement on its own)
``sh tools/run-tests.sh``                   whatever that script's lines say
``BUILD_disabled`` with ``cargo test``      no  (the build tool never runs it)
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
import shlex
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

import tomllib

ALLOWLIST = Path("code/specs/data/rust-build-tests/allowlist.json")

# The trees R1 scans.  Each is walked for directories holding a Cargo.toml.
SCAN_ROOTS = ("code/packages", "code/programs")

# The BUILD files the build tool runs (discovery.go,
# `buildFileCandidatesForPlatform`).  A `BUILD_disabled` is never run, so it
# must not count as running anything.
BUILD_NAMES = ("BUILD", "BUILD_linux", "BUILD_mac", "BUILD_mac_and_linux", "BUILD_windows")

# Never descended into: the build tool's own list (validator/orphans.go,
# `skipDirNames`), so the two agree on what is a package.
SKIP_DIRS = frozenset(
    {".git", "target", "node_modules", "vendor", ".venv", "_build", "deps",
     ".build", "dist-newstyle", ".cargo"}
)

# Repository files are attacker-controlled in a pull request.  A cap keeps
# a hostile one from exhausting memory.  The largest real file scanned is a
# 4.7 MB generated `lib.rs`; anything over the cap is an error, never
# skipped, so an oversized file cannot hide a test either.
MAX_FILE_BYTES = 32 * 1024 * 1024

# R2: `#[test]`, `#[tokio::test]`, `#[async_std::test(…)]`, and the
# attribute macros that generate a `#[test]` themselves: `#[rstest]`,
# `#[test_case(…)]`, `#[wasm_bindgen_test]`.  Not `#[cfg(test)]`, which
# only gates compilation.
TEST_ATTRIBUTE = re.compile(
    r"#\[\s*(?:[A-Za-z_]\w*\s*::\s*)*(?:test|rstest|test_case|wasm_bindgen_test)\s*[\]\(]"
)

# A Starlark BUILD whose targets come from the Rust rules.  Both rules
# generate `cargo test -p <name>` for the crate they describe.
RUST_RULE_CALL = re.compile(r"\brust_(?:library|binary)\(")

# What the build tool's `IsStarlarkBuild` accepts as a first significant
# line: `load(`, `def `, or a known rule call.
STARLARK_FIRST_LINE = re.compile(r"(?:load\(|def |[a-z]+_(?:library|binary)\()")

# A cargo package name (also what `-p` may name).
PACKAGE_NAME = re.compile(r"[A-Za-z0-9_-]+")

# Words that may come before the command itself in a statement.
PREFIX_WORDS = frozenset(
    {"exec", "time", "command", "env", "then", "else", "elif", "do", "if",
     "while", "until", "!", "{", "("}
)
ASSIGNMENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*=")


class PolicyError(Exception):
    """A problem with the inputs (bad allowlist, unknown ref), not a finding."""


@dataclass(frozen=True)
class Finding:
    """One crate whose tests no BUILD runs."""

    crate_dir: str  # repo-relative, forward slashes: the allowlist key
    package: str
    detail: str


# ---------------------------------------------------------------------------
# Reading repository files safely
# ---------------------------------------------------------------------------


def regular_file(path: Path) -> bool:
    """A real file in the repository: not a symlink, device or directory.

    Git can commit symlinks.  Following one could read outside the checkout
    (`BUILD -> /elsewhere`) or never finish (`src/x.rs -> /dev/zero`).
    """
    return path.is_file() and not path.is_symlink()


def real_dir(path: Path) -> bool:
    return path.is_dir() and not path.is_symlink()


def read_text(path: Path, *, strict: bool = False) -> str:
    """At most `MAX_FILE_BYTES` of `path`, as text.  Errors are PolicyErrors."""
    try:
        with path.open("rb") as handle:
            data = handle.read(MAX_FILE_BYTES + 1)
    except OSError as error:
        raise PolicyError(f"{path}: {error}") from error
    if len(data) > MAX_FILE_BYTES:
        raise PolicyError(f"{path}: larger than {MAX_FILE_BYTES} bytes")
    try:
        return data.decode("utf-8", errors="strict" if strict else "replace")
    except UnicodeDecodeError as error:
        raise PolicyError(f"{path}: not UTF-8 ({error})") from error


# ---------------------------------------------------------------------------
# R1 / R2: what is a crate, and does it have tests?
# ---------------------------------------------------------------------------


def build_files(crate: Path) -> list[Path]:
    """The BUILD files of `crate` that the build tool would run."""
    return [crate / name for name in BUILD_NAMES if regular_file(crate / name)]


def package_name(crate: Path) -> str | None:
    """`[package].name`, or None for a workspace-only manifest (R1)."""
    path = crate / "Cargo.toml"
    try:
        manifest = tomllib.loads(read_text(path, strict=True))
    except tomllib.TOMLDecodeError as error:
        raise PolicyError(f"{path}: {error}") from error
    package = manifest.get("package")
    if not isinstance(package, dict):
        return None
    name = package.get("name")
    return name if isinstance(name, str) else None


def rust_files(directory: Path):
    """Every regular `.rs` file below `directory`, skipping build output.

    `os.walk` does not follow symlinked subdirectories; symlinked files are
    skipped by `regular_file`.
    """
    for dirpath, dirnames, filenames in os.walk(directory):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for filename in filenames:
            path = Path(dirpath) / filename
            if filename.endswith(".rs") and regular_file(path):
                yield path


def has_tests(crate: Path) -> bool:
    """R2: an integration test file, or a test attribute in `src/`."""
    tests = crate / "tests"
    if real_dir(tests) and any(rust_files(tests)):
        return True
    src = crate / "src"
    if not real_dir(src):
        return False
    return any(TEST_ATTRIBUTE.search(read_text(path)) for path in rust_files(src))


# ---------------------------------------------------------------------------
# R3 / R4: does a BUILD file run this crate's tests?
# ---------------------------------------------------------------------------
#
# A shell BUILD is split into statements, and each statement is judged on
# its own (R3).  Reading a whole line would let `cargo build -p foo &&
# cargo test -p bar` count for `foo`, or `echo cargo test` count at all.
#
# ==========================================  =============================
# statement                                    counts for crate ``foo``?
# ==========================================  =============================
# ``cargo test`` / ``cargo test -p foo``       yes
# ``cargo test -p bar -p foo``                 yes
# ``cargo nextest run`` / ``cargo llvm-cov``   yes
# ``cargo test -p bar``                        no: another crate (R4)
# ``cargo test -p "$PKG"``                     no: cannot tell which crate
# ``cargo test --no-run`` / ``--doc``          no: compiles, or doc tests only
# ``--manifest-path Cargo.toml`` (or ../)      yes: this crate or its workspace
# ``cargo test --manifest-path x/Cargo.toml``  no: another manifest
# ``cargo test --workspace --exclude foo``     no
# ``cargo nextest list`` / ``llvm-cov report`` no: runs nothing
# ``echo cargo test``                          no: not the command
# ``cargo test -- -p foo``                     after ``--``: not cargo's
# ==========================================  =============================


def statements(text: str) -> list[list[str]]:
    """Shell statements of `text`, as word lists.

    `\\`-newline continuations are joined; `;`, `&`, `&&`, `||` and `|`
    end a statement; `#` starts a comment.  A line shlex cannot split
    (an unclosed quote) yields no statement: it cannot be shown to run
    tests, so it does not count.
    """
    joined = re.sub(r"\\\r?\n", " ", text)
    out: list[list[str]] = []
    for line in joined.splitlines():
        lexer = shlex.shlex(line, posix=True, punctuation_chars=";&|")
        lexer.whitespace_split = True
        lexer.commenters = "#"
        try:
            words = list(lexer)
        except ValueError:
            continue
        current: list[str] = []
        for word in words:
            if word and set(word) <= set(";&|"):
                if current:
                    out.append(current)
                current = []
            else:
                current.append(word)
        if current:
            out.append(current)
    return out


def command_words(statement: list[str]) -> list[str]:
    """`statement` without leading assignments and shell keywords."""
    i = 0
    while i < len(statement) and (
        statement[i] in PREFIX_WORDS or ASSIGNMENT.match(statement[i])
    ):
        i += 1
    return statement[i:]


def flag_value(words: list[str], i: int, short: str | None, long: str) -> tuple[str | None, int]:
    """The value of `-p`/`--package`-style flag at `words[i]`, and the next index."""
    word = words[i]
    if word == long or (short and word == short):
        return (words[i + 1] if i + 1 < len(words) else ""), i + 2
    if word.startswith(long + "="):
        return word[len(long) + 1 :], i + 1
    if short and word.startswith(short) and not word.startswith("--"):
        return word[len(short) :].removeprefix("="), i + 1
    return None, i


def manifest_is_this_crates(value: str, crate: Path | None) -> bool:
    """Whether `--manifest-path value` still reaches `crate`.

    It does when it names the crate's own `Cargo.toml`, or the manifest of a
    directory that contains the crate (its workspace root); `-p` then picks
    the package as usual.  Any other manifest is another crate's.
    """
    if crate is None or not value or "$" in value:
        return False
    target = (crate / value).resolve()
    here = crate.resolve()
    return target.name == "Cargo.toml" and (
        target.parent == here or target.parent in here.parents
    )


def statement_runs_tests_of(
    statement: list[str], package: str, crate: Path | None = None
) -> bool | str:
    """True if `statement` runs `package`'s tests.

    Returns the other package names (a string) when it runs tests of other
    crates only (R4), and False when it runs no tests.  `crate` resolves a
    relative `--manifest-path`.
    """
    argv = command_words(statement)
    if argv[:2] == ["wasm-pack", "test"]:
        return True
    if not argv or argv[0] != "cargo":
        return False
    rest = argv[1:]
    if rest and rest[0].startswith("+"):
        rest = rest[1:]  # `cargo +nightly test`
    if not rest:
        return False
    sub, args = rest[0], rest[1:]
    if sub == "nextest":
        if args[:1] != ["run"]:
            return False  # `list`, `archive`, … run no tests
        args = args[1:]
    elif sub == "llvm-cov":
        if args[:1] and args[0] in ("report", "clean", "show-env", "run"):
            return False
        if args[:1] and args[0] in ("test", "nextest"):
            args = args[1:]
    elif sub not in ("test", "tarpaulin"):
        return False

    packages: list[str] = []
    excluded: list[str] = []
    i = 0
    while i < len(args):
        word = args[i]
        if word == "--":
            break  # the rest goes to the test binary, not to cargo
        if word in ("--no-run", "--doc"):
            return False
        value, after = flag_value(args, i, None, "--manifest-path")
        if value is not None:
            if not manifest_is_this_crates(value, crate):
                return f"manifest {value}"
            i = after
            continue
        value, after = flag_value(args, i, "-p", "--package")
        if value is not None:
            packages.append(value if PACKAGE_NAME.fullmatch(value) else f"unknown({value!r})")
            i = after
            continue
        value, after = flag_value(args, i, None, "--exclude")
        if value is not None:
            excluded.append(value)
            i = after
            continue
        i += 1
    if package in excluded:
        return False
    if packages:
        return True if package in packages else ", ".join(packages)
    return True


def text_runs_tests_of(
    text: str, package: str, others: list[str], crate: Path | None = None
) -> bool:
    for statement in statements(text):
        verdict = statement_runs_tests_of(statement, package, crate)
        if verdict is True:
            return True
        if verdict:
            others.append(verdict)
    return False


def scripts_called(text: str, crate: Path) -> list[Path]:
    """Shell scripts inside the crate that `text` runs (one level, R3).

    Only a statement that *runs* the script counts: `sh x.sh`, `bash ./x.sh`
    or `./x.sh`.  `echo x.sh` does not.
    """
    found = []
    root = crate.resolve()
    for statement in statements(text):
        argv = command_words(statement)
        if argv[:1] in (["sh"], ["bash"]) and len(argv) > 1:
            target = argv[1]
        elif argv and argv[0].endswith(".sh"):
            target = argv[0]
        else:
            continue
        path = (crate / target).resolve()
        # Stay inside the crate: `../other/run.sh` is not this crate's.
        if root in path.parents and regular_file(path):
            found.append(path)
    return found


def is_starlark(text: str) -> bool:
    """The build tool's `IsStarlarkBuild`: judged by the first real line."""
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        return STARLARK_FIRST_LINE.match(stripped) is not None
    return False


def build_runs_tests_of(build: Path, crate: Path, package: str, others: list[str]) -> bool:
    text = read_text(build)
    if is_starlark(text):
        # Starlark is evaluated, never run as shell.
        return RUST_RULE_CALL.search(text) is not None
    if text_runs_tests_of(text, package, others, crate):
        return True
    return any(
        text_runs_tests_of(read_text(script), package, others, crate)
        for script in scripts_called(text, crate)
    )


def judge(crate: Path, root: Path) -> Finding | None:
    """The finding for one directory, or None if it is fine or no crate."""
    if not regular_file(crate / "Cargo.toml"):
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
        if not real_dir(top):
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
    # `type(...) is int`: `true == 1` in Python, and `1.0 == 1`.
    if not isinstance(data, dict) or type(data.get("schema")) is not int or data["schema"] != 1:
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
    # Is the file in the base tree?  `ls-tree` reads trees only, so it works
    # in a blobless clone, and it tells "absent" (empty output) apart from
    # "git failed" (non-zero exit).  Only "absent" may switch the growth
    # check off; any failure is an error (CWE-636).
    listed = git(root, "ls-tree", "--name-only", sha, "--", ALLOWLIST.as_posix())
    if listed.returncode != 0:
        raise PolicyError(f"cannot list the tree of {ref!r}: {listed.stderr.strip()}")
    if not listed.stdout.strip():
        return None
    shown = git(root, "show", f"{sha}:{ALLOWLIST.as_posix()}")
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
    allowed = parse_allowlist(read_text(root / ALLOWLIST, strict=True), str(ALLOWLIST))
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

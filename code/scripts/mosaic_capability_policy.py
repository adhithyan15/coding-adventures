#!/usr/bin/env python3
"""Mosaic capability gate (CI-S18 phase 1, #22274).

Why this exists
===============

``ca-capability-analyzer-rs`` (VER08a) checks that a crate only does what its
``required_capabilities.json`` says it does.  No workflow ran it on the Mosaic
crates, so many of them failed it and a manifest that could not even be loaded
went unnoticed for a whole pull request.  This script runs it on every crate in
the Mosaic set.  ``code/specs/CI-S18-mosaic-capability-gate.md`` has the rules.

The shape of it
===============

::

    Cargo.toml files ──► crate set (seeds + in-repo dependency closure)
                              │  must equal the reviewed list in the data file
                              ▼
    build the analyzer ──► run it on every crate ──► counts per finding kind
                                                          │
                       data file (the recorded counts) ──►│ compare
                                                          ▼
                                          pass, or every reason it failed

The ratchet
===========

A finding's *kind* is its code plus what was found (``CAP001:fs:read:*``).
For one kind in one crate:

=================  ========
measured, recorded  verdict
=================  ========
equal               pass
measured higher     fail (new finding)
measured lower      fail (stale entry: lower it in this change)
=================  ========

A missing entry counts as recorded 0.  Anything that stops a crate from being
measured (no manifest, a manifest that does not load, a crash, a timeout,
output we do not understand) fails; it is never a count of zero.

Fail closed
===========

Every unknown is an error.  The parser below accepts exactly the analyzer's
report format and nothing else, and the data file may not carry an unknown or
repeated key, so a typo cannot silently switch a check off.

Usage::

    python3 code/scripts/mosaic_capability_policy.py check [--base-ref origin/main]
    python3 code/scripts/mosaic_capability_policy.py inventory   # measured counts

Standard library only.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
from collections import Counter
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

import tomllib

DATA_FILE = "code/specs/data/mosaic-capability/allowlist.json"
SCHEMA_VERSION = 1

#: A crate whose directory or package name starts with this is a seed.
SEED_PREFIX = "mos"

#: Component packages whose Cargo.toml only hosts tests.  Analysed, not listed.
HARNESS_ROOTS = ("code/packages/mosaic/", "code/programs/mosaic/")

ANALYZER_PACKAGE = "coding_adventures_ca_capability_analyzer"
ANALYZER_BINARY = "ca-capability-analyzer-rs"
ANALYZER_MANIFEST = "code/packages/rust/ca-capability-analyzer/Cargo.toml"

#: Ceilings.  Each is far above what a healthy run needs.
BUILD_TIMEOUT_SECONDS = 900
RUN_TIMEOUT_SECONDS = 120
MAX_OUTPUT_BYTES = 4 * 1024 * 1024
MAX_INPUT_BYTES = 1024 * 1024


class PolicyError(Exception):
    """A problem that stops the gate from judging.  Always a failure."""


# ---------------------------------------------------------------------------
# Reading the analyzer's report
# ---------------------------------------------------------------------------

_PASS_HEAD = re.compile(r"PASS: package '[^']*' capability check succeeded \(\d+ files scanned, \d+ bytes\)")
_FAIL_HEAD = re.compile(r"FAIL: package '[^']*' has (\d+) capability violation\(s\):")
_SITE = r" detected at .+?:\d+:\d+ \('"
_CAP001 = re.compile(r"  CAP001: Undeclared capability '([a-z]+:[a-z]+:\*)'" + _SITE + r".*'\)")
_CAP002 = re.compile(r"  CAP002: Banned construct '([a-z_]+)'" + _SITE + r".*'\)")
_CAP003 = re.compile(r"  CAP003: Unanalysable construct" + _SITE + r"(.*?)'\): .+")


@dataclass(frozen=True)
class Finding:
    """One violation line.  ``kind`` is the ratchet key; ``line`` names the site."""

    kind: str
    line: str


def parse_report(code: int, text: str) -> list[Finding]:
    """The findings in one analyzer run, or ``PolicyError`` if it is not a report.

    Exit 0 must be a clean report, exit 1 must be a failing report whose stated
    count matches its violation lines.  Every other exit, and any line we do
    not recognise, is an error: guessing would turn garbage into a pass.
    """

    if code == 2:
        first = text.strip().splitlines()[:1]
        raise PolicyError(f"the analyzer could not load or analyse the crate (exit 2): {first[0] if first else 'no message'}")
    if code not in (0, 1):
        how = f"was killed by signal {-code}" if code < 0 else f"exited {code}"
        raise PolicyError(f"the analyzer {how}: {text.strip()[-300:]}")
    lines = text.split("\n")
    if len(lines) < 3 or lines[-1] != "" or not lines[-2].startswith("SUMMARY "):
        raise PolicyError("the analyzer output has no closing SUMMARY line")
    head, body = lines[0], lines[1:-2]
    if code == 0:
        if not _PASS_HEAD.fullmatch(head):
            raise PolicyError(f"exit 0 without a PASS line: {head[:200]!r}")
        for line in body:
            # Notes about excepted constructs and unanalysed dependencies.
            if not line.startswith(("  NOTE: ", "    - ", "  WARN: ")):
                raise PolicyError(f"unexpected line in a passing report: {line[:200]!r}")
        return []
    match = _FAIL_HEAD.fullmatch(head)
    if not match:
        raise PolicyError(f"exit 1 without a FAIL line: {head[:200]!r}")
    findings: list[Finding] = []
    for line in body:
        if line.startswith("  NOTE: "):
            continue
        for code_name, pattern in (("CAP001", _CAP001), ("CAP002", _CAP002), ("CAP003", _CAP003)):
            hit = pattern.fullmatch(line)
            if hit:
                findings.append(Finding(f"{code_name}:{hit.group(1)}", line.strip()))
                break
        else:
            raise PolicyError(f"unrecognised violation line: {line[:200]!r}")
    if not findings or len(findings) != int(match.group(1)):
        raise PolicyError(f"report promises {match.group(1)} violation(s) but lists {len(findings)}")
    return findings


# ---------------------------------------------------------------------------
# The crate set
# ---------------------------------------------------------------------------


def parse_toml(where: str, text: str) -> dict:
    try:
        return tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise PolicyError(f"{where}: not valid TOML: {error}") from error


def _join(base: str, relative: str) -> str:
    """``base/relative`` as a normalised repo-relative path, never outside it."""

    parts: list[str] = []
    for part in (PurePosixPath(base) / relative).parts:
        if part == "..":
            if not parts:
                raise PolicyError(f"{base}: dependency path {relative!r} leaves the repository")
            parts.pop()
        elif part != ".":
            if part.startswith("/"):
                raise PolicyError(f"{base}: dependency path {relative!r} is absolute")
            parts.append(part)
    return "/".join(parts)


def path_dependencies(crate: str, manifests: dict[str, dict]) -> set[str]:
    """In-repository crates that ``crate`` ships with (no dev-dependencies)."""

    manifest = manifests[crate]
    tables = [manifest]
    tables += [t for t in manifest.get("target", {}).values() if isinstance(t, dict)]
    found: set[str] = set()
    for table in tables:
        for section in ("dependencies", "build-dependencies", "build_dependencies"):
            for name, spec in table.get(section, {}).items():
                if not isinstance(spec, dict):
                    continue
                base = crate
                if spec.get("workspace") is True:
                    base, spec = _workspace_dependency(crate, name, manifests)
                if "path" not in spec:
                    continue
                target = _join(base, spec["path"])
                if target not in manifests:
                    raise PolicyError(f"{crate}: path dependency {name!r} has no tracked Cargo.toml at {target}")
                found.add(target)
    return found


def _workspace_dependency(crate: str, name: str, manifests: dict[str, dict]) -> tuple[str, dict]:
    """Resolve ``name.workspace = true`` against the nearest ancestor workspace."""

    parts = crate.split("/")
    for depth in range(len(parts), 0, -1):
        root = "/".join(parts[:depth])
        workspace = manifests.get(root, {}).get("workspace")
        if isinstance(workspace, dict):
            spec = workspace.get("dependencies", {}).get(name)
            if spec is None:
                break
            return root, spec if isinstance(spec, dict) else {}
    raise PolicyError(f"{crate}: workspace dependency {name!r} is not declared by any workspace")


def _is_harness(crate: str) -> bool:
    return (crate + "/").startswith(HARNESS_ROOTS)


def _is_seed(crate: str, manifest: dict) -> bool:
    package = manifest.get("package")
    if not isinstance(package, dict):
        return False  # a bare workspace root
    names = (crate.rsplit("/", 1)[-1], str(package.get("name", "")))
    return any(name.startswith(SEED_PREFIX) for name in names)


def crate_set(manifests: dict[str, dict], excluded: set[str]) -> tuple[list[str], list[str]]:
    """``(mosaic crates, harness crates)``, both sorted.

    ``manifests`` maps each crate directory to its parsed ``Cargo.toml``.
    Exclusion only stops a crate being a *seed*; if something in the set
    depends on it, it is in the set.
    """

    seeds = {c for c, m in manifests.items() if _is_seed(c, m) and not _is_harness(c)}
    for crate in sorted(excluded - seeds):
        raise PolicyError(f"excluded entry {crate} is not a crate whose name starts with {SEED_PREFIX!r}; delete it")
    todo = list(seeds - excluded)
    closure: set[str] = set()
    while todo:
        crate = todo.pop()
        if crate not in closure:
            closure.add(crate)
            todo.extend(path_dependencies(crate, manifests))
    for crate in sorted(excluded & closure):
        raise PolicyError(f"{crate} is excluded but a Mosaic crate depends on it; list it instead")
    harness = [c for c, m in manifests.items() if _is_harness(c) and "package" in m]
    return sorted(closure), sorted(harness)


# ---------------------------------------------------------------------------
# The data file
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Baseline:
    """The reviewed set, its exclusions, and the recorded counts."""

    crates: list[str]
    excluded: dict[str, str]
    findings: dict[str, dict[str, int]]


def _no_duplicates(pairs: list[tuple[str, object]]) -> dict:
    keys = [key for key, _ in pairs]
    if len(keys) != len(set(keys)):
        repeated = sorted(k for k, n in Counter(keys).items() if n > 1)
        raise PolicyError(f"data file repeats the key(s) {repeated}")
    return dict(pairs)


_KIND = re.compile(r"CAP001:[a-z]+:[a-z]+:\*|CAP002:[a-z_]+|CAP003:.*")


def parse_baseline(text: str) -> Baseline:
    """Strict reading of the data file: unknown keys and odd types are errors."""

    try:
        data = json.loads(text, object_pairs_hook=_no_duplicates)
    except (ValueError, RecursionError) as error:
        raise PolicyError(f"data file is not valid JSON: {error}") from error
    wanted = {"schema_version", "_comment", "crates", "excluded", "findings"}
    if not isinstance(data, dict) or set(data) != wanted:
        raise PolicyError(f"data file must have exactly the keys {sorted(wanted)}")
    version = data["schema_version"]
    if type(version) is not int or version != SCHEMA_VERSION:
        raise PolicyError(f"data file schema_version must be {SCHEMA_VERSION}")
    crates, excluded, findings = data["crates"], data["excluded"], data["findings"]
    if not isinstance(crates, list) or not all(isinstance(c, str) for c in crates):
        raise PolicyError("'crates' must be a list of crate directories")
    if crates != sorted(set(crates)):
        raise PolicyError("'crates' must be sorted and free of repeats")
    if not isinstance(excluded, dict) or not all(isinstance(r, str) and r.strip() for r in excluded.values()):
        raise PolicyError("'excluded' must map each crate directory to a reason")
    if not isinstance(findings, dict):
        raise PolicyError("'findings' must be an object")
    for crate, kinds in findings.items():
        if crate not in crates:
            raise PolicyError(f"'findings' names {crate}, which is not in 'crates'")
        if not isinstance(kinds, dict) or not kinds:
            raise PolicyError(f"'findings' for {crate} must be a non-empty object; delete it when clean")
        for kind, count in kinds.items():
            if not _KIND.fullmatch(kind):
                raise PolicyError(f"{crate}: {kind!r} is not a finding kind")
            if type(count) is not int or count < 1:
                raise PolicyError(f"{crate}: the count for {kind} must be a positive integer")
    return Baseline(crates, excluded, findings)


# ---------------------------------------------------------------------------
# The verdict
# ---------------------------------------------------------------------------


def compare(crate: str, findings: list[Finding], recorded: dict[str, int]) -> list[str]:
    """Why one crate's findings disagree with its entry; empty means they agree."""

    measured = Counter(f.kind for f in findings)
    errors: list[str] = []
    for kind in sorted(set(measured) | set(recorded)):
        have, allowed = measured[kind], recorded.get(kind, 0)
        if have == allowed:
            continue
        sites = "".join(f"\n      {f.line}" for f in findings if f.kind == kind)
        if have > allowed:
            errors.append(f"{crate}: {kind}: {have} finding(s), the entry allows {allowed}. Sites:{sites}")
        else:
            errors.append(
                f"{crate}: {kind}: entry says {allowed} but only {have} remain. "
                f"Lower the entry in this change (shrink-only).{sites}"
            )
    return errors


def compare_base(now: Baseline, base: Baseline, existed: Callable[[str], bool]) -> list[str]:
    """Growth relative to the base ref, for crates that already existed there."""

    errors: list[str] = []
    for crate, kinds in sorted(now.findings.items()):
        for kind, count in sorted(kinds.items()):
            before = base.findings.get(crate, {}).get(kind, 0)
            if count > before and existed(crate):
                errors.append(f"{crate}: {kind} grew from {before} to {count} since the base ref; the list only shrinks")
    for crate in sorted(set(now.excluded) - set(base.excluded)):
        if existed(crate):
            errors.append(f"{crate}: newly excluded, but it existed at the base ref")
    return errors


def evaluate(
    manifests: dict[str, dict],
    baseline: Baseline,
    has_manifest: Callable[[str], bool],
    analyze: Callable[[str], tuple[int, str]],
) -> tuple[list[str], dict[str, list[Finding]]]:
    """Run the gate.  Every collaborator is passed in; nothing here does I/O.

    Returns every reason to fail (all crates are judged, so one log shows every
    problem) and the findings measured for each listed crate.
    """

    listed, harness = crate_set(manifests, set(baseline.excluded))
    errors = [f"{c}: in the Mosaic set but not in 'crates'; add it" for c in sorted(set(listed) - set(baseline.crates))]
    errors += [f"{c}: in 'crates' but not in the Mosaic set; remove it" for c in sorted(set(baseline.crates) - set(listed))]
    measured: dict[str, list[Finding]] = {}
    for crate in listed + harness:
        in_harness = crate in harness
        if not in_harness and not has_manifest(crate):
            errors.append(f"{crate}: required_capabilities.json is missing")
            continue
        try:
            findings = parse_report(*analyze(crate))
        except PolicyError as error:
            errors.append(f"{crate}: {error}")
            continue
        if in_harness:
            errors += [f"{crate}: a harness crate may have no findings: {f.line}" for f in findings]
            continue
        measured[crate] = findings
        errors += compare(crate, findings, baseline.findings.get(crate, {}))
    return errors, measured


# ---------------------------------------------------------------------------
# Adapters: the only code here that touches the host
# ---------------------------------------------------------------------------


def run_bounded(argv: list[str], cwd: Path, timeout: float, limit: int = MAX_OUTPUT_BYTES) -> tuple[int, str]:
    """``(exit code, stdout+stderr)``, bounded in time and in bytes read.

    Output goes to a file, so a flood cannot exhaust memory, and the child gets
    its own process group, so a timeout takes its children with it.
    """

    with tempfile.TemporaryFile() as sink:
        try:
            child = subprocess.Popen(
                argv, cwd=cwd, stdin=subprocess.DEVNULL, stdout=sink, stderr=subprocess.STDOUT,
                start_new_session=True,
            )
        except OSError as error:
            raise PolicyError(f"cannot start {argv[0]}: {error}") from error
        try:
            code = child.wait(timeout=timeout)
        except subprocess.TimeoutExpired as error:
            if hasattr(os, "killpg"):
                os.killpg(child.pid, signal.SIGKILL)
            else:  # pragma: no cover - Windows has no process groups here
                child.kill()
            child.wait()
            raise PolicyError(f"{argv[0]} timed out after {timeout}s") from error
        sink.seek(0)
        raw = sink.read(limit + 1)
    if len(raw) > limit:
        raise PolicyError(f"{argv[0]} printed more than {limit} bytes")
    try:
        return code, raw.decode("utf-8")
    except UnicodeDecodeError as error:
        raise PolicyError(f"{argv[0]} printed bytes that are not UTF-8") from error


def read_text(path: Path) -> str:
    try:
        with path.open("rb") as handle:
            raw = handle.read(MAX_INPUT_BYTES + 1)
        if len(raw) > MAX_INPUT_BYTES:
            raise PolicyError(f"{path}: larger than {MAX_INPUT_BYTES} bytes")
        return raw.decode("utf-8")
    except (OSError, UnicodeDecodeError) as error:
        raise PolicyError(f"cannot read {path}: {error}") from error


def git(root: Path, *args: str) -> tuple[int, str]:
    done = subprocess.run(["git", "-C", str(root), *args], capture_output=True, text=True, check=False, timeout=120)
    return done.returncode, done.stdout


def load_manifests(root: Path) -> dict[str, dict]:
    """Every tracked ``Cargo.toml`` under ``code/``, parsed."""

    code, out = git(root, "ls-files", "-z", "--", "code/*Cargo.toml")
    if code != 0 or not out:
        raise PolicyError("git ls-files found no Cargo.toml under code/")
    manifests = {}
    for name in out.split("\0"):
        if name.rsplit("/", 1)[-1] == "Cargo.toml":
            crate = name.rsplit("/", 1)[0]
            manifests[crate] = parse_toml(name, read_text(root / name))
    return manifests


def cargo_command(root: Path) -> list[str]:
    """``cargo``, on the exact toolchain ``mise.toml`` pins when rustup is here."""

    cargo = shutil.which("cargo")
    if cargo is None:
        raise PolicyError("cargo is not installed, so the analyzer cannot be built")
    pins = root / "mise.toml"
    if pins.is_file() and shutil.which("rustup"):
        version = parse_toml("mise.toml", read_text(pins)).get("tools", {}).get("rust")
        if isinstance(version, str) and re.fullmatch(r"\d+\.\d+\.\d+", version):
            return [cargo, f"+{version}"]
    return [cargo]


def build_analyzer(root: Path, cargo: list[str], target_dir: str | None) -> Path:
    """Build the analyzer from this checkout and return the binary cargo made."""

    argv = cargo + [
        "build", "--locked", "--release", "--message-format=json-render-diagnostics",
        "--manifest-path", str(root / ANALYZER_MANIFEST), "-p", ANALYZER_PACKAGE,
    ]
    if target_dir is not None:
        argv += ["--target-dir", target_dir]
    code, out = run_bounded(argv, root, BUILD_TIMEOUT_SECONDS, limit=4 * MAX_OUTPUT_BYTES)
    if code != 0:
        raise PolicyError(f"building the analyzer failed (exit {code}):\n{out[-3000:]}")
    for line in out.splitlines():
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except ValueError:
            continue
        is_binary = message.get("target", {}).get("name") == ANALYZER_BINARY
        if message.get("reason") == "compiler-artifact" and is_binary and message.get("executable"):
            return Path(message["executable"])
    raise PolicyError("cargo built nothing called " + ANALYZER_BINARY)


def base_baseline(root: Path, ref: str) -> Baseline | None:
    """The data file at ``ref``; ``None`` only if the file is not there yet."""

    if ref.startswith("-") or git(root, "rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}")[0] != 0:
        raise PolicyError(f"base ref {ref!r} is not a commit")
    code, listing = git(root, "ls-tree", "--name-only", ref, "--", DATA_FILE)
    if code != 0:
        raise PolicyError(f"cannot list {DATA_FILE} at {ref}")
    if not listing.strip():
        return None
    code, text = git(root, "show", f"{ref}:{DATA_FILE}")
    if code != 0:
        raise PolicyError(f"cannot read {DATA_FILE} at {ref}")
    return parse_baseline(text)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=("check", "inventory"))
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--base-ref")
    parser.add_argument("--analyzer", type=Path, help="use this binary instead of building one")
    parser.add_argument("--timeout", type=float, default=RUN_TIMEOUT_SECONDS)
    args = parser.parse_args(argv)
    root = args.root.resolve()
    try:
        baseline = parse_baseline(read_text(root / DATA_FILE))
        manifests = load_manifests(root)
        with tempfile.TemporaryDirectory(prefix="mosaic-capability-") as target:
            if args.analyzer:
                binary = args.analyzer.resolve()
            else:
                # A private target directory unless the caller chose one, so the
                # gate leaves nothing behind in the checkout.
                private = None if "CARGO_TARGET_DIR" in os.environ else target
                binary = build_analyzer(root, cargo_command(root), private)
            errors, measured = evaluate(
                manifests,
                baseline,
                lambda crate: (root / crate / "required_capabilities.json").is_file(),
                lambda crate: run_bounded([str(binary), "--dir", str(root / crate)], root, args.timeout),
            )
        if args.base_ref:
            base = base_baseline(root, args.base_ref)
            if base is not None:
                errors += compare_base(
                    baseline,
                    base,
                    lambda crate: git(root, "cat-file", "-e", f"{args.base_ref}:{crate}/Cargo.toml")[0] == 0,
                )
    except (PolicyError, subprocess.TimeoutExpired, OSError) as error:
        print(f"mosaic capability gate: FAIL: {error}", file=sys.stderr)
        return 2
    if args.command == "inventory":
        # A crate that could not be measured must not read as a clean one.
        unmeasured = sorted(set(baseline.crates) - set(measured))
        if unmeasured:
            print("\n".join(f"  - {e}" for e in errors), file=sys.stderr)
            print(f"mosaic capability gate: FAIL: {len(unmeasured)} crate(s) not measured", file=sys.stderr)
            return 1
        counts = {c: dict(sorted(Counter(f.kind for f in fs).items())) for c, fs in sorted(measured.items()) if fs}
        print(json.dumps(counts, indent=2))
        return 0
    if errors:
        print(f"mosaic capability gate: FAIL ({len(errors)} problem(s))", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    total = sum(len(f) for f in measured.values())
    print(f"mosaic capability gate: PASS ({len(measured)} crates, {total} recorded findings)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

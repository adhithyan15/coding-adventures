#!/usr/bin/env python3
"""Collect exact Cargo evidence from an isolated protected worker.

The worker authenticates the issuer revision and the PR event before calling
this tool. This command checks those identities against the local Git objects,
then runs the approved collector on the subject as data. Its output is evidence
for the requested contexts. Authenticating the worker and proving coverage of
all actual build contexts belong to the protected consumer.
"""
from __future__ import annotations

import argparse
import json
import math
import os
import re
import subprocess
import sys
from dataclasses import asdict, dataclass
from importlib.util import find_spec
from pathlib import Path


OID = re.compile(r"[0-9a-f]{40}")
GIT_ENV = {
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_NO_REPLACE_OBJECTS": "1",
    "GIT_NO_LAZY_FETCH": "1",
    "GIT_TERMINAL_PROMPT": "0",
}
ISSUER_INPUTS = (
    "code/scripts/mosaic_protected_extern_issuer.py",
    "code/scripts/mosaic_capability_policy.py",
    "code/scripts/cargo_lockfiles.py",
)


class IssuerError(Exception):
    """The protected evidence request could not be fulfilled."""


@dataclass(frozen=True)
class Subject:
    base: str
    head: str
    merge: str
    tree: str


def check_environment() -> None:
    if sys.platform != "linux" or not sys.flags.isolated:
        raise IssuerError("run the issuer on Linux with python3 -I")
    if os.environ.get("PATH") != os.defpath:
        raise IssuerError("the protected issuer needs the system-only PATH")
    inherited = {key: value for key, value in os.environ.items() if key.startswith("GIT_")}
    if inherited != GIT_ENV:
        raise IssuerError("unexpected protected Git environment")


def git(root: Path, *args: str) -> bytes:
    result = subprocess.run(
        ["/usr/bin/git", "-C", str(root), *args], check=False, capture_output=True, timeout=30,
    )
    if result.returncode:
        raise IssuerError(f"Git {args[0]} could not verify the protected checkout")
    return result.stdout


def exact_root(root: Path, commit: str) -> None:
    if not OID.fullmatch(commit):
        raise IssuerError("protected checkout identity needs a full object ID")
    top = git(root, "rev-parse", "--show-toplevel").decode().strip()
    if Path(top) != root or git(root, "rev-parse", "HEAD^{commit}").decode().strip() != commit:
        raise IssuerError("protected checkout root or commit differs from the requested identity")


def verify_subject(root: Path, subject: Subject) -> None:
    if not all(OID.fullmatch(value) for value in asdict(subject).values()) or subject.base == subject.head:
        raise IssuerError("subject requires distinct full base and head IDs and exact merge and tree IDs")
    exact_root(root, subject.merge)
    expected = [subject.merge, subject.tree, subject.base, subject.head]
    if git(root, "show", "-s", "--format=%H %T %P", "HEAD").decode().split() != expected:
        raise IssuerError("checked-out merge differs from the requested ordered parents or tree")


def verify_issuer(root: Path, commit: str, subject_root: Path) -> None:
    if root.is_relative_to(subject_root) or subject_root.is_relative_to(root):
        raise IssuerError("the worker must isolate the issuer and subject in separate checkouts")
    if Path(__file__).resolve() != root / ISSUER_INPUTS[0]:
        raise IssuerError("execute the approved launcher from the protected issuer checkout")
    exact_root(root, commit)
    for relative in ISSUER_INPUTS:
        source = root / relative
        if source.resolve() != source or not source.is_file() or source.stat().st_size > 1024 * 1024:
            raise IssuerError("the protected issuer source is missing or redirected")
        if source.read_bytes() != git(root, "cat-file", "blob", f"{commit}:{relative}"):
            raise IssuerError("a protected issuer source differs from the approved revision")
    bytecode = Path(__file__).parent / "__pycache__"
    if bytecode.exists() or bytecode.is_symlink():
        raise IssuerError("the protected issuer checkout contains a bytecode cache")


def issue(args: argparse.Namespace) -> dict:
    check_environment()
    root = args.root.resolve()
    issuer = args.issuer_root.resolve()
    subject = Subject(args.base, args.head, args.merge, args.tree)
    verify_subject(root, subject)
    verify_issuer(issuer, args.issuer_commit, root)
    if not math.isfinite(args.timeout) or not 0 < args.timeout <= 900:
        raise IssuerError("protected evidence requires a finite timeout up to 900 seconds")
    if len(args.resolve_from) != len(set(args.resolve_from)):
        raise IssuerError("repeat each audited consuming context only once")
    if bool(args.resolve_from) != bool(args.target):
        raise IssuerError("consuming contexts require one approved native target")

    # With isolated Python, only the checked issuer checkout supplies this
    # repository module. The candidate working tree never joins sys.path.
    sys.dont_write_bytecode = True
    scripts = issuer / "code/scripts"
    sys.path.append(str(scripts))
    for name in ("mosaic_capability_policy", "cargo_lockfiles"):
        spec = find_spec(name)
        if spec is None or spec.origin != str(scripts / f"{name}.py"):
            raise IssuerError("the protected collector import does not resolve to its approved source")
    from mosaic_capability_policy import Deadline, PolicyError, extern_context

    deadline = Deadline(args.timeout)
    contexts = []
    try:
        for consuming in (None, *sorted(args.resolve_from)):
            context = extern_context(
                root, args.crate, subject.merge, args.trusted_toolchain, args.toolchain_fingerprints,
                args.trusted_cargo_home, deadline.limit(args.timeout), resolve_from=consuming,
                target_host=args.target if consuming else None, module=args.module,
            )
            contexts.append(context)
    except PolicyError as error:
        raise IssuerError(str(error)) from error
    if len({context["toolchain_pin_sha256"] for context in contexts}) != 1:
        raise IssuerError("approved toolchain inputs changed between requested contexts")
    verify_subject(root, subject)
    verify_issuer(issuer, args.issuer_commit, root)
    return {
        "schema": "mosaic-protected-extern-evidence-v1",
        "scope": "requested-contexts-only",
        "issuer_commit": args.issuer_commit,
        "subject": asdict(subject),
        "contexts": contexts,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    for flag in ("root", "issuer-root", "trusted-toolchain", "toolchain-fingerprints", "trusted-cargo-home"):
        parser.add_argument(f"--{flag}", required=True, type=Path)
    for flag in ("base", "head", "merge", "tree", "issuer-commit", "crate"):
        parser.add_argument(f"--{flag}", required=True)
    parser.add_argument("--resolve-from", action="append", default=[])
    parser.add_argument("--target")
    parser.add_argument("--module")
    parser.add_argument("--timeout", type=float, default=120)
    args = parser.parse_args()
    try:
        result = issue(args)
    except (IssuerError, OSError, subprocess.SubprocessError, ValueError) as error:
        print(f"protected extern evidence unavailable: {json.dumps(str(error))}", file=sys.stderr)
        return 2
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())

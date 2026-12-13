#!/usr/bin/env python3
"""VER35a: capture exact candidate byte identities; never grant eligibility.

This is the host application boundary, not a registry client. It streams
explicit finalized inputs from trusted immutable staging, then emits a portable
record without paths. Reports remain opaque bytes: hashing an invented report
does not authenticate it. The source revision is the trusted caller's expected
identity, not a source-to-artifact proof. Independent validation and hardware
approval are separate work under VER35.

Capture writes canonical JSON to stdout. Check recaptures expected identities
and compares exact bytes, without parsing an untrusted record. Thus alternate
JSON spellings, duplicate keys and invented authorization fields cannot be
smuggled through a permissive parser. No input is written or executed.

Example (all paths refer to a finalized, caller-owned staging snapshot)::

    python3 code/scripts/ver35_candidate.py capture \
      --package rust/wasm-leb128 --version 0.2.0 --registry https://crates.io \
      --source-revision <full-commit> --artifact <crate> --declaration <json> \
      --evidence runtime=<report> --policy capability=<policy> > candidate.json

Use the same options with ``check --record candidate.json`` to recheck byte
identity. Success establishes neither release qualification nor approval.
Contract: code/specs/VER35a-candidate-identity-capture.md.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import stat
import sys
from contextlib import contextmanager
from pathlib import Path

SCHEMA = "ver35-candidate-identity-v1"
MAX_ARTIFACT_BYTES = 64 * 1024 * 1024
MAX_DECLARATION_BYTES = 1024 * 1024
MAX_METADATA_BYTES = 8 * 1024 * 1024
MAX_TOTAL_BYTES = 128 * 1024 * 1024
MAX_RECORD_BYTES = 128 * 1024
NAME_RE = re.compile(r"[a-z][a-z0-9_-]{0,63}\Z")
REVISION_RE = re.compile(r"[0-9a-f]{40}\Z")
SEMVER_RE = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?\Z"
)


class CandidateError(Exception):
    """A refusal containing fixed role descriptions, never input contents."""


def _validate_metadata(package, version, registry, source_revision):
    if package != "rust/wasm-leb128" or registry != "https://crates.io":
        raise CandidateError("unsupported pilot package or registry")
    if not isinstance(source_revision, str) or not REVISION_RE.fullmatch(
        source_revision
    ):
        raise CandidateError("source revision must be a full lowercase commit identity")
    match = (
        SEMVER_RE.fullmatch(version)
        if isinstance(version, str) and len(version) <= 128
        else None
    )
    if not match:
        raise CandidateError("version must be canonical SemVer")
    prerelease = match.group(4)
    if prerelease and any(
        part.isdigit() and len(part) > 1 and part[0] == "0"
        for part in prerelease.split(".")
    ):
        raise CandidateError(
            "numeric prerelease identifiers must not have leading zeroes"
        )


def _named_inputs(pairs, limit):
    if not 1 <= len(pairs) <= limit:
        raise CandidateError("invalid number of named identity inputs")
    result = {}
    for name, path in pairs:
        if not isinstance(name, str) or not NAME_RE.fullmatch(name) or name in result:
            raise CandidateError("invalid or duplicate identity input name")
        result[name] = path
    return result


@contextmanager
def _open_regular(path):
    """Walk every component without following links, including ancestors.

    Opening just the leaf with O_NOFOLLOW would still follow a linked parent.
    Directory descriptors keep each lookup attached to the directory we opened.
    The leaf is nonblocking so a FIFO cannot hang before fstat refuses it.
    """
    if (
        os.name != "posix"
        or not hasattr(os, "O_NOFOLLOW")
        or not hasattr(os, "O_DIRECTORY")
        or os.open not in os.supports_dir_fd
    ):
        raise CandidateError("safe descriptor-relative no-follow opens are unavailable")
    path = Path(path)
    if ".." in path.parts:
        raise CandidateError("parent traversal in an input path is refused")
    parts = Path(os.path.abspath(path)).parts[1:]
    if not parts:
        raise CandidateError("input must name a regular file")
    directory = leaf = None
    try:
        flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
        directory = os.open("/", flags)
        for part in parts[:-1]:
            next_directory = os.open(part, flags, dir_fd=directory)
            os.close(directory)
            directory = next_directory
        leaf = os.open(
            parts[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory
        )
        yield leaf
    except (OSError, ValueError):
        raise CandidateError("input cannot be safely read") from None
    finally:
        if leaf is not None:
            os.close(leaf)
        if directory is not None:
            os.close(directory)


def _stamp(info):
    return (
        info.st_dev,
        info.st_ino,
        info.st_size,
        info.st_mode,
        info.st_uid,
        info.st_gid,
        info.st_nlink,
        info.st_mtime_ns,
        info.st_ctime_ns,
    )


def _read_identity(path, limit, *, collect=False):
    """Hash bounded chunks; only the small record is ever collected in memory.

    Descriptor stamps detect observed concurrent changes, not an atomic
    multi-file snapshot. Immutable trusted staging remains a precondition.
    """
    with _open_regular(path) as descriptor:
        before = os.fstat(descriptor)
        if not stat.S_ISREG(before.st_mode) or before.st_nlink != 1:
            raise CandidateError("input must be a regular file with exactly one link")
        if before.st_size > limit:
            raise CandidateError("input exceeds its byte limit")
        digest, length = hashlib.sha256(), 0
        chunks = [] if collect else None
        while True:
            chunk = os.read(descriptor, min(64 * 1024, limit - length + 1))
            if not chunk:
                break
            length += len(chunk)
            if length > limit:
                raise CandidateError("input exceeds its byte limit")
            digest.update(chunk)
            if chunks is not None:
                chunks.append(chunk)
        if length != before.st_size or _stamp(before) != _stamp(os.fstat(descriptor)):
            raise CandidateError("input changed while being read")
        identity = {"length": length, "sha256": digest.hexdigest()}
        return identity, b"".join(chunks) if chunks is not None else None


def capture_candidate(
    *,
    package,
    version,
    registry,
    source_revision,
    artifact,
    declaration,
    evidence,
    policy,
):
    """Capture identities only; never interpret evidence or issue permission."""
    _validate_metadata(package, version, registry, source_revision)
    evidence = _named_inputs(evidence, 32)
    policy = _named_inputs(policy, 16)
    total = 0

    def identify(path, cap):
        nonlocal total
        identity, _ = _read_identity(path, min(cap, MAX_TOTAL_BYTES - total))
        total += identity["length"]
        return identity

    record = {
        "schema": SCHEMA,
        "package": package,
        "version": version,
        "registry": registry,
        "source_revision": source_revision,
        "artifact": identify(artifact, MAX_ARTIFACT_BYTES),
        "declaration": identify(declaration, MAX_DECLARATION_BYTES),
        "evidence": {
            name: identify(path, MAX_METADATA_BYTES)
            for name, path in sorted(evidence.items())
        },
        "policy": {
            name: identify(path, MAX_METADATA_BYTES)
            for name, path in sorted(policy.items())
        },
    }
    return (
        json.dumps(
            record, sort_keys=True, separators=(",", ":"), ensure_ascii=True
        ).encode("ascii")
        + b"\n"
    )


def verify_candidate(record, **expected_inputs):
    """Require the exact canonical record of the caller's expected inputs.

    Comparing bytes avoids needing to trust a JSON parser's duplicate-key,
    float, nesting or extension-field behaviour at the verification boundary.
    A match says nothing about semantic evidence validity or authorization.
    """
    _, raw = _read_identity(record, MAX_RECORD_BYTES, collect=True)
    if raw != capture_candidate(**expected_inputs):
        raise CandidateError(
            "record does not match the canonical expected candidate identity"
        )


class _Parser(argparse.ArgumentParser):
    def error(self, message):
        # argparse's default may echo arbitrary input text into CI logs.
        raise CandidateError("invalid command options")


def _pair(value):
    if "=" not in value:
        raise CandidateError("named input must have NAME=PATH form")
    name, path = value.split("=", 1)
    if not path:
        raise CandidateError("named input path is required")
    return name, Path(path)


def main(argv=None):
    parser = _Parser(description=__doc__)
    subcommands = parser.add_subparsers(dest="command", required=True)
    for name in ["capture", "check"]:
        subparser = subcommands.add_parser(name)
        for option in [
            "package",
            "version",
            "registry",
            "source-revision",
            "artifact",
            "declaration",
        ]:
            subparser.add_argument("--" + option, required=True)
        for option in ["evidence", "policy"]:
            subparser.add_argument("--" + option, action="append", required=True)
        if name == "check":
            subparser.add_argument("--record", required=True)
    try:
        options = vars(parser.parse_args(argv))
        command = options.pop("command")
        record = options.pop("record", None)
        options["evidence"] = [_pair(value) for value in options["evidence"]]
        options["policy"] = [_pair(value) for value in options["policy"]]
        if command == "capture":
            sys.stdout.buffer.write(capture_candidate(**options))
        else:
            verify_candidate(record, **options)
            print(
                "Candidate identity matches; eligibility and approval are not established."
            )
        return 0
    except CandidateError as error:
        print(f"Candidate identity refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())

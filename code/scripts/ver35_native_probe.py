"""Admitted native pilot capture diagnostic, never capability qualification.

Snapshot and project the subject as data before host tools run. Trusted host
runtime provenance is an application precondition; no candidate goes to ldd or
a host loader. The independent outer tracer starts at exec, before inner arming.
Raw frames/exit status are data, not an evidence verdict. Contract: VER35l.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import platform
import re
import sys
import uuid
from dataclasses import asdict
from pathlib import Path

# Isolated Python admits only this resolved trusted tool root for siblings.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_outer_probe as outer
from ver35_candidate import CandidateError, _read_identity
from ver35_elf import MAX_FILE, NativeError, project_elf64

SCHEMA = "ver35-native-capture-diagnostic-v1"
SUBJECT = "/subject/codec-validator"
NEEDED = ("libgcc_s.so.1", "libc.so.6", "ld-linux-x86-64.so.2")
RUNTIME = ("/lib/x86_64-linux-gnu/libgcc_s.so.1", "/lib/x86_64-linux-gnu/libc.so.6",
           "/lib64/ld-linux-x86-64.so.2")
MAX_STAGED = 128 * 1024 * 1024


class NativeProbeError(Exception):
    """Fixed refusal without paths, native output or tool errors."""


def _snapshot(path, expected_sha256):
    if (type(expected_sha256) is not str or not re.fullmatch(r"[0-9a-f]{64}", expected_sha256)
            or platform.machine() != "x86_64"):
        raise NativeProbeError("native diagnostic identity or host profile is unsupported")
    try:
        identity, payload = _read_identity(Path(path), MAX_FILE, collect=True)
        if identity["sha256"] != expected_sha256:
            raise NativeProbeError("native diagnostic subject identity differs")
        projection = _admit_bytes(payload, expected_sha256)
        return payload, projection
    except (CandidateError, NativeError, OSError, TypeError, ValueError):
        raise NativeProbeError("native diagnostic subject admission refused") from None


def _admit_bytes(payload, expected_sha256):
    if (type(payload) is not bytes or not payload or len(payload) > MAX_FILE
            or type(expected_sha256) is not str or not re.fullmatch(r"[0-9a-f]{64}", expected_sha256)
            or platform.machine() != "x86_64" or hashlib.sha256(payload).hexdigest() != expected_sha256):
        raise NativeProbeError("native diagnostic byte identity or profile is unsupported")
    try:
        projection = project_elf64(payload, architecture="x86_64")
    except NativeError:
        raise NativeProbeError("native diagnostic subject admission refused") from None
    if projection.needed != NEEDED:
        raise NativeProbeError("native diagnostic dependency profile is unsupported")
    return projection


def _stage(run, subject):
    payloads, identities = outer._bundle(run)
    # The bundle contains only fixed trusted tools and their trusted runtime.
    # Resolve only this fixed host libgcc path, never a subject-supplied path.
    extra = RUNTIME[0]
    if extra.lstrip("/") not in payloads:
        try:
            identity, payload = _read_identity(Path(extra).resolve(strict=True), 16 * 1024 * 1024, collect=True)
        except (CandidateError, OSError, RuntimeError):
            raise NativeProbeError("trusted diagnostic runtime is unavailable") from None
        payloads[extra.lstrip("/")], identities[extra] = payload, identity
    if any(path.lstrip("/") not in payloads for path in RUNTIME) or SUBJECT.lstrip("/") in payloads:
        raise NativeProbeError("trusted diagnostic runtime layout is unsupported")
    if sum(len(payload) for payload in payloads.values()) + len(subject) > MAX_STAGED:
        raise NativeProbeError("native diagnostic staging exceeds limit")
    payloads[SUBJECT.lstrip("/")] = subject
    return payloads, identities


def capture_native_pilot(path, expected_sha256, *, docker=None):
    """Admit one immutable snapshot, then capture only the fixed pilot argv.

    Caller-expected binary identity does not authenticate source, installed
    archive, runtime bytes or approval. Returned raw trace still requires the
    strict grammar/coverage/baseline checks before any capability claim.
    """
    subject, projection = _snapshot(path, expected_sha256)
    return _capture_subject(subject, projection, docker=docker)


def capture_native_bytes(subject, expected_sha256, *, docker=None):
    """Admit immutable returned bytes directly; never re-open a subject path."""
    projection = _admit_bytes(subject, expected_sha256)
    return _capture_subject(subject, projection, docker=docker)


def _capture_subject(subject, projection, *, docker):
    # This nonce is an inner child argument, not an authoritative ARMED receipt.
    # The outer lifecycle has its own independently generated resource nonce.
    fixture = (SUBJECT, "--rcg-child", "ver35-native-" + uuid.uuid4().hex, "enforce", "--rcg-container")
    try:
        captured = outer._capture_outer(lambda run: _stage(run, subject), {"pilot": fixture}, docker=docker)
        status, stdout, stderr, trace = captured["frames"]["pilot"]
        if status != 0:
            raise NativeProbeError("native diagnostic subject exited unsuccessfully")
    except outer.ProbeError:
        raise NativeProbeError("native diagnostic outer capture failed") from None
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "subject": asdict(projection), "image": captured["image"], "runtime": captured["tools"],
            "argv": list(fixture), "subject_returncode": status,
            "streams": {name: {"length": len(payload), "sha256": hashlib.sha256(payload).hexdigest(),
                                "base64": base64.b64encode(payload).decode("ascii")}
                        for name, payload in (("stdout", stdout), ("stderr", stderr), ("trace", trace))}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--subject", required=True)
    parser.add_argument("--expected-sha256", required=True)
    args = parser.parse_args(argv)
    try:
        result = capture_native_pilot(args.subject, args.expected_sha256)
    except NativeProbeError as error:
        print(json.dumps({"schema": SCHEMA, "diagnostic_only": True, "status": "unavailable-or-failed",
                          "eligibility": "not-evaluated", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Shared negative-control (sabotage) checker for Warrant adopters (WD-HARN1c).

What a negative control is
==========================

A Warrant adopter proves its tests can fail.  BUILD injects a *fault* into the
subject (``WARRANT_EVIDENCE_FAULT=flip-result-bit``), aims the generated test
target at a cheap subset (``WARRANT_EVIDENCE_FILTER=...``), runs it, and
requires the run to *fail loudly*.  A suite that stays green with a bug
planted in the code under test is a suite that tests nothing.

Until this script existed, that "fail loudly" check was a shell fragment
copied into about 500 BUILD lines in four dialects (``grep -q``, ``awk``,
``findstr`` in a pipe, ``findstr`` over a ``%TEMP%`` file).  Each copy could
only look at text: none of them could see the exit status, and the Windows
one had never executed its bail-out branch.  This file is the one
implementation, and it has tests that run on every OS.

The command line
================

    [FAULT/FILTER ENVIRONMENT] python3 warrant_negctl.py -- CMD [ARG ...]

* Optional checker options (currently ``--expect-failure-id ID``) precede ``--``.
  Everything after ``--`` is the sabotage command.  It is run **directly**:
  no shell, no ``2>/dev/null`` or shell pipe.  Quoting
  therefore cannot differ between ``sh`` and ``cmd``.
* The fault and the filter are **not** arguments.  They travel in the
  environment, exactly as the existing BUILD lines already pass them, and the
  child inherits them unchanged.
* stdout and stderr are captured in private temporary files. The deadline is
  measured against the direct command process, so a descendant retaining an
  inherited Windows output handle cannot keep the checker waiting for pipe EOF.
  TemporaryFile creates and removes the capture files; parallel builds do not
  race or reuse stale output.
* Exit status of this script: ``0`` the control caught the fault; ``1`` it did
  not (the reasons and the captured output are printed); ``2`` bad usage.

Adopter line format
===================

Unix (``BUILD`` and ``BUILD_linux``, from ``code/packages/<lang>/<pkg>/``)::

    WARRANT_EVIDENCE_FAULT=flip-result-bit WARRANT_EVIDENCE_FILTER=/exhaustive/round_trip python3 ../../../scripts/warrant_negctl.py -- cargo test -q -p lzw --test warrant_evidence

Windows (``BUILD_windows``; ``python``, not ``python3``)::

    set WARRANT_EVIDENCE_FAULT=flip-result-bit&& set WARRANT_EVIDENCE_FILTER=/exhaustive/round_trip&& python ../../../scripts/warrant_negctl.py -- cargo test -q -p lzw --test warrant_evidence

The package declares ``# needs-toolchain: python`` in its BUILD so CI installs
Python on Linux (Windows and macOS runners always have it).  The command after
``--`` must be a real executable (``cargo``, ``node``, ``go``, ``python``).
It is not run through a shell, so a ``.cmd`` shim such as ``npm`` is not
found on Windows: name the underlying program instead.

The pass rule
=============

The control passes only if **all five** hold.  Each closes a hole that a
text-only check left open:

1. **The command exits non-zero.**  A sabotaged suite that exits 0 told the
   caller it passed.  Only "non-zero" is checked, never a particular value:
   ``cargo test`` reports 101 for any failing test binary (whether it failed,
   bailed out, or crashed), ``go run`` reports 1, and the TF01 runner uses 1,
   2 and 70 for different things.  No portable single code exists, so the TAP
   below carries the real distinction.  A process killed by a signal is also
   non-zero (Python reports it as a negative code).  A command still
   running after ``WARRANT_NEGCTL_TIMEOUT_SECS`` (default 1200) is killed
   together with its whole process tree (its own session on Unix,
   ``taskkill /T`` on Windows) and fails the control with whatever it had
   printed.  Before this, a hang printed nothing at all (this script prints
   only once the command has finished) and cost the build tool's 90-minute
   per-command limit: a Windows CI hang of ``rust/lzw``, VOS-038b.
2. **The TAP plan line ``1..N`` is present, exactly once.**  The TF01 runner
   writes the plan *before* running any test and flushes it.  A crash
   part-way through (segfault, ``process::exit``, an OOM kill) therefore still
   leaves the plan behind, while a harness that dies before it starts, or that
   is not a TAP harness at all, leaves none.  Without this rule, an early
   ``not ok`` followed by a crash passed as "caught".
3. **At least one ``not ok`` test point that is not a TODO.**  This is the
   whole point of the control: the planted fault was detected by a test.  In
   TAP a ``not ok N # TODO`` is an *expected* failure and is not a failure, so
   it is not a catch (it still counts as a test point for rule 5).
4. **No ``Bail out!`` anywhere in the output, stdout or stderr.**  TAP's ``Bail out!`` means the
   harness gave up (a hung observed call, an invalid failure id).  The run
   then proves nothing about the rest of the suite even though an earlier
   test may have printed ``not ok``.  The match is deliberately unanchored,
   as it always was in the BUILD lines: a subject that prints text before
   the marker on the same line must not hide it.
5. **The test points are numbered exactly 1, 2, ..., N, in order.**  ``WARRANT_EVIDENCE_FILTER`` is
   applied when tests are *registered*, so a filtered run prints the filtered
   plan (verified against ``evidence_prelude.rs.txt``: ``reg`` returns before
   adding a non-matching test, and the plan is ``1..{order.len()}`` of what
   was added).  A run that printed fewer points than it planned was cut
   short; more than planned, a gap, a duplicate, an out-of-order number, or a
   stray ``ok 9`` that happens to balance a short run is a malformed stream.
   A bare count would accept some of those; the numbers must be the sequence.

On failure the script prints which rules failed, the command's exit status,
and the captured stdout and stderr (the tail is kept when output is huge), so
a red control is diagnosable from the log.  The Windows lines used to print
nothing.

The TAP grammar this accepts
============================

Only the subset the TF01 runner emits (TAP version 14), read line by line
with ``\\n`` or ``\\r\\n`` endings:

* plan: a line that is exactly ``1..N`` (N decimal), optional trailing
  whitespace.  Zero plans or more than one plan fails rule 2.
* test point: a line that *starts* with ``ok <number>`` or ``not ok <number>``
  (so ``ok 3 - name`` and ``not ok 3 # TODO`` both count as points; a
  ``# TODO`` directive, case-insensitive, makes a ``not ok`` a non-failure).  Indented lines
  are YAML diagnostic blocks (``  ---`` ... ``  ...``) and comments
  (``# ...``); they are never test points, so a diagnostic that happens to
  contain the words "not ok" cannot be miscounted.
* bail-out: the text ``Bail out!`` anywhere in stdout or stderr.

Output that is not UTF-8 is decoded with replacement characters: invalid
bytes can never raise, and cannot hide or forge a marker, because every
marker is ASCII.

Recipe for the VOS workstream
=============================

The ``vos-sched-*`` packages are VOS-owned, so this change does not touch
them.  To migrate a line, replace the shell tail and keep the environment:

    Before (BUILD)::

        WARRANT_EVIDENCE_FAULT=F WARRANT_EVIDENCE_FILTER=T cargo test -q -p P --features ghost --test warrant_evidence 2>/dev/null | awk '/^not ok /{n=1} /Bail out!/{b=1} END{exit !(n&&!b)}'

    After (BUILD)::

        WARRANT_EVIDENCE_FAULT=F WARRANT_EVIDENCE_FILTER=T python3 ../../../scripts/warrant_negctl.py -- cargo test -q -p P --features ghost --test warrant_evidence

    Before (BUILD_windows)::

        set WARRANT_EVIDENCE_FAULT=F&& set WARRANT_EVIDENCE_FILTER=T&& cargo test -q -p P --features ghost --test warrant_evidence >"%TEMP%\\P-negctl.txt" 2>NUL & findstr /B /C:"not ok " "%TEMP%\\P-negctl.txt" >NUL && (findstr /C:"Bail out!" "%TEMP%\\P-negctl.txt" >NUL && exit /b 1 || exit /b 0)

    After (BUILD_windows)::

        set WARRANT_EVIDENCE_FAULT=F&& set WARRANT_EVIDENCE_FILTER=T&& python ../../../scripts/warrant_negctl.py -- cargo test -q -p P --features ghost --test warrant_evidence

Then add ``# needs-toolchain: python`` to the BUILD file.  Nothing else
changes: ``--features ghost`` and every other cargo argument stay after the
``--``.  A package whose directory is not three levels under ``code/`` adjusts
the ``../../../scripts`` prefix.

Stdlib only; Python 3.9+.
"""

from __future__ import annotations

import argparse
import errno
import hashlib
import json
import math
import os
import posixpath
import re
import subprocess
import sys
import tempfile
import time
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from typing import Any, Protocol

# A plan is the whole line "1..N".  The TF01 runner always starts at 1.
_PLAN = re.compile(r"1\.\.(\d+)[ \t]*\Z")
# A test point starts at column 0.  The number is required so prose such as
# "ok so..." or "not ok" on its own is not counted.
_POINT = re.compile(r"(not ok|ok) (\d+)(.*)")
# A TODO directive: "# TODO" after the description, any case.
_TODO = re.compile(r"#\s*todo\b", re.IGNORECASE)
_TARGET_DIRECTIVE = re.compile(r"(?<!\S)#\s*(TODO|SKIP)\b", re.IGNORECASE)
_EXPECTED_ID = re.compile(
    r"warrant/([A-Za-z0-9_-]+)/(?P<tier>exhaustive|example)/"
    r"([A-Za-z0-9_-]+)\Z"
)
_EXPECTED_ID_MAX_BYTES = 255

# VOS-D174 exact-generated controls have a deliberately small, known TAP
# surface.  Keep these limits local to the opt-in mode; the legacy checker has
# its own compatibility contract and no arbitrary suite-size cap.
_EXACT_STREAM_MAX_BYTES = 64 * 1024 * 1024
_EXACT_LINE_MAX_BYTES = 1024 * 1024
_EXACT_LINE_MAX_COUNT = 65_536
_EXACT_POINT_MAX = 73
_EXACT_DECIMAL_MAX_BYTES = 3

_BAIL = "Bail out!"

# On failure print at most this many characters of each stream: the head
# (the TAP header and plan) and the tail (the crash message) are the useful
# parts, and a runaway child must not flood the build log.
_SHOW_LIMIT = 64 * 1024


def _lines(text: str) -> list[str]:
    """Split on ``\\n`` and drop one ``\\r`` before it (CRLF is Windows text)."""
    return [line.removesuffix("\r") for line in text.split("\n")]


def _valid_expected_id(value: str) -> bool:
    """The bounded positive-claim/example ID accepted by VOS-D165."""
    try:
        size = len(value.encode("ascii"))
    except UnicodeEncodeError:
        return False
    return 0 < size <= _EXPECTED_ID_MAX_BYTES and _EXPECTED_ID.fullmatch(value) is not None


def _point_description_and_directive(point: re.Match[str]) -> tuple[str, str | None]:
    """Separate a TAP description from an optional trailing TODO/SKIP directive."""
    tail = point.group(3).strip()
    tail = tail.removeprefix("- ")
    directive = _TARGET_DIRECTIVE.search(tail)
    if directive is None:
        return tail, None
    return tail[: directive.start()].rstrip(), directive.group(1).upper()


def _decimal_token_equals(token: str, value: int) -> bool:
    r"""Compare a ``\d+`` token to an observed count/position without wide int parsing."""
    expected = str(value)
    first_nonzero = 0
    while first_nonzero < len(token) and int(token[first_nonzero]) == 0:
        first_nonzero += 1
    if first_nonzero == len(token):
        return value == 0
    significant = len(token) - first_nonzero
    if significant != len(expected):
        return False
    return all(
        int(token[first_nonzero + index]) == ord(digit) - ord("0")
        for index, digit in enumerate(expected)
    )


def _decimal_token_for_message(token: str) -> str:
    """Render a numeric token without echoing a giant attacker-controlled spelling."""
    if len(token) > 64:
        return f"<{len(token)}-digit decimal>"
    canonical = "".join(str(int(digit)) for digit in token).lstrip("0")
    return canonical or "0"


def judge(
    returncode: int,
    stdout: str,
    stderr: str = "",
    expected_failure_id: str | None = None,
) -> list[str]:
    """Apply generic TAP rules; optionally require one exact D165 target."""
    problems: list[str] = []
    if expected_failure_id is not None and not _valid_expected_id(expected_failure_id):
        problems.append(
            "invalid expected failure ID (expected warrant/<module>/<tier>/<name>, "
            "1 to 255 ASCII bytes)"
        )
    if returncode == 0:
        problems.append(
            "the command did not exit non-zero (exit status: 0); a sabotaged "
            "suite must fail"
        )

    lines = _lines(stdout)
    plans = [m for m in (_PLAN.match(line) for line in lines) if m]
    points = [m for m in (_POINT.match(line) for line in lines) if m]
    caught = sum(
        1 for m in points if m.group(1) == "not ok" and not _TODO.search(m.group(3))
    )

    if len(plans) != 1:
        problems.append(
            f"expected exactly one TAP plan line '1..N', found {len(plans)} "
            "(a crash before or without a plan is not a detection)"
        )
    if caught == 0:
        problems.append(
            "no 'not ok' test point (other than TODO): the injected fault was not detected"
        )
    if expected_failure_id is not None and _valid_expected_id(expected_failure_id):
        matches = [
            (point, *_point_description_and_directive(point))
            for point in points
            if _point_description_and_directive(point)[0] == expected_failure_id
        ]
        if len(matches) != 1:
            problems.append(
                f"expected exactly one TAP point with description {expected_failure_id!r}, "
                f"found {len(matches)}"
            )
        else:
            point, _description, directive = matches[0]
            if point.group(1) != "not ok" or directive in {"TODO", "SKIP"}:
                reason = f" with {directive}" if directive else ""
                problems.append(
                    f"expected TAP point {expected_failure_id!r} to be a non-TODO/non-SKIP "
                    f"'not ok' failure; got {point.group(1)}{reason}"
                )
    if _BAIL in stdout or _BAIL in stderr:
        problems.append(
            "output contains 'Bail out!': the harness gave up, so the run proves nothing"
        )
    if len(plans) == 1:
        plan_token = plans[0].group(1)
        plan_matches_count = _decimal_token_equals(plan_token, len(points))
        positions_match = plan_matches_count and all(
            _decimal_token_equals(point.group(2), position)
            for position, point in enumerate(points, start=1)
        )
        if not positions_match:
            plan_display = _decimal_token_for_message(plan_token)
            point_displays = [
                _decimal_token_for_message(point.group(2)) for point in points[:20]
            ]
            problems.append(
                f"plan says {plan_display} test points numbered 1..{plan_display} in order, "
                f"but the run reported [{', '.join(point_displays)}]"
                f"{'...' if len(points) > 20 else ''} (cut short or malformed)"
            )
    return problems


def _bounded_lines(data: bytes) -> tuple[list[bytes] | None, str | None]:
    """Validate exact-mode byte/line bounds before constructing its line list."""
    if len(data) > _EXACT_STREAM_MAX_BYTES:
        return None, "captured TAP stream exceeds 64 MiB"
    lines: list[bytes] = []
    start = 0
    for end in range(len(data)):
        if data[end] != 0x0A:
            continue
        line_end = end - 1 if end > start and data[end - 1] == 0x0D else end
        if line_end - start > _EXACT_LINE_MAX_BYTES:
            return None, "TAP line exceeds 1 MiB"
        lines.append(data[start:line_end])
        if len(lines) > _EXACT_LINE_MAX_COUNT:
            return None, "TAP stream exceeds 65,536 lines"
        start = end + 1
    line_end = len(data) - 1 if len(data) > start and data[-1] == 0x0D else len(data)
    if line_end - start > _EXACT_LINE_MAX_BYTES:
        return None, "TAP line exceeds 1 MiB"
    if start < len(data):
        lines.append(data[start:line_end])
    if len(lines) > _EXACT_LINE_MAX_COUNT:
        return None, "TAP stream exceeds 65,536 lines"
    return lines, None


def _check_stream_line_bounds(data: bytes) -> str | None:
    """Bound a captured diagnostic stream without retaining split lines."""
    if len(data) > _EXACT_STREAM_MAX_BYTES:
        return "captured stream exceeds 64 MiB"
    line_count = 0
    start = 0
    for end in range(len(data)):
        if data[end] != 0x0A:
            continue
        line_end = end - 1 if end > start and data[end - 1] == 0x0D else end
        if line_end - start > _EXACT_LINE_MAX_BYTES:
            return "TAP line exceeds 1 MiB"
        line_count += 1
        if line_count > _EXACT_LINE_MAX_COUNT:
            return "TAP stream exceeds 65,536 lines"
        start = end + 1
    line_end = len(data) - 1 if len(data) > start and data[-1] == 0x0D else len(data)
    if line_end - start > _EXACT_LINE_MAX_BYTES:
        return "TAP line exceeds 1 MiB"
    if start < len(data):
        line_count += 1
    if line_count > _EXACT_LINE_MAX_COUNT:
        return "TAP stream exceeds 65,536 lines"
    return None


_EXACT_PLAN = re.compile(rb"1\.\.([0-9]+)[ \t]*\Z")
_EXACT_POINT = re.compile(rb"(not ok|ok) ([0-9]+)(.*)")
_EXACT_DIRECTIVE = re.compile(rb"#\s*(TODO|SKIP)\b", re.IGNORECASE)


def _exact_number(token: bytes, *, allow_zero: bool = False) -> int | None:
    if (
        not token
        or len(token) > _EXACT_DECIMAL_MAX_BYTES
        or any(byte < ord("0") or byte > ord("9") for byte in token)
        or (len(token) > 1 and token[0] == ord("0"))
    ):
        return None
    value = int(token)
    if value > _EXACT_POINT_MAX or (value == 0 and not allow_zero):
        return None
    return value


def judge_exact_generated(
    returncode: int,
    stdout: bytes,
    stderr: bytes,
    expected_failure_id: str,
) -> list[str]:
    """Strict TF01 judge for D174's generated direct-executable controls."""
    problems: list[str] = []
    if not _valid_expected_id(expected_failure_id):
        return ["invalid exact-generated expected failure ID"]
    if returncode != 1:
        problems.append(f"expected normal TF01 failed-suite exit status 1, got {returncode}")
    if _BAIL.encode("ascii") in stdout or _BAIL.encode("ascii") in stderr:
        problems.append("output contains 'Bail out!': the harness gave up")
    stderr_bounds = _check_stream_line_bounds(stderr)
    if stderr_bounds is not None:
        problems.append(f"stderr: {stderr_bounds}")
    lines, line_error = _bounded_lines(stdout)
    if line_error is not None:
        problems.append(line_error)
        lines = None
    if lines is None:
        return problems
    plans: list[int] = []
    points: list[tuple[bytes, int, bytes]] = []
    for line in lines:
        plan = _EXACT_PLAN.fullmatch(line)
        if plan:
            number = _exact_number(plan.group(1), allow_zero=True)
            if number is None:
                problems.append("TAP plan has a non-canonical or oversized point count")
            else:
                plans.append(number)
            continue
        if line.startswith(b"1.."):
            problems.append("TAP contains a malformed or non-ASCII plan line")
            continue
        point = _EXACT_POINT.match(line)
        if point is None:
            if line.startswith((b"ok ", b"not ok ")):
                problems.append("TAP contains a malformed or non-ASCII point line")
            continue
        tail = point.group(3)
        if tail and tail[0] not in (0x20, 0x09):
            problems.append("TAP point has a malformed numeric token or missing separator")
            continue
        number = _exact_number(point.group(2))
        if number is None:
            problems.append("TAP point has a non-canonical or oversized number")
            continue
        if len(points) == _EXACT_POINT_MAX:
            problems.append("TAP has more than 73 points")
            continue
        points.append((point.group(1), number, point.group(3)))

    if len(plans) != 1:
        problems.append(f"expected exactly one TAP plan, found {len(plans)}")
    if len(plans) == 1 and plans[0] != len(points):
        problems.append(f"plan says {plans[0]} points but TAP reported {len(points)}")
    if any(number != index for index, (_kind, number, _tail) in enumerate(points, 1)):
        problems.append("TAP points are not the complete in-order sequence 1..N")
    if any(_EXACT_DIRECTIVE.search(tail) for _kind, _number, tail in points):
        problems.append("TAP contains a TODO or SKIP directive")

    try:
        expected = expected_failure_id.encode("ascii")
    except UnicodeEncodeError:
        expected = b"\x00"
    target: list[tuple[bytes, bytes | None]] = []
    for kind, _number, raw_tail in points:
        tail = raw_tail.strip()
        if tail.startswith(b"- "):
            tail = tail[2:].lstrip()
        directive = _EXACT_DIRECTIVE.search(tail)
        description = tail[: directive.start()].rstrip() if directive else tail
        if description == expected:
            target.append((kind, directive.group(1).upper() if directive else None))
    if len(target) != 1:
        problems.append(f"expected exactly one point named {expected_failure_id!r}, found {len(target)}")
    elif target[0][0] != b"not ok" or target[0][1] is not None:
        problems.append("the exact registered target must be a non-TODO/non-SKIP 'not ok' point")
    return problems


def _clip(text: str) -> str:
    """Keep the head and the tail of a very long stream."""
    if len(text) <= _SHOW_LIMIT:
        return text
    half = _SHOW_LIMIT // 2
    omitted = len(text) - 2 * half
    return f"{text[:half]}\n[... {omitted} characters omitted ...]\n{text[-half:]}"


# How long the sabotage command may run before it is killed.  An honest run
# is seconds (the test binary is already built by the lines before it), and
# even a cold compile on a loaded Windows runner is minutes; the build tool's
# own per-command limit is 90 minutes, which is how a hang that printed
# nothing (this script prints only when it has finished) cost a whole CI job
# and left no diagnosis.  Override with WARRANT_NEGCTL_TIMEOUT_SECS.
DEFAULT_TIMEOUT_SECS = 20 * 60
# The most a WARRANT_NEGCTL_TIMEOUT_SECS may ask for (24 h).
MAX_TIMEOUT_SECS = 86_400


def timeout_secs(var: str | None) -> float:
    """The bound in force: ``var`` if it is a positive finite number, else the default."""
    try:
        value = float((var or "").strip())
    except ValueError:
        return float(DEFAULT_TIMEOUT_SECS)
    if not 0 < value < float("inf"):
        return float(DEFAULT_TIMEOUT_SECS)
    # A finite but absurd value (1e300) would overflow the wait below.
    return min(value, float(MAX_TIMEOUT_SECS))


def _kill_tree(proc: subprocess.Popen) -> None:
    """Kill ``proc`` and every process it started, so no grandchild holds the pipes."""
    if os.name == "nt":
        # taskkill /T walks the child tree; its own failure (already gone) is fine.
        try:
            subprocess.run(
                ["taskkill", "/F", "/T", "/PID", str(proc.pid)],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
                timeout=30,
            )
        except (OSError, subprocess.TimeoutExpired):
            pass
    else:
        import signal

        try:
            os.killpg(proc.pid, signal.SIGKILL)  # the child leads its own session
        except OSError:
            pass
    try:
        proc.kill()
    except OSError:
        pass


def _install_term_handler():
    """Turn SIGTERM into SystemExit so ``run_command`` can kill the tree first."""
    if os.name == "nt":
        return None
    import signal
    import threading

    if threading.current_thread() is not threading.main_thread():
        return None

    def handler(signum, frame):
        raise SystemExit(128 + signum)

    return signal.signal(signal.SIGTERM, handler)


def _restore_term_handler(previous) -> None:
    if previous is None:
        return
    import signal

    signal.signal(signal.SIGTERM, previous)


# The bounded capture API is a contract at the reusable helper boundary.  The
# concrete host adapter is injected by the consumer; this module never chooses a
# native backend, reads ambient environment, or launches a process for it.
_MAX_CAPTURE_BYTES = 64 * 1024 * 1024
_MAX_CAPTURE_TIMEOUT_SECS = 24 * 60 * 60
_RESOURCE_ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,254}\Z")


class CaptureRole(str, Enum):
    """Closed roles the CRC handoff consumer may bind to exact commands."""

    ORACLE_VERIFY_V2 = "oracle_verify_v2"
    RUST_MANIFEST_BUILD = "rust_manifest_build"
    RUST_MANIFEST_SUBJECT = "rust_manifest_subject"
    RUST_CRC_ROWS_BUILD = "rust_crc_rows_build"
    RUST_CRC_ROWS_SUBJECT = "rust_crc_rows_subject"
    HOST_SNAPSHOT_BRIDGE_BUILD = "host_snapshot_bridge_build"
    HOST_SNAPSHOT_BRIDGE = "host_snapshot_bridge"


class ChildTermination(str, Enum):
    """Provider-neutral way the child ended; no OS status encoding is implied."""

    EXITED = "exited"
    SIGNALED = "signaled"
    TERMINATED = "terminated"


@dataclass(frozen=True)
class CaptureRequest:
    """An application-bound role and its exact command/output authority.

    The application boundary constructs this value from its closed role table.
    It supplies argv, cwd, and the full allowlisted environment explicitly; no
    value is filled from ``os.environ``.  Resource IDs are opaque IDs for the
    raw stdout/stderr artifacts, not paths which this helper opens.
    """

    role: CaptureRole
    argv: tuple[str, ...]
    cwd: str
    env: tuple[tuple[str, str], ...]
    stdout_resource_id: str
    stderr_resource_id: str
    max_stdout_bytes: int
    max_stderr_bytes: int
    max_total_bytes: int
    timeout_seconds: float

    def __post_init__(self) -> None:
        if not isinstance(self.role, CaptureRole):
            raise TypeError("capture role must be a closed CaptureRole value")
        if not isinstance(self.argv, tuple) or not self.argv or any(
            not isinstance(arg, str) or not arg or "\0" in arg for arg in self.argv
        ):
            raise ValueError("argv must be a non-empty tuple of NUL-free strings")
        if not isinstance(self.cwd, str) or not os.path.isabs(self.cwd) or "\0" in self.cwd:
            raise ValueError("cwd must be an explicit absolute path")
        if not isinstance(self.env, tuple):
            raise TypeError("env must be an explicit tuple of key/value pairs")
        keys: list[str] = []
        for pair in self.env:
            if (
                not isinstance(pair, tuple)
                or len(pair) != 2
                or not isinstance(pair[0], str)
                or not isinstance(pair[1], str)
                or not pair[0]
                or "=" in pair[0]
                or "\0" in pair[0]
                or "\0" in pair[1]
            ):
                raise ValueError("env entries must be NUL-free string pairs with valid keys")
            keys.append(pair[0].casefold())
        if len(set(keys)) != len(keys) or keys != sorted(keys):
            raise ValueError("env keys must be unique and sorted case-insensitively")
        for resource_id in (self.stdout_resource_id, self.stderr_resource_id):
            if (
                not isinstance(resource_id, str)
                or _RESOURCE_ID.fullmatch(resource_id) is None
            ):
                raise ValueError("stream resource IDs must be exact safe identifiers")
        if self.stdout_resource_id == self.stderr_resource_id:
            raise ValueError("stdout and stderr require distinct resource IDs")
        for name, value in (
            ("max_stdout_bytes", self.max_stdout_bytes),
            ("max_stderr_bytes", self.max_stderr_bytes),
            ("max_total_bytes", self.max_total_bytes),
        ):
            if (
                not isinstance(value, int)
                or isinstance(value, bool)
                or value < 1
                or value > _MAX_CAPTURE_BYTES
            ):
                raise ValueError(f"{name} must be between 1 and {_MAX_CAPTURE_BYTES}")
        if self.max_total_bytes > self.max_stdout_bytes + self.max_stderr_bytes:
            raise ValueError("aggregate cap cannot exceed the sum of the stream caps")
        if (
            not isinstance(self.timeout_seconds, (int, float))
            or isinstance(self.timeout_seconds, bool)
            or not 0 < self.timeout_seconds <= _MAX_CAPTURE_TIMEOUT_SECS
            or not math.isfinite(self.timeout_seconds)
        ):
            raise ValueError("timeout_seconds must be finite and bounded")


@dataclass(frozen=True)
class CaptureAttempt:
    """Raw result returned by an injected capture capability.

    These fields are an observation record, not an authority boolean.  The
    adapter must drain stdout/stderr concurrently and enforce each stream cap
    and the aggregate cap while the child runs.  On any overflow it stops the
    owned process, reaps it, and returns partial bytes with incomplete flags.
    """

    role: CaptureRole
    argv: tuple[str, ...]
    cwd: str
    env: tuple[tuple[str, str], ...]
    stdout_resource_id: str
    stderr_resource_id: str
    stdout: bytes
    stderr: bytes
    termination: ChildTermination | None
    exit_code: int | None
    signal_name: str | None
    platform_status: str | None
    launch_error: str | None
    timed_out: bool
    stdout_complete: bool
    stderr_complete: bool
    aggregate_complete: bool
    child_reaped: bool
    cleanup_error: str | None
    limit_breach: str | None


_CAPTURE_READ_MAX_BYTES = 64 * 1024
_CAPTURE_RETRY_ERRNOS = frozenset(
    (errno.EINTR, errno.EAGAIN, errno.EWOULDBLOCK)
)
_NO_READ_OUTCOME = object()


@dataclass
class _CaptureReadStreamState:
    """Mutable private state for one parent-owned byte stream."""

    observed: int
    prefix: bytearray
    digest: Any
    eof: bool = False
    error_number: int | None = None
    limit_breached: bool = False


@dataclass(frozen=True)
class _CaptureReadStreamSnapshot:
    """Immutable observation of one stream; it says nothing about persistence."""

    observed_bytes: int
    captured_prefix: bytes
    prefix_sha256: str
    eof: bool
    error_number: int | None
    limit_breached: bool


@dataclass(frozen=True)
class _CaptureReadSnapshot:
    """Immutable bounded state snapshot for pure per-read accounting."""

    stdout: _CaptureReadStreamSnapshot
    stderr: _CaptureReadStreamSnapshot
    observed_total_bytes: int
    captured_total_bytes: int
    aggregate_limit_breached: bool
    primary_failure: str | None
    secondary_failures: frozenset[str]


class _CaptureReadAccounting:
    """Account for bytes returned by reads owned by the capability parent.

    This value performs no I/O and grants no process or storage authority. It
    keeps observed-byte limits separate from retained-prefix space so a caller
    can keep draining a sibling stream after a limit is crossed without losing
    the fact that discarded bytes were observed.
    """

    def __init__(
        self, max_stdout_bytes: int, max_stderr_bytes: int, max_total_bytes: int
    ) -> None:
        for name, value in (
            ("max_stdout_bytes", max_stdout_bytes),
            ("max_stderr_bytes", max_stderr_bytes),
            ("max_total_bytes", max_total_bytes),
        ):
            if type(value) is not int:
                raise TypeError(f"{name} must be a positive exact int")
            if not 1 <= value <= _MAX_CAPTURE_BYTES:
                raise ValueError(f"{name} must be between 1 and {_MAX_CAPTURE_BYTES}")
        if max_total_bytes > max_stdout_bytes + max_stderr_bytes:
            raise ValueError("aggregate cap cannot exceed the sum of stream caps")

        self._caps = {"stdout": max_stdout_bytes, "stderr": max_stderr_bytes}
        self._max_total_bytes = max_total_bytes
        self._streams = {
            name: _CaptureReadStreamState(0, bytearray(), hashlib.sha256())
            for name in ("stdout", "stderr")
        }
        self._observed_total = 0
        self._captured_total = 0
        self._aggregate_limit_breached = False
        self._primary_failure: str | None = None
        self._secondary_failures: set[str] = set()

    def max_request_size(self, stream: str) -> int:
        """Return the current positive request ceiling, including one-byte probe."""
        state = self._stream(stream)
        if state.eof or state.error_number is not None:
            raise ValueError("cannot request another read after stream termination")
        return min(
            _CAPTURE_READ_MAX_BYTES,
            max(0, self._caps[stream] - state.observed) + 1,
            max(0, self._max_total_bytes - self._observed_total) + 1,
        )

    def record_read(
        self,
        stream: str,
        requested_size: int,
        *,
        data: object = _NO_READ_OUTCOME,
        error_number: object = _NO_READ_OUTCOME,
    ) -> str:
        """Record one parent read result; reject malformed events without mutation.

        Return ``data``, ``eof``, ``retry``, or ``error`` for the validated
        outcome. The caller owns actual reads and must request no more than
        ``max_request_size(stream)`` bytes.
        """
        state = self._stream(stream)
        if state.eof or state.error_number is not None:
            raise ValueError("read event follows a terminal stream event")
        if type(requested_size) is not int:
            raise TypeError("requested_size must be a positive exact int")
        if requested_size <= 0:
            raise ValueError("requested_size must be positive")
        maximum = self.max_request_size(stream)
        if requested_size > maximum:
            raise ValueError("requested_size exceeds the bounded read allowance")

        has_data = data is not _NO_READ_OUTCOME
        has_error = error_number is not _NO_READ_OUTCOME
        if has_data == has_error:
            raise ValueError("read event must contain exactly one outcome")
        if has_data:
            if type(data) is not bytes:
                raise TypeError("read data must be exact bytes")
            if len(data) > requested_size:
                raise ValueError("read data exceeds requested_size")
            if not data:
                state.eof = True
                return "eof"
            self._record_data(stream, state, data)
            return "data"

        if type(error_number) is not int:
            raise TypeError("error_number must be a positive exact int")
        if error_number <= 0:
            raise ValueError("error_number must be positive")
        if error_number in _CAPTURE_RETRY_ERRNOS:
            return "retry"
        state.error_number = error_number
        self._record_failure(f"{stream}_read_error")
        return "error"

    def snapshot(self) -> _CaptureReadSnapshot:
        """Copy bounded prefixes and hash states into an immutable value."""
        streams = {}
        for name, state in self._streams.items():
            streams[name] = _CaptureReadStreamSnapshot(
                observed_bytes=state.observed,
                captured_prefix=bytes(state.prefix),
                prefix_sha256=state.digest.copy().hexdigest(),
                eof=state.eof,
                error_number=state.error_number,
                limit_breached=state.limit_breached,
            )
        return _CaptureReadSnapshot(
            stdout=streams["stdout"],
            stderr=streams["stderr"],
            observed_total_bytes=self._observed_total,
            captured_total_bytes=self._captured_total,
            aggregate_limit_breached=self._aggregate_limit_breached,
            primary_failure=self._primary_failure,
            secondary_failures=frozenset(self._secondary_failures),
        )

    def _stream(self, stream: str) -> _CaptureReadStreamState:
        if type(stream) is not str or stream not in self._streams:
            raise ValueError("stream must be exactly stdout or stderr")
        return self._streams[stream]

    def _record_data(
        self, name: str, state: _CaptureReadStreamState, data: bytes
    ) -> None:
        state.observed += len(data)
        self._observed_total += len(data)
        stream_breach = state.observed > self._caps[name]
        aggregate_breach = self._observed_total > self._max_total_bytes
        if stream_breach:
            state.limit_breached = True
        if aggregate_breach:
            self._aggregate_limit_breached = True

        retained = min(
            len(data),
            max(0, self._caps[name] - len(state.prefix)),
            max(0, self._max_total_bytes - self._captured_total),
        )
        if retained:
            prefix = data[:retained]
            state.prefix.extend(prefix)
            state.digest.update(prefix)
            self._captured_total += retained

        # A same-read tie is arbitrated in favor of the stream-specific fact.
        if stream_breach and aggregate_breach:
            self._record_failure(f"{name}_limit", "aggregate_limit")
        elif stream_breach:
            self._record_failure(f"{name}_limit")
        elif aggregate_breach:
            self._record_failure("aggregate_limit")

    def _record_failure(self, primary: str, secondary: str | None = None) -> None:
        facts = (primary,) if secondary is None else (primary, secondary)
        if self._primary_failure is None:
            self._primary_failure = facts[0]
            self._secondary_failures.update(facts[1:])
        else:
            self._secondary_failures.update(facts)
            self._secondary_failures.discard(self._primary_failure)


class CaptureDenied(Exception):
    """The injected role-bound capability denied a request before launch."""


@dataclass(frozen=True)
class _CaptureGrant:
    """Consumer-owned authority for the section-7 pure preflight boundary.

    This is not a provider, serialized grant, or permission to launch. Digest
    fields bind opaque authority values; validation does not read those files.
    No practical quota is inferred beyond the section-7 value contract.
    """

    request: CaptureRequest
    executable_sha256: str
    source_sha256: str
    tool_sha256: str
    input_sha256: str
    profile_sha256: str
    delegated_root_sha256: str
    ownership_policy: str
    reap_policy: str
    output_directory: str
    output_count: int
    max_output_file_bytes: int
    max_output_total_bytes: int
    cleanup_grace_seconds: int | float


class _GrantDenied(CaptureDenied):
    """A malformed value or authority drift at one stable field label."""

    def __init__(self, field: str) -> None:
        self.field = field
        super().__init__(field)


_CAPTURE_GRANT_REQUEST_FIELDS = (
    "role",
    "argv",
    "cwd",
    "env",
    "stdout_resource_id",
    "stderr_resource_id",
    "max_stdout_bytes",
    "max_stderr_bytes",
    "max_total_bytes",
    "timeout_seconds",
)
_CAPTURE_GRANT_FIELDS = (
    "request",
    "executable_sha256",
    "source_sha256",
    "tool_sha256",
    "input_sha256",
    "profile_sha256",
    "delegated_root_sha256",
    "ownership_policy",
    "reap_policy",
    "output_directory",
    "output_count",
    "max_output_file_bytes",
    "max_output_total_bytes",
    "cleanup_grace_seconds",
)


def _grant_attribute(owner: object, name: str, field: str) -> Any:
    # Missing attrs are possible only in defensive malformed own-instance
    # states. They are not normal constructor behavior.
    try:
        return getattr(owner, name)
    except AttributeError:
        raise _GrantDenied(field) from None


def _grant_text(value: object, field: str, *, empty: bool = False) -> str:
    if type(value) is not str or (not empty and not value) or "\0" in value:
        raise _GrantDenied(field)
    try:
        value.encode("utf-8", errors="strict")
    except UnicodeEncodeError:
        raise _GrantDenied(field) from None
    return value


def _grant_path(value: object, field: str) -> str:
    text = _grant_text(value, field)
    # POSIX lexical normalization only: no resolution, existence, or
    # filesystem containment assertion, and no host-dependent cwd lookup.
    if (
        not text.startswith("/")
        or text.startswith("//")
        or posixpath.normpath(text) != text
    ):
        raise _GrantDenied(field)
    return text


def _grant_request(request: object, label: str) -> dict[str, Any]:
    if type(request) is not CaptureRequest:
        raise _GrantDenied(label)
    values: dict[str, Any] = {}

    # The order is normative. Read and validate one request field completely
    # before checking whether the next one exists; do not sweep attrs first.
    role = _grant_attribute(request, "role", f"{label}.role")
    if role is not CaptureRole.ORACLE_VERIFY_V2:
        raise _GrantDenied(f"{label}.role")
    values["role"] = role

    argv = _grant_attribute(request, "argv", f"{label}.argv")
    if type(argv) is not tuple or not argv:
        raise _GrantDenied(f"{label}.argv")
    for index, arg in enumerate(argv):
        _grant_text(arg, f"{label}.argv[{index}]")
        if index == 0:
            _grant_path(arg, f"{label}.argv[0]")
    values["argv"] = argv

    cwd = _grant_attribute(request, "cwd", f"{label}.cwd")
    values["cwd"] = _grant_path(cwd, f"{label}.cwd")

    env = _grant_attribute(request, "env", f"{label}.env")
    if type(env) is not tuple:
        raise _GrantDenied(f"{label}.env")
    previous: str | None = None
    for index, pair in enumerate(env):
        item = f"{label}.env[{index}]"
        if type(pair) is not tuple or len(pair) != 2:
            raise _GrantDenied(item)
        key = _grant_text(pair[0], f"{item}.key")
        if "=" in key:
            raise _GrantDenied(f"{item}.key")
        _grant_text(pair[1], f"{item}.value", empty=True)
        folded = key.casefold()
        if previous is not None and folded <= previous:
            raise _GrantDenied(f"{item}.key")
        previous = folded
    values["env"] = env

    for name in ("stdout_resource_id", "stderr_resource_id"):
        field = f"{label}.{name}"
        identifier = _grant_text(_grant_attribute(request, name, field), field)
        if _RESOURCE_ID.fullmatch(identifier) is None:
            raise _GrantDenied(field)
        if name == "stderr_resource_id" and identifier == values["stdout_resource_id"]:
            raise _GrantDenied(f"{label}.resource_ids")
        values[name] = identifier

    for name in ("max_stdout_bytes", "max_stderr_bytes", "max_total_bytes"):
        field = f"{label}.{name}"
        cap = _grant_attribute(request, name, field)
        if type(cap) is not int or not 1 <= cap <= _MAX_CAPTURE_BYTES:
            raise _GrantDenied(field)
        if name == "max_total_bytes" and cap > (
            values["max_stdout_bytes"] + values["max_stderr_bytes"]
        ):
            raise _GrantDenied(field)
        values[name] = cap

    field = f"{label}.timeout_seconds"
    timeout = _grant_attribute(request, "timeout_seconds", field)
    # Bounds on an exact numeric value exclude NaN and both infinities.
    # Do not coerce a huge integer to float even on a denial path.
    if type(timeout) not in (int, float) or not 0 < timeout <= 86_400:
        raise _GrantDenied(field)
    values["timeout_seconds"] = timeout
    return values


def _grant_value(
    grant: object, label: str
) -> tuple[dict[str, Any], dict[str, Any]]:
    if type(grant) is not _CaptureGrant:
        raise _GrantDenied(label)

    # All outer presence checks precede request type and every value check.
    values = {
        name: _grant_attribute(grant, name, f"{label}.{name}")
        for name in _CAPTURE_GRANT_FIELDS
    }
    request_values = _grant_request(values["request"], f"{label}.request")

    for name in _CAPTURE_GRANT_FIELDS[1:7]:
        field = f"{label}.{name}"
        digest = _grant_text(values[name], field)
        if len(digest) != 64 or any(
            char not in "0123456789abcdef" for char in digest
        ):
            raise _GrantDenied(field)

    for name, wanted in (
        ("ownership_policy", "guardian-owned-child"),
        ("reap_policy", "root-and-adopted-reap"),
    ):
        field = f"{label}.{name}"
        if _grant_text(values[name], field) != wanted:
            raise _GrantDenied(field)

    _grant_path(values["output_directory"], f"{label}.output_directory")
    for name in ("output_count", "max_output_file_bytes", "max_output_total_bytes"):
        if type(values[name]) is not int or values[name] <= 0:
            raise _GrantDenied(f"{label}.{name}")
        if name == "max_output_total_bytes" and values[name] > (
            values["output_count"] * values["max_output_file_bytes"]
        ):
            raise _GrantDenied(f"{label}.{name}")

    grace = values["cleanup_grace_seconds"]
    # Unlike timeout, cleanup and output quotas have no global section-7
    # maximum. Exact positive integers of arbitrary size remain integers.
    if type(grace) is int:
        valid_grace = grace > 0
    elif type(grace) is float:
        valid_grace = math.isfinite(grace) and grace > 0
    else:
        valid_grace = False
    if not valid_grace:
        raise _GrantDenied(f"{label}.cleanup_grace_seconds")
    return values, request_values


def _grant_compare(expected: object, candidate: object, field: str) -> None:
    # This exact-type disjunct is the planned source-sensitive numeric
    # discriminator: equal-valued int 5 and float 5.0 are different authority.
    if type(expected) is not type(candidate) or expected != candidate:
        raise _GrantDenied(field)


def _preflight_capture_grant(
    expected: _CaptureGrant, candidate: _CaptureGrant
) -> _CaptureGrant:
    """Validate both stable grants, compare, and copy trusted authority.

    Validation of the whole expected input precedes candidate validation.
    Neither valid drift nor an identity fast path may bypass that boundary.
    Pure preflight proves no digest freshness, host containment, or provider
    safety. It changes no public constructor or launch behavior.
    """
    expected_values, expected_request = _grant_value(expected, "expected")
    candidate_values, candidate_request = _grant_value(candidate, "candidate")

    for name in _CAPTURE_GRANT_REQUEST_FIELDS:
        _grant_compare(
            expected_request[name], candidate_request[name], f"request.{name}"
        )
    for name in _CAPTURE_GRANT_FIELDS[1:]:
        _grant_compare(expected_values[name], candidate_values[name], name)

    # Build both layers from validated expected data. Sharing immutable
    # strings/tuples is allowed; reusing either input object is not.
    request = CaptureRequest(**expected_request)
    return _CaptureGrant(
        request=request,
        **{name: expected_values[name] for name in _CAPTURE_GRANT_FIELDS[1:]},
    )


class ByteCaptureCapability(Protocol):
    """Consumer-supplied capability; implementations own all host operations.

    A concrete application-bound adapter must map each closed role to its exact
    argv, cwd, and allowlisted env, reject any changed request before launch,
    and must not merge ``os.environ``.  It owns process creation, concurrent
    bounded stream draining, timeout/termination/reap, and cleanup.
    """

    def capture(self, request: CaptureRequest) -> CaptureAttempt:
        ...


class CaptureRefused(RuntimeError):
    """Fail-closed result; retain ``attempt`` for the caller's failure artifact."""

    def __init__(
        self, request: CaptureRequest, reason: str, attempt: CaptureAttempt | None = None
    ) -> None:
        super().__init__(reason)
        self.request = request
        self.reason = reason
        self.attempt = attempt


def capture_command_bytes(
    request: CaptureRequest, *, capability: ByteCaptureCapability
) -> CaptureAttempt:
    """Capture one explicitly granted role, refusing any incomplete custody record.

    No default capability exists.  A refusal includes the partial attempt when
    one exists so the application boundary can persist a durable failure
    artifact.  A successful return means only that the injected provider
    reported a complete, bounded byte capture; it does not prove the provider
    is native, confined, or independent.
    """
    if not isinstance(request, CaptureRequest):
        raise TypeError("request must be a CaptureRequest")
    if capability is None:
        raise CaptureRefused(request, "missing injected byte-capture capability")
    try:
        attempt = capability.capture(request)
    except CaptureDenied as error:
        raise CaptureRefused(request, f"capability denied before launch: {error}") from error
    except Exception as error:
        raise CaptureRefused(
            request, f"capture capability failed without a complete receipt: {type(error).__name__}"
        ) from error
    if not isinstance(attempt, CaptureAttempt):
        raise CaptureRefused(request, "capability returned no typed CaptureAttempt")

    problems: list[str] = []
    if (
        not isinstance(attempt.role, CaptureRole)
        or attempt.role != request.role
        or attempt.argv != request.argv
        or attempt.cwd != request.cwd
        or attempt.env != request.env
        or attempt.stdout_resource_id != request.stdout_resource_id
        or attempt.stderr_resource_id != request.stderr_resource_id
    ):
        problems.append("returned role/argv/cwd/env/resource IDs differ from the request")
    if type(attempt.stdout) is not bytes or type(attempt.stderr) is not bytes:
        problems.append("stdout and stderr must be exact built-in bytes objects")
    else:
        if len(attempt.stdout) > request.max_stdout_bytes:
            problems.append("stdout exceeded its byte cap")
        if len(attempt.stderr) > request.max_stderr_bytes:
            problems.append("stderr exceeded its byte cap")
        if len(attempt.stdout) + len(attempt.stderr) > request.max_total_bytes:
            problems.append("aggregate output exceeded its byte cap")
    if attempt.launch_error is None:
        if not isinstance(attempt.termination, ChildTermination):
            problems.append("child termination kind is missing or malformed")
        elif attempt.termination is ChildTermination.EXITED:
            if not isinstance(attempt.exit_code, int) or isinstance(attempt.exit_code, bool):
                problems.append("normal child exit code is missing or malformed")
            if attempt.signal_name is not None:
                problems.append("normal child exit cannot carry a signal name")
        elif attempt.termination is ChildTermination.SIGNALED:
            if not isinstance(attempt.signal_name, str) or not attempt.signal_name:
                problems.append("signaled child must carry a provider-reported signal name")
            if attempt.exit_code is not None:
                problems.append("signaled child cannot carry a normal exit code")
        else:
            problems.append("externally terminated child cannot qualify as a complete capture")
            if attempt.exit_code is not None or attempt.signal_name is not None:
                problems.append("externally terminated child cannot carry an exit or signal code")
    elif attempt.termination is not None or attempt.exit_code is not None or attempt.signal_name is not None:
        problems.append("failed launch cannot carry child termination status")
    if attempt.platform_status is not None and not isinstance(attempt.platform_status, str):
        problems.append("platform status must be opaque text or absent")
    if attempt.launch_error is not None:
        problems.append("child launch failed")
    if attempt.timed_out is not False:
        problems.append("child timed out or timeout state is malformed")
    if attempt.limit_breach is not None:
        problems.append("a stream or aggregate limit was breached")
    if (
        attempt.stdout_complete is not True
        or attempt.stderr_complete is not True
        or attempt.aggregate_complete is not True
    ):
        problems.append("captured stream is partial or completeness state is malformed")
    if attempt.child_reaped is not True:
        problems.append("owned child was not reaped or reap state is malformed")
    if attempt.cleanup_error is not None:
        problems.append("child cleanup failed")
    if problems:
        raise CaptureRefused(request, "; ".join(problems), attempt)
    return attempt



def run_command(
    argv: Sequence[str],
    timeout: float | None = None,
    *,
    cwd: str | os.PathLike[str] | None = None,
    env: Mapping[str, str] | None = None,
) -> tuple[int, str, str, str | None, bool]:
    """Run ``argv`` with no shell and capture output without waiting for pipe EOF.

    Return (returncode, stdout, stderr, launch_error, timed_out). The timeout
    measures the direct command's lifetime. Temporary-file capture prevents a
    descendant's inherited Windows output handle from keeping a pipe open after
    that process exits. `cwd` and a complete child `env` mapping are optional;
    omitting them preserves the original inherited process context.
    """
    with tempfile.TemporaryFile(mode="w+b") as stdout_file, tempfile.TemporaryFile(
        mode="w+b"
    ) as stderr_file:
        try:
            proc = subprocess.Popen(
                list(argv),
                stdin=subprocess.DEVNULL,
                stdout=stdout_file,
                stderr=stderr_file,
                cwd=cwd,
                env=os.environ.copy() if env is None else dict(env),
                start_new_session=(os.name != "nt"),
            )
        except (OSError, ValueError) as error:  # not found, not executable, NUL in argv ...
            return -1, "", "", f"cannot run {argv[0]!r}: {error}", False
        timed_out = False
        previous = _install_term_handler()
        try:
            try:
                code = proc.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                timed_out = True
                _kill_tree(proc)
                try:
                    code = proc.wait(timeout=30)
                except subprocess.TimeoutExpired:
                    # The process could not be reaped even after tree kill.
                    code = -1
        except BaseException:
            _kill_tree(proc)
            raise
        finally:
            _restore_term_handler(previous)

        stdout_file.seek(0)
        stderr_file.seek(0)
        out = stdout_file.read()
        err = stderr_file.read()
    return (
        code,
        out.decode("utf-8", errors="replace"),
        err.decode("utf-8", errors="replace"),
        None,
        timed_out,
    )


def run_command_bounded(
    argv: Sequence[str],
    timeout: float,
    *,
    cwd: str | os.PathLike[str] | None = None,
    env: dict[str, str] | None = None,
    deadline: float | None = None,
    max_stream_bytes: int = _EXACT_STREAM_MAX_BYTES,
) -> tuple[int, bytes, bytes, str | None, bool, bool, bool, str | None]:
    """Capture a direct child into fixed-size buffers and enforce its deadline.

    The final two booleans are output-overflow and cleanup-complete. This is
    used only by the opt-in generated mode; legacy callers retain their
    established capture and acceptance behavior.
    """
    start = time.monotonic()
    absolute_deadline = start + timeout if deadline is None else deadline
    if sys.platform == "linux":
        try:
            from warrant_process_linux import run_linux

            code, out, err, error, timed_out, overflow, clean = run_linux(
                argv,
                cwd=cwd,
                env=os.environ.copy() if env is None else env,
                deadline=absolute_deadline,
                max_stream_bytes=max_stream_bytes,
            )
            return code, out, err, error, timed_out, overflow, clean, None
        except (ImportError, OSError, ValueError) as error:
            return -1, b"", b"", f"Linux process guardian unavailable: {error}", False, False, False, None
    if os.name == "nt":
        try:
            from warrant_prebuilt import _run_windows

            code, out, err, error, timed_out, overflow, clean = _run_windows(
                argv,
                cwd=Path.cwd() if cwd is None else Path(cwd),
                env=os.environ.copy() if env is None else env,
                deadline=absolute_deadline,
                max_bytes=max_stream_bytes,
            )
            return code, out, err, error, timed_out, overflow, clean, None
        except (ImportError, OSError, ValueError) as error:
            return -1, b"", b"", f"Windows process guardian unavailable: {error}", False, False, False, None
    return -1, b"", b"", "exact-generated process supervision supports Linux and Windows", False, False, False, None



_EXACT_CHILD_ENV = {
    "PATH", "PATHEXT", "SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR",
    "HOME", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "LD_LIBRARY_PATH",
    "DYLD_LIBRARY_PATH", "DYLD_FALLBACK_LIBRARY_PATH",
}


def _exact_child_environment(source: dict[str, str]) -> dict[str, str]:
    if os.name == "nt":
        by_lower = {key.lower(): key for key in source}
        selected = {
            by_lower[key.lower()]
            for key in _EXACT_CHILD_ENV
            if key.lower() in by_lower
        }
        result = {key: source[key] for key in selected}
    else:
        result = {key: source[key] for key in _EXACT_CHILD_ENV if key in source}
    if os.name == "nt":
        warrant_values = {key.upper(): value for key, value in source.items() if key.upper().startswith("WARRANT_EVIDENCE_")}
    else:
        warrant_values = {key: value for key, value in source.items() if key.startswith("WARRANT_EVIDENCE_")}
    if "WARRANT_EVIDENCE_OUT" in warrant_values:
        raise ValueError("WARRANT_EVIDENCE_OUT must be unset for exact-generated controls")
    for key in ("WARRANT_EVIDENCE_FAULT", "WARRANT_EVIDENCE_FILTER", "WARRANT_EVIDENCE_ATTACK"):
        if key in warrant_values:
            result[key] = warrant_values[key]
    if os.name == "nt":
        units = 1
        for key, value in result.items():
            units += len(key.encode("utf-16-le")) // 2
            units += len(value.encode("utf-16-le")) // 2
            units += 2
        if units > 32_767:
            raise ValueError("approved Windows child environment exceeds 32,767 UTF-16 units")
    return result


def _write_d174_timing(
    path_text: str,
    *,
    started: float,
    finished: float,
    status: int,
    child_returncode: int,
) -> None:
    record = {
        "harness_exit": child_returncode,
        "finished_monotonic": finished,
        "negctl_exit": status,
        "started_monotonic": started,
    }
    raw = (json.dumps(record, sort_keys=True, separators=(",", ":")) + "\n").encode("ascii")
    if len(raw) > 4096:
        raise ValueError("D174 control timing receipt exceeds 4 KiB")
    descriptor = os.open(
        path_text, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0), 0o600
    )
    try:
        with os.fdopen(descriptor, "wb", closefd=False) as stream:
            stream.write(raw)
            stream.flush()
            os.fsync(stream.fileno())
    finally:
        os.close(descriptor)


def _write_d174_capture(stdout: bytes, stderr: bytes) -> None:
    tap_text = os.environ.get("VOS_D174_CONTROL_TAP_FILE")
    stderr_text = os.environ.get("VOS_D174_CONTROL_STDERR_FILE")
    if tap_text is None and stderr_text is None:
        return
    private_text = os.environ.get("VOS_D174_PRIVATE_DIR")
    if tap_text is None or stderr_text is None or not private_text:
        raise ValueError("D174 raw control capture paths are incomplete")
    from warrant_prebuilt import _check_path, _write_diagnostic_handoff_bytes

    private = Path(private_text)
    _check_path(private, expect="dir")
    tap_path = Path(tap_text)
    stderr_path = Path(stderr_text)
    if (
        tap_path.parent != private
        or stderr_path.parent != private
        or re.fullmatch(r"control-[0-9]{2}\.tap", tap_path.name) is None
        or re.fullmatch(r"control-[0-9]{2}\.stderr", stderr_path.name) is None
        or tap_path.name[:-4] != stderr_path.name[:-7]
    ):
        raise ValueError("D174 raw control capture path is outside the private run directory")
    _write_diagnostic_handoff_bytes(private, tap_path.name, stdout)
    _write_diagnostic_handoff_bytes(private, stderr_path.name, stderr)


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="warrant_negctl.py",
        description="Pass only if the sabotaged command fails loudly with a well-formed TAP "
        "stream containing a 'not ok' (see the module docstring for the full rule).",
        usage="%(prog)s [--expect-failure-id ID] -- COMMAND [ARG ...]",
        allow_abbrev=False,
    )
    parser.add_argument(
        "--expect-failure-id",
        action="append",
        metavar="ID",
        help="require exactly one matching non-TODO/non-SKIP failing TAP point",
    )
    parser.add_argument(
        "--exact-generated",
        action="store_true",
        help="apply strict bounded TF01 rules to a generated direct-executable control",
    )
    supplied = list(sys.argv[1:] if argv is None else argv)
    if "--" not in supplied:
        # Preserve argparse's ordinary standalone --help behavior while still
        # refusing to launch a command when the separator is missing.
        parser.parse_args(supplied)
        parser.error("put '--' before the command")
    separator = supplied.index("--")
    options, rest = supplied[:separator], supplied[separator + 1 :]
    parsed = parser.parse_args(options)
    targets = parsed.expect_failure_id or []
    if len(targets) > 1:
        parser.error("--expect-failure-id may be supplied only once")
    expected_failure_id = targets[0] if targets else None
    if parsed.exact_generated and expected_failure_id is None:
        parser.error("--exact-generated requires --expect-failure-id")
    if expected_failure_id is not None and not _valid_expected_id(expected_failure_id):
        parser.error(
            "invalid --expect-failure-id (expected warrant/<module>/<tier>/<name>, "
            "1 to 255 ASCII bytes; no whitespace, controls, '#', or extra '/')"
        )
    if not rest:
        parser.error("no command given after '--'")

    # Captured output may hold characters the console codec cannot encode
    # (a Windows cp1252 console); a diagnostic must never die printing itself.
    reconfigure = getattr(sys.stdout, "reconfigure", None)
    if reconfigure is not None:
        reconfigure(errors="replace")

    if parsed.exact_generated:
        if sys.version_info < (3, 11):  # noqa: UP036 - exact mode has an explicit runtime floor.
            parser.error("--exact-generated requires Python 3.11 or newer")
        now = time.monotonic()
        deadline_text = os.environ.get("VOS_D174_CONTROL_DEADLINE")
        if deadline_text is None:
            exact_deadline = now + DEFAULT_TIMEOUT_SECS
        else:
            try:
                exact_deadline = float(deadline_text)
            except ValueError:
                parser.error("invalid D174 control deadline")
            if not now < exact_deadline <= now + DEFAULT_TIMEOUT_SECS:
                parser.error("D174 control deadline is absent, expired, or exceeds 1200 seconds")
        bound = max(0.0, exact_deadline - now)
        try:
            child_env = _exact_child_environment(dict(os.environ))
        except ValueError as error:
            parser.error(str(error))
        command_started = time.monotonic()
        (
            code,
            stdout_bytes,
            stderr_bytes,
            launch_error,
            timed_out,
            overflow,
            cleanup,
            capture_error,
        ) = run_command_bounded(rest, bound, cwd=Path.cwd(), env=child_env, deadline=exact_deadline)
        stdout = stdout_bytes.decode("utf-8", errors="replace")
        stderr = stderr_bytes.decode("utf-8", errors="replace")
        problems = []
        if parsed.exact_generated:
            try:
                _write_d174_capture(stdout_bytes, stderr_bytes)
            except (OSError, ValueError, RuntimeError) as error:
                problems.append(f"could not retain D174 raw control output: {error}")
            if time.monotonic() >= exact_deadline:
                timed_out = True
                problems.insert(0, "D174 control deadline expired while retaining raw output")
        if launch_error is not None:
            problems.append(launch_error)
        else:
            problems.extend(
                judge_exact_generated(code, stdout_bytes, stderr_bytes, expected_failure_id)
            )
        if time.monotonic() >= exact_deadline:
            timed_out = True
        if overflow:
            problems.insert(0, "captured output exceeded the 64 MiB stream limit")
        if capture_error is not None:
            problems.insert(0, capture_error)
        if not cleanup:
            problems.insert(0, "process-tree cleanup could not be verified")
        if timed_out:
            problems.insert(
                0,
                f"the direct command did not exit within {bound:g} s; process-tree "
                "termination was requested (a hang is never a detection)",
            )
    else:
        bound = timeout_secs(os.environ.get("WARRANT_NEGCTL_TIMEOUT_SECS"))
        code, stdout, stderr, launch_error, timed_out = run_command(rest, bound)
        problems = []
    if launch_error is not None:
        if not parsed.exact_generated:
            problems = [launch_error]
    elif not parsed.exact_generated:
        problems = judge(code, stdout, stderr, expected_failure_id)
        if timed_out:
            problems.insert(
                0,
                f"the direct command did not exit within {bound:g} s; process-tree "
                "termination was requested (a hang is never a detection); the "
                "output below is the captured snapshot",
            )

    if parsed.exact_generated:
        event_path = os.environ.get("VOS_D174_CONTROL_EVENT_FILE")
        if event_path:
            status = 0 if not problems else 1
            try:
                _write_d174_timing(
                    event_path,
                    started=command_started,
                    finished=time.monotonic(),
                    status=status,
                    child_returncode=code,
                )
            except (OSError, ValueError) as error:
                problems.insert(0, f"could not write D174 timing receipt: {error}")

    if not problems:
        print(
            f"negctl: fault caught (exit {code}, TAP plan satisfied, 'not ok' present)"
        )
        return 0

    out = sys.stdout
    print("negctl: NEGATIVE CONTROL FAILED for: {}".format(" ".join(rest)), file=out)
    for problem in problems:
        print(f"negctl:   - {problem}", file=out)
    if parsed.exact_generated and launch_error is not None:
        exit_status = "unavailable"
    elif launch_error is not None:
        exit_status = "none (not started)"
    else:
        exit_status = str(code)
    print(f"negctl: exit status: {exit_status}", file=out)
    print("negctl: ---- captured stdout ----", file=out)
    print(_clip(stdout), file=out)
    print("negctl: ---- captured stderr ----", file=out)
    print(_clip(stderr), file=out)
    print("negctl: ---- end ----", file=out)
    return 1


if __name__ == "__main__":
    sys.exit(main())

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
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Mapping, Sequence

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

_BAIL = "Bail out!"

# On failure print at most this many characters of each stream: the head
# (the TAP header and plan) and the tail (the crash message) are the useful
# parts, and a runaway child must not flood the build log.
_SHOW_LIMIT = 64 * 1024


def _lines(text: str) -> list[str]:
    """Split on ``\\n`` and drop one ``\\r`` before it (CRLF is Windows text)."""
    return [line.removesuffix("\r") for line in text.split("\n")]


def _decimal_token_equals(token: str, value: int) -> bool:
    r"""Compare a ``\d+`` token with a non-negative observed count or position.

    Convert at most one Unicode decimal digit at a time. Parsing the whole token
    with ``int`` is subject to Python's configurable integer-string digit limit.
    """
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
    """Render a numeric token without echoing an arbitrarily large attacker token."""
    if len(token) > 64:
        return f"<{len(token)}-digit decimal>"
    canonical = "".join(str(int(digit)) for digit in token).lstrip("0")
    return canonical or "0"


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


def judge(
    returncode: int,
    stdout: str,
    stderr: str = "",
    expected_failure_id: str | None = None,
) -> list[str]:
    """Apply the pass rule; empty means the fault was caught at the expected target."""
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

    bound = timeout_secs(os.environ.get("WARRANT_NEGCTL_TIMEOUT_SECS"))
    code, stdout, stderr, launch_error, timed_out = run_command(rest, bound)
    if launch_error is not None:
        problems = [launch_error]
    else:
        problems = judge(code, stdout, stderr, expected_failure_id)
        if timed_out:
            problems.insert(
                0,
                f"the direct command did not exit within {bound:g} s; process-tree "
                "termination was requested (a hang is never a detection); the "
                "output below is the captured snapshot",
            )

    if not problems:
        print(
            f"negctl: fault caught (exit {code}, TAP plan satisfied, 'not ok' present)"
        )
        return 0

    out = sys.stdout
    print("negctl: NEGATIVE CONTROL FAILED for: {}".format(" ".join(rest)), file=out)
    for problem in problems:
        print(f"negctl:   - {problem}", file=out)
    print(
        f"negctl: exit status: {'none (not started)' if launch_error else code}",
        file=out,
    )
    print("negctl: ---- captured stdout ----", file=out)
    print(_clip(stdout), file=out)
    print("negctl: ---- captured stderr ----", file=out)
    print(_clip(stderr), file=out)
    print("negctl: ---- end ----", file=out)
    return 1


if __name__ == "__main__":
    sys.exit(main())

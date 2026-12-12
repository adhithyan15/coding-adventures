"""L0 bootstrap test runner: ordering, seed isolation, TAP v14, and CLI (TF01 §5, §6).

Execution pipeline for a ``Suite``::

    registered ids ──sort UTF-8──► SplitMix64(run_seed) shuffle
                                           │
                                           ▼
    plan "1..N" (flushed) ──► for each id: Ctx(seed=sub_seed(run_seed, id))
                                           │
                          ┌────────────────┴────────────────┐
                          ▼                                 ▼
                   HarnessVerdict.passed             HarnessVerdict.failed
                          │                                 │
                          ▼                                 ▼
                   "ok k - id"              validate failure_id at boundary
                                              ├─ invalid → "Bail out! ..."
                                              └─ valid   → "not ok k - id" + YAML

Zero external dependencies; zero OS file/env/network capabilities.
"""

from __future__ import annotations

import sys
import traceback
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from typing import TextIO

from coding_adventures_test_bootstrap.prng import shuffled, sub_seed
from coding_adventures_test_bootstrap.tfv import TfvValue
from coding_adventures_test_bootstrap.verdict import (
    PASS,
    HarnessVerdict,
    is_registered_failure_id,
)
from coding_adventures_test_bootstrap.verdict import (
    deep_equal as _core_deep_equal,
)
from coding_adventures_test_bootstrap.verdict import (
    error_is as _core_error_is,
)

LANE = "python"
USAGE_EXIT = 2
_MAX_U64 = 0xFFFF_FFFF_FFFF_FFFF


class UsageError(ValueError):
    """Raised by ``parse_args`` on invalid CLI arguments (exit status 2)."""


@dataclass(frozen=True)
class RunOptions:
    """Configuration parsed from CLI arguments for a test suite run."""

    seed: int = 0
    sabotage: bool = False

    def __post_init__(self) -> None:
        if isinstance(self.seed, bool) or not isinstance(self.seed, int):
            raise TypeError("seed must be an integer")
        if not (0 <= self.seed <= _MAX_U64):
            raise ValueError(f"seed out of u64 range: {self.seed}")
        if not isinstance(self.sabotage, bool):
            raise TypeError("sabotage must be a bool")


class Ctx:
    """Per-test execution context providing an isolated sub-seed and verdict core.

    Test bodies call ``ctx.deep_equal`` and ``ctx.error_is`` rather than the
    pure functions directly so ``--sabotage always-pass`` can interpose and
    prove the harness detects corpus failures.
    """

    __slots__ = ("seed", "sabotage")

    def __init__(self, seed: int, sabotage: bool = False) -> None:
        self.seed = seed
        self.sabotage = sabotage

    def deep_equal(self, actual: TfvValue, expected: TfvValue) -> HarnessVerdict:
        """Evaluate ``deep_equal`` (or return ``PASS`` under sabotage mode)."""
        if self.sabotage:
            return PASS
        return _core_deep_equal(actual, expected)

    def error_is(self, raised: str | None, expected_id: str) -> HarnessVerdict:
        """Evaluate ``error_is`` (or return ``PASS`` under sabotage mode)."""
        if self.sabotage:
            return PASS
        return _core_error_is(raised, expected_id)


TestFn = Callable[[Ctx], HarnessVerdict]


@dataclass(frozen=True)
class TestOutcome:
    """One test's recorded verdict in execution order."""

    id: str
    verdict: HarnessVerdict

    @property
    def passed(self) -> bool:
        """True when the runner emitted ``ok`` for this test."""
        return self.verdict.passed


@dataclass(frozen=True)
class RunSummary:
    """Tally of a completed or bailed suite run."""

    total: int
    passed: int
    failed: int
    bailed: bool = False

    @property
    def exit_code(self) -> int:
        """0 iff every test passed and no bail-out occurred; 1 otherwise."""
        if self.bailed or self.failed > 0:
            return 1
        return 0


def is_valid_test_id(test_id: object) -> bool:
    """TF01 §5.2 rule 1: non-empty ASCII ``[A-Za-z0-9._/-]+``."""
    if not isinstance(test_id, str) or not test_id:
        return False
    return all(
        ("A" <= c <= "Z")
        or ("a" <= c <= "z")
        or ("0" <= c <= "9")
        or c in "._/-"
        for c in test_id
    )


def yaml_quote(text: str) -> str:
    """Format ``text`` as a single-line YAML double-quoted scalar (TF01 §5.3).

    Every quote, backslash, line-breaking character, and control codepoint is
    escaped so a failure message can never close the YAML diagnostic block or
    forge a ``ok`` / ``not ok`` TAP line.
    """
    out = ['"']
    for ch in text:
        code = ord(ch)
        if ch == '"':
            out.append('\\"')
        elif ch == "\\":
            out.append("\\\\")
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\t":
            out.append("\\t")
        elif ch == "\r":
            out.append("\\r")
        elif (
            code < 0x20
            or 0x7F <= code <= 0x9F
            or ch in ("\u2028", "\u2029", "\ufeff")
        ):
            out.append(f"\\u{code:04x}")
        else:
            out.append(ch)
    out.append('"')
    return "".join(out)


def parse_args(args: Sequence[str]) -> RunOptions:
    """Parse L0 CLI flags (``--seed <u64>``, ``--sabotage always-pass``,
    ``--nocapture``).
    """
    seed = 0
    sabotage = False
    i = 0
    while i < len(args):
        arg = args[i]
        if arg == "--seed":
            i += 1
            if i >= len(args):
                raise UsageError("--seed needs a value")
            raw = args[i]
            if not raw or not all("0" <= c <= "9" for c in raw):
                raise UsageError(f"--seed needs a decimal u64, got {raw!r}")
            if len(raw.lstrip("0") or "0") > 20:
                raise UsageError(f"--seed {raw!r} does not fit in a u64")
            parsed = int(raw)
            if parsed > _MAX_U64:
                raise UsageError(f"--seed {raw!r} does not fit in a u64")
            seed = parsed
        elif arg == "--sabotage":
            i += 1
            if i >= len(args) or args[i] != "always-pass":
                raise UsageError("--sabotage needs the mode always-pass")
            sabotage = True
        elif arg == "--nocapture":
            pass
        else:
            raise UsageError(f"unknown argument {arg!r}")
        i += 1
    return RunOptions(seed=seed, sabotage=sabotage)


class Suite:
    """A set of uniquely named L0 tests executed in deterministic shuffled order."""

    def __init__(self) -> None:
        self._tests: dict[str, TestFn] = {}
        self._problems: list[str] = []

    def add(self, test_id: str, body: TestFn) -> None:
        """Register a test; invalid or duplicate IDs cause an upfront bail-out."""
        if not is_valid_test_id(test_id):
            self._problems.append(f"invalid test id {test_id!r}")
            return
        if test_id in self._tests:
            self._problems.append(f"duplicate test id {test_id!r}")
            return
        if not callable(body):
            raise TypeError(f"test body for {test_id!r} must be callable")
        self._tests[test_id] = body

    def run(
        self,
        options: RunOptions | None = None,
        out: TextIO | None = None,
        err: TextIO | None = None,
    ) -> RunSummary:
        """Execute the suite and write TAP v14 output to ``out``."""
        summary, _ = self.run_recorded(options=options, out=out, err=err)
        return summary

    def run_recorded(
        self,
        options: RunOptions | None = None,
        out: TextIO | None = None,
        err: TextIO | None = None,
    ) -> tuple[RunSummary, list[TestOutcome]]:
        """Execute the suite, write TAP v14 to ``out``, and return outcomes."""
        opts = options if options is not None else RunOptions()
        stream_out = sys.stdout if out is None else out
        stream_err = sys.stderr if err is None else err

        stream_out.write("TAP version 14\n")
        stream_out.write(f"# tf-lane: {LANE}\n")
        stream_out.write(f"# tf-seed: {opts.seed}\n")

        outcomes: list[TestOutcome] = []
        if self._problems:
            # repr() in problems prevents embedded newlines from escaping Bail out!
            stream_out.write(f"Bail out! {'; '.join(self._problems)}\n")
            stream_out.flush()
            return (
                RunSummary(total=len(self._tests), passed=0, failed=0, bailed=True),
                outcomes,
            )

        order = shuffled(opts.seed, list(self._tests))
        # Write and flush the plan BEFORE running any test (TF01 §6, §8.3 item 4).
        stream_out.write(f"1..{len(order)}\n")
        stream_out.flush()

        passed = 0
        failed = 0
        for number, test_id in enumerate(order, start=1):
            body = self._tests[test_id]
            ctx = Ctx(seed=sub_seed(opts.seed, test_id), sabotage=opts.sabotage)
            try:
                verdict = body(ctx)
            except Exception:
                # Never copy escaping exception messages into TAP (VER00 §7.3).
                if stream_err is not None and not getattr(stream_err, "closed", False):
                    traceback.print_exc(file=stream_err)
                verdict = HarnessVerdict.fail("panic", "the test panicked")

            if not isinstance(verdict, HarnessVerdict):
                verdict = HarnessVerdict.fail(
                    "panic", "test did not return a HarnessVerdict"
                )

            if verdict.passed:
                outcomes.append(TestOutcome(id=test_id, verdict=verdict))
                passed += 1
                stream_out.write(f"ok {number} - {test_id}\n")
            else:
                # Closed vocabulary check at the TAP serialization boundary (TF01 §5.3).
                if not is_registered_failure_id(verdict.failure_id):
                    stream_out.write("Bail out! invalid failure id\n")
                    stream_out.flush()
                    return (
                        RunSummary(
                            total=len(order),
                            passed=passed,
                            failed=failed,
                            bailed=True,
                        ),
                        outcomes,
                    )
                assert verdict.failure_id is not None
                outcomes.append(TestOutcome(id=test_id, verdict=verdict))
                failed += 1
                stream_out.write(f"not ok {number} - {test_id}\n")
                stream_out.write("  ---\n")
                stream_out.write(f"  failure_id: {yaml_quote(verdict.failure_id)}\n")
                stream_out.write(f"  message: {yaml_quote(verdict.message)}\n")
                stream_out.write("  ...\n")

        stream_out.flush()
        return (
            RunSummary(total=len(order), passed=passed, failed=failed, bailed=False),
            outcomes,
        )


def _write_err(err: TextIO | None, line: str) -> None:
    if err is not None and not getattr(err, "closed", False):
        try:
            err.write(line + "\n")
            err.flush()
        except (OSError, ValueError):
            pass


def run_main(
    suite: Suite,
    argv: Sequence[str] | None = None,
    out: TextIO | None = None,
    err: TextIO | None = None,
) -> int:
    """Run ``suite`` from CLI arguments and return process exit status (0, 1, or 2)."""
    args = sys.argv[1:] if argv is None else list(argv)
    stream_out = sys.stdout if out is None else out
    stream_err = sys.stderr if err is None else err

    try:
        options = parse_args(args)
    except UsageError as exc:
        _write_err(stream_err, f"test-bootstrap: {exc}")
        _write_err(
            stream_err,
            "usage: <runner> [--seed <u64>] [--sabotage always-pass]",
        )
        return USAGE_EXIT

    if stream_out is None or getattr(stream_out, "closed", False):
        _write_err(
            stream_err,
            "test-bootstrap: standard output is closed or unavailable; refusing to run",
        )
        return 1

    try:
        summary, _ = suite.run_recorded(options=options, out=stream_out, err=stream_err)
    except (OSError, ValueError):
        return 1
    return summary.exit_code

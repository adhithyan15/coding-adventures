"""The two scheduled full builds in ci.yml must never share a concurrency group.

Why this test exists
====================

``.github/workflows/ci.yml`` has two schedules on ``main``:

* ``0 0 * * *`` -- the daily full build, which also runs every shard on macOS
  and Windows (``cross_os_full`` in the detect job);
* ``0 6,12,18 * * *`` -- the 6-hourly Linux-only full build.

On ``main`` a run is never cancelled once it starts (``cancel-in-progress`` is
false there), and GitHub keeps only the *newest pending* run in each
concurrency group, cancelling older pending ones. While both schedules shared
one group, a daily run that waited most of a day for macOS arm64 runners held
the group. Each 6-hourly Linux run queued behind it and was cancelled when the
next one arrived, so main went days without a Linux full build (#22497)::

    00:00 cross-OS  [=== waiting for macOS ............................]
    06:00 Linux        [pending] -- cancelled by 12:00
    12:00 Linux              [pending] -- cancelled by 18:00
    18:00 Linux                    [pending] -- ...

The fix gives each schedule its own group. This test evaluates the real
``concurrency.group`` expression for every event that can start ci.yml and
checks four things:

1. the two schedules resolve to different groups;
2. push, pull-request and dispatch groups are byte-for-byte what they were
   before the fix (so their cancellation behaviour is unchanged);
3. the cron literal that selects the cross-OS group is the one under
   ``on.schedule`` and the one ``detect-main`` uses for ``cross_os_full``,
   so the group and the build can never disagree about which run is which;
4. ``cancel-in-progress`` is unchanged.

Every check is also run against deliberately broken copies of the workflow
(negative controls); a check that cannot fail would prove nothing.

How the expression is evaluated
===============================

GitHub expressions are not Python. ``a && b`` returns ``a`` if it is falsy and
``b`` otherwise; ``a || b`` returns ``a`` if it is truthy and ``b`` otherwise.
That is what makes ``cond && 'x' || 'y'`` work as an if/else, as long as
``'x'`` is a non-empty string. String ``==`` ignores case, and operands of
different types are compared as numbers (``null`` is 0). The small evaluator
below implements exactly that subset -- string literals, dotted context names,
``!``, ``==``, ``!=``, ``&&``, ``||`` and parentheses -- and rejects anything
else, so an expression that grows a construct it does not understand fails
loudly instead of being half-evaluated.
"""

from __future__ import annotations

import math
import re
import unittest
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CI = ROOT / ".github/workflows/ci.yml"

#: The group expression as it was before the fix (main at 21f11a3cd44). Push,
#: pull-request and dispatch events must still resolve to exactly what this
#: produces; only the scheduled events may change.
PRE_FIX_GROUP = (
    "${{ github.workflow }}-${{ github.ref }}-${{ github.event_name == 'schedule'"
    " && 'schedule' || (github.event_name == 'workflow_dispatch' && 'dispatch'"
    " || 'head') }}"
)
#: Unchanged by the fix: superseded runs are cancelled everywhere but main.
CANCEL_IN_PROGRESS = "${{ github.ref != 'refs/heads/main' }}"

MAIN = "refs/heads/main"


# ---------------------------------------------------------------------------
# A tiny GitHub-expression evaluator
# ---------------------------------------------------------------------------

TOKEN = re.compile(
    r"\s*(?:"
    r"(?P<string>'(?:[^']|'')*')"
    r"|(?P<op>==|!=|&&|\|\||[()!])"
    r"|(?P<name>[A-Za-z_][A-Za-z0-9_-]*(?:\.[A-Za-z_][A-Za-z0-9_-]*)*)"
    r")"
)


def tokenize(source: str) -> list[tuple[str, str]]:
    tokens: list[tuple[str, str]] = []
    position = 0
    while position < len(source):
        if source[position:].strip() == "":
            break
        match = TOKEN.match(source, position)
        if not match or match.end() == position:
            raise ValueError(f"unsupported expression syntax at {source[position:]!r}")
        kind = match.lastgroup
        assert kind is not None
        tokens.append((kind, match.group(kind)))
        position = match.end()
    return tokens


def truthy(value: object) -> bool:
    """GitHub's falsy values: null, false, 0, -0, NaN and ''."""
    if value is None or value is False or value == "":
        return False
    return not (isinstance(value, (int, float)) and (value == 0 or math.isnan(value)))


def as_number(value: object) -> float:
    if value is None:
        return 0.0
    if isinstance(value, bool):
        return 1.0 if value else 0.0
    if isinstance(value, (int, float)):
        return float(value)
    text = str(value).strip()
    if text == "":
        return 0.0
    try:
        return float(text)
    except ValueError:
        return math.nan


def equal(left: object, right: object) -> bool:
    if isinstance(left, str) and isinstance(right, str):
        return left.casefold() == right.casefold()
    if type(left) is type(right):
        return left == right
    return as_number(left) == as_number(right)


def lookup(context: dict[str, object], dotted: str) -> object:
    if dotted in ("true", "false"):
        return dotted == "true"
    if dotted == "null":
        return None
    value: object = context
    for part in dotted.split("."):
        if not isinstance(value, dict):
            return None
        value = value.get(part)
    return value


def evaluate(expression: str, context: dict[str, object]) -> object:
    """Evaluate one ``${{ }}`` body. Precedence: ! > == != > && > ||."""
    tokens = tokenize(expression)
    position = 0

    def peek() -> tuple[str, str] | None:
        return tokens[position] if position < len(tokens) else None

    def take(expected: str | None = None) -> tuple[str, str]:
        nonlocal position
        token = peek()
        if token is None or (expected is not None and token[1] != expected):
            raise ValueError(f"expected {expected!r} in {expression!r}")
        position += 1
        return token

    def primary() -> object:
        kind, text = take()
        if text == "(" and kind == "op":
            value = disjunction()
            take(")")
            return value
        if text == "!" and kind == "op":
            return not truthy(primary())
        if kind == "string":
            return text[1:-1].replace("''", "'")
        if kind == "name":
            return lookup(context, text)
        raise ValueError(f"unexpected {text!r} in {expression!r}")

    def comparison() -> object:
        left = primary()
        while (token := peek()) and token[1] in ("==", "!="):
            take()
            right = primary()
            left = equal(left, right) if token[1] == "==" else not equal(left, right)
        return left

    def conjunction() -> object:
        left = comparison()
        while (token := peek()) and token[1] == "&&":
            take()
            right = comparison()
            left = right if truthy(left) else left
        return left

    def disjunction() -> object:
        left = conjunction()
        while (token := peek()) and token[1] == "||":
            take()
            right = conjunction()
            left = left if truthy(left) else right
        return left

    value = disjunction()
    if peek() is not None:
        raise ValueError(f"trailing tokens in {expression!r}")
    return value


def render(template: str, context: dict[str, object]) -> str:
    """Render a workflow value that mixes literal text and ``${{ }}`` parts."""

    def one(match: re.Match[str]) -> str:
        value = evaluate(match.group(1), context)
        if value is None:
            return ""
        if isinstance(value, bool):
            return "true" if value else "false"
        return str(value)

    return re.sub(r"\$\{\{(.*?)\}\}", one, template)


# ---------------------------------------------------------------------------
# Reading the parts of ci.yml this test needs (text, not a YAML interpreter)
# ---------------------------------------------------------------------------


def top_level_block(source: str, key: str) -> str:
    """Return the lines of one top-level key, up to the next top-level key."""
    match = re.search(rf"^{re.escape(key)}:[^\n]*\n", source, re.MULTILINE)
    assert match, f"ci.yml has no top-level {key}:"
    following = re.search(r"^[A-Za-z_][^\n]*:", source[match.end() :], re.MULTILINE)
    end = match.end() + following.start() if following else len(source)
    return source[match.end() : end]


@dataclass(frozen=True)
class Workflow:
    group: str
    cancel_in_progress: str
    crons: tuple[str, ...]
    detect_cross_os_crons: tuple[str, ...]
    schedule_cron_env: tuple[str, ...]

    @classmethod
    def parse(cls, source: str) -> Workflow:
        block = top_level_block(source, "concurrency")
        settings = [
            line.strip()
            for line in block.splitlines()
            if line.strip() and not line.lstrip().startswith("#")
        ]
        keys = sorted(line.split(":", 1)[0] for line in settings)
        assert keys == ["cancel-in-progress", "group"], (
            f"workflow concurrency must hold exactly group and cancel-in-progress, got {keys}"
        )
        values = dict(line.split(": ", 1) for line in settings)
        crons = tuple(
            re.findall(
                r"^    - cron: '([^']*)'$", top_level_block(source, "on"), re.MULTILINE
            )
        )
        return cls(
            group=values["group"],
            cancel_in_progress=values["cancel-in-progress"],
            crons=crons,
            detect_cross_os_crons=tuple(
                re.findall(r'\[ "\$SCHEDULE_CRON" = "([^"]*)" \]', source)
            ),
            schedule_cron_env=tuple(
                re.findall(r"^\s+SCHEDULE_CRON: (.*)$", source, re.MULTILINE)
            ),
        )


def context(
    event_name: str, ref: str = MAIN, schedule: str | None = None
) -> dict[str, object]:
    event: dict[str, object] = {}
    if schedule is not None:
        event["schedule"] = schedule
    return {
        "github": {
            "workflow": "CI",
            "ref": ref,
            "event_name": event_name,
            "event": event,
        }
    }


#: Every event that starts ci.yml other than a schedule. These must keep the
#: exact groups the pre-fix expression gave them.
UNCHANGED_EVENTS = {
    "push to main": context("push"),
    "pull request": context("pull_request", ref="refs/pull/22497/merge"),
    "dispatch on main": context("workflow_dispatch"),
    "dispatch on a branch": context("workflow_dispatch", ref="refs/heads/feature"),
}


def check(source: str) -> dict[str, str]:
    """Assert every scheduling invariant on one copy of ci.yml.

    Returns the resolved groups so callers can print or compare them. Raises
    AssertionError, naming the broken invariant, on the first failure.
    """
    workflow = Workflow.parse(source)

    # The cross-OS cron is the one detect-main compares SCHEDULE_CRON against,
    # and SCHEDULE_CRON must be the scheduled event's cron string.
    assert workflow.schedule_cron_env == ("${{ github.event.schedule }}",), (
        f"detect-main must read SCHEDULE_CRON from github.event.schedule, got {workflow.schedule_cron_env}"
    )
    assert len(workflow.detect_cross_os_crons) == 1, (
        f"expected one cross-OS cron comparison in detect-main, got {workflow.detect_cross_os_crons}"
    )
    (cross_os_cron,) = workflow.detect_cross_os_crons
    assert cross_os_cron in workflow.crons, (
        f"detect-main's cross-OS cron {cross_os_cron!r} is not under on.schedule {workflow.crons}"
    )
    linux_crons = [cron for cron in workflow.crons if cron != cross_os_cron]
    assert linux_crons, "on.schedule has no Linux-only cron besides the cross-OS one"

    groups = {
        "schedule cross-OS": render(
            workflow.group, context("schedule", schedule=cross_os_cron)
        )
    }
    for cron in linux_crons:
        groups[f"schedule {cron}"] = render(
            workflow.group, context("schedule", schedule=cron)
        )
    # A schedule event with no cron string must land where detect-main sends
    # it: the Linux-only build, not the cross-OS queue.
    groups["schedule without cron"] = render(workflow.group, context("schedule"))

    cross_os = groups["schedule cross-OS"]
    for label, group in groups.items():
        if label != "schedule cross-OS":
            assert group != cross_os, (
                f"{label} resolves to the cross-OS group {cross_os!r}: a stalled macOS "
                "queue would block the Linux full build"
            )
    linux = {group for label, group in groups.items() if label != "schedule cross-OS"}
    assert len(linux) == 1, (
        f"the Linux-only schedules must share one group, got {sorted(linux)}"
    )

    for label, ctx in UNCHANGED_EVENTS.items():
        before = render(PRE_FIX_GROUP, ctx)
        after = render(workflow.group, ctx)
        assert after == before, f"{label} group changed: {before!r} -> {after!r}"
        groups[label] = after
        for scheduled in ("schedule cross-OS", f"schedule {linux_crons[0]}"):
            assert after != groups[scheduled], (
                f"{label} shares a group with {scheduled}"
            )

    assert workflow.cancel_in_progress == CANCEL_IN_PROGRESS, (
        f"cancel-in-progress changed: {workflow.cancel_in_progress!r}"
    )
    return groups


class ExpressionEvaluatorTests(unittest.TestCase):
    """The evaluator must match GitHub on the constructs the workflow uses."""

    def test_and_or_select_values_not_booleans(self) -> None:
        self.assertEqual(evaluate("'a' && 'b' || 'c'", {}), "b")
        self.assertEqual(evaluate("'' && 'b' || 'c'", {}), "c")
        self.assertEqual(evaluate("x == 'y' && 'yes' || 'no'", {"x": "Y"}), "yes")

    def test_missing_property_is_null_and_equals_nothing_but_null(self) -> None:
        self.assertIsNone(evaluate("github.event.schedule", context("push")))
        self.assertFalse(
            evaluate("github.event.schedule == '0 0 * * *'", context("push"))
        )
        self.assertTrue(evaluate("github.event.schedule == null", context("push")))

    def test_rejects_unsupported_syntax(self) -> None:
        for expression in ("contains(a, 'b')", "a[0]", "a ~ b", "1 < 2"):
            with self.subTest(expression=expression), self.assertRaises(ValueError):
                evaluate(expression, {})


class ScheduleConcurrencyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.source = CI.read_text(encoding="utf-8")
        cls.workflow = Workflow.parse(cls.source)

    def test_real_workflow_satisfies_every_invariant(self) -> None:
        groups = check(self.source)
        self.assertEqual(
            groups["schedule cross-OS"], "CI-refs/heads/main-schedule-cross-os"
        )
        self.assertEqual(
            groups["schedule 0 6,12,18 * * *"], "CI-refs/heads/main-schedule-linux"
        )
        self.assertEqual(groups["push to main"], "CI-refs/heads/main-head")
        self.assertEqual(groups["pull request"], "CI-refs/pull/22497/merge-head")
        self.assertEqual(groups["dispatch on main"], "CI-refs/heads/main-dispatch")

    def test_scheduled_runs_on_main_are_never_cancelled_in_progress(self) -> None:
        for cron in self.workflow.crons:
            with self.subTest(cron=cron):
                self.assertEqual(
                    render(
                        self.workflow.cancel_in_progress,
                        context("schedule", schedule=cron),
                    ),
                    "false",
                )
        self.assertEqual(
            render(self.workflow.cancel_in_progress, UNCHANGED_EVENTS["pull request"]),
            "true",
        )

    # -- negative controls: each broken copy must be rejected ---------------

    def mutated(self, old: str, new: str) -> str:
        self.assertEqual(
            self.source.count(old), 1, f"mutation anchor {old!r} is not unique"
        )
        return self.source.replace(old, new)

    def assert_rejected(self, source: str, message: str) -> None:
        with self.assertRaisesRegex(AssertionError, message):
            check(source)

    def test_rejects_equal_schedule_groups(self) -> None:
        """The decisive control: both schedules in one group must fail."""
        self.assert_rejected(
            self.mutated("'schedule-cross-os'", "'schedule-linux'"),
            "resolves to the cross-OS group",
        )

    def test_rejects_the_pre_fix_shared_group(self) -> None:
        group = f"  group: {self.workflow.group}\n"
        self.assert_rejected(
            self.mutated(group, f"  group: {PRE_FIX_GROUP}\n"),
            "resolves to the cross-OS group",
        )

    def test_rejects_a_cross_os_cron_that_drifts_from_detect_main(self) -> None:
        # The group keys on a cron that no longer matches: the daily run would
        # build cross-OS inside the Linux group again.
        self.assert_rejected(
            self.mutated(
                "github.event.schedule == '0 0 * * *'",
                "github.event.schedule == '0 1 * * *'",
            ),
            "resolves to the cross-OS group",
        )

    def test_rejects_detect_main_cron_missing_from_on_schedule(self) -> None:
        self.assert_rejected(
            self.mutated("    - cron: '0 0 * * *'\n", "    - cron: '0 1 * * *'\n"),
            "is not under on.schedule",
        )

    def test_rejects_a_changed_pull_request_group(self) -> None:
        # Only pull requests move; pushes keep 'head', so this isolates the PR check.
        self.assert_rejected(
            self.mutated(
                "|| 'head') }}",
                "|| github.event_name == 'pull_request' && 'pr' || 'head') }}",
            ),
            "pull request group changed",
        )

    def test_rejects_a_changed_push_group(self) -> None:
        self.assert_rejected(
            self.mutated(
                "|| 'head') }}",
                "|| github.event_name == 'push' && 'main' || 'head') }}",
            ),
            "push to main group changed",
        )

    def test_rejects_a_changed_dispatch_group(self) -> None:
        self.assert_rejected(
            self.mutated("&& 'dispatch' ||", "&& 'manual' ||"),
            "dispatch on main group changed",
        )

    def test_rejects_a_changed_cancel_in_progress(self) -> None:
        self.assert_rejected(
            self.mutated(
                f"  cancel-in-progress: {CANCEL_IN_PROGRESS}\n",
                "  cancel-in-progress: true\n",
            ),
            "cancel-in-progress changed",
        )

    def test_rejects_an_extra_concurrency_key(self) -> None:
        self.assert_rejected(
            self.mutated("concurrency:\n", "concurrency:\n  queue: max\n"),
            "exactly group and cancel-in-progress",
        )


if __name__ == "__main__":
    unittest.main()

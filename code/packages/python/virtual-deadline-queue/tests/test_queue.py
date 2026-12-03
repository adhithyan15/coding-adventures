"""Tests for bounded time, atomic errors, ownership, and replay invariants."""

from __future__ import annotations

import itertools
import json
import unittest
from collections.abc import Callable
from decimal import Decimal

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from virtual_deadline_queue import (
    MAX_HISTORY_OPERATIONS,
    MAX_SAFE_INTEGER,
    QueueError,
    TimerQueue,
)


class TimerQueueTests(unittest.TestCase):
    """Exercise the queue without a clock, filesystem, or third-party model."""

    def test_numeric_forms_and_binary64_payload_copy(self) -> None:
        queue = TimerQueue(2.0)
        self.assertEqual(
            queue.apply({"kind": "schedule", "delay": 1.0, "payload": 2**53 + 1}),
            {"ok": {"timerId": 1, "deadline": 1}},
        )
        snapshot = queue.snapshot()
        timer = snapshot["timers"][0]
        self.assertEqual(timer["payload"], float(2**53 + 1))
        timer["payload"] = -1
        self.assertEqual(queue.snapshot()["timers"][0]["payload"], float(2**53 + 1))
        self.assertEqual(
            queue.apply({"kind": "advance", "to": 1e0}),
            {
                "ok": {
                    "now": 1,
                    "expired": [
                        {
                            "timerId": 1,
                            "deadline": 1,
                            "payload": float(2**53 + 1),
                        }
                    ],
                }
            },
        )
        self.assertEqual(queue.snapshot()["history"][0]["delay"], 1)

    def test_stable_order_cancel_and_same_time(self) -> None:
        queue = TimerQueue(3)
        self.assertEqual(
            queue.apply({"kind": "schedule", "delay": 4, "payload": "a"}),
            {"ok": {"timerId": 1, "deadline": 4}},
        )
        queue.apply({"kind": "schedule", "delay": 2, "payload": "early"})
        queue.apply({"kind": "schedule", "delay": 4, "payload": "cancel"})
        self.assertEqual(
            queue.apply({"kind": "cancel", "timerId": 3}),
            {"ok": {"timerId": 3, "cancelled": True}},
        )
        queue.apply({"kind": "schedule", "delay": 4, "payload": "b"})
        self.assertEqual(
            queue.apply({"kind": "advance", "to": 1}), {"ok": {"now": 1, "expired": []}}
        )
        result = queue.apply({"kind": "advance", "to": 4})
        self.assertEqual(
            [item["timerId"] for item in result["ok"]["expired"]],
            [2, 1, 4],
        )
        result["ok"]["expired"][0]["payload"] = "changed outside"
        self.assertEqual(
            queue.snapshot()["history"][1]["payload"],
            "early",
        )
        self.assertEqual(
            queue.apply({"kind": "advance", "to": 4}), {"ok": {"now": 4, "expired": []}}
        )

    def test_failure_precedence_and_no_mutation(self) -> None:
        queue = TimerQueue(1)
        queue.apply({"kind": "schedule", "delay": 2, "payload": None})
        queue.apply({"kind": "advance", "to": 1})
        before = queue.snapshot()
        self.assertEqual(
            queue.apply(
                {"kind": "schedule", "delay": MAX_SAFE_INTEGER, "payload": None}
            ),
            {"error": "E_DEADLINE_EXHAUSTED", "unchanged": True},
        )
        self.assertEqual(queue.snapshot(), before)
        self.assertEqual(
            queue.apply({"kind": "schedule", "delay": 1, "payload": None}),
            {"error": "E_CAPACITY_EXHAUSTED", "unchanged": True},
        )
        self.assertEqual(queue.snapshot(), before)
        self.assertEqual(
            queue.apply({"kind": "advance", "to": 0}),
            {"error": "E_TIME_REVERSED", "unchanged": True},
        )
        self.assertEqual(queue.snapshot(), before)

    def test_malformed_values_and_boolean_integer_separation(self) -> None:
        queue = TimerQueue(2)
        for request in (
            {"kind": "schedule", "delay": True, "payload": None},
            {"kind": "schedule", "delay": 0, "payload": None},
            {"kind": "schedule", "delay": 1, "payload": None, "extra": 1},
            {"kind": "cancel", "timerId": False},
            {"kind": "advance", "to": MAX_SAFE_INTEGER + 1},
            {"kind": "advance", "to": float("inf")},
            {"kind": "unknown"},
            [],
        ):
            before = queue.snapshot()
            self.assertEqual(
                queue.apply(request),
                {"error": "E_INVALID_REQUEST", "unchanged": True},
            )
            self.assertEqual(queue.snapshot(), before)

        cyclic: list[object] = []
        cyclic.append(cyclic)
        before = queue.snapshot()
        self.assertEqual(
            queue.apply({"kind": "schedule", "delay": 1, "payload": cyclic}),
            {"error": "E_INVALID_REQUEST", "unchanged": True},
        )
        self.assertEqual(queue.snapshot(), before)

    def test_decimal_tokens_preserve_exact_integer_field_validation(self) -> None:
        queue = TimerQueue(Decimal("1.0"))
        before = queue.snapshot()
        for request in (
            {
                "kind": "schedule",
                "delay": Decimal("9007199254740991.1"),
                "payload": None,
            },
            {"kind": "cancel", "timerId": Decimal("9007199254740991.1")},
            {"kind": "advance", "to": Decimal("9007199254740991.1")},
        ):
            self.assertEqual(
                queue.apply(request),
                {"error": "E_INVALID_REQUEST", "unchanged": True},
            )
            self.assertEqual(queue.snapshot(), before)

    def test_decimal_snapshot_payload_roundtrips_and_fractional_ids_reject(
        self,
    ) -> None:
        queue = TimerQueue(1)
        queue.apply(
            {
                "kind": "schedule",
                "delay": 1,
                "payload": {
                    "fraction": Decimal("0.1"),
                    "rounded": Decimal("9007199254740993"),
                },
            }
        )
        wire = json.dumps(queue.snapshot(), allow_nan=False)
        decoded = json.loads(
            wire,
            parse_int=Decimal,
            parse_float=Decimal,
        )
        restored = TimerQueue.restore(decoded)
        self.assertEqual(restored.snapshot(), queue.snapshot())
        self.assertEqual(
            restored.apply({"kind": "advance", "to": 1}),
            {
                "ok": {
                    "now": 1,
                    "expired": [
                        {
                            "timerId": 1,
                            "deadline": 1,
                            "payload": {
                                "fraction": 0.1,
                                "rounded": float(9007199254740993),
                            },
                        }
                    ],
                }
            },
        )

        bad = queue.snapshot()
        bad["timers"][0]["timerId"] = Decimal("1.0000000000000001")
        with self.assertRaises(QueueError) as raised:
            TimerQueue.restore(bad)
        self.assertEqual(raised.exception.code, "E_INVALID_SNAPSHOT")

    def test_constructor_restore_and_allocator_invariants(self) -> None:
        for capacity in (0, True, 10_001, float("nan"), "1"):
            with (
                self.subTest(capacity=capacity),
                self.assertRaises(QueueError) as raised,
            ):
                TimerQueue(capacity)
            self.assertEqual(raised.exception.code, "E_INVALID_CAPACITY")

        queue = TimerQueue(1)
        queue.apply({"kind": "schedule", "delay": 3, "payload": {"x": [1]}})
        restored = TimerQueue.restore(queue.snapshot())
        self.assertEqual(restored.snapshot(), queue.snapshot())
        restored.apply({"kind": "cancel", "timerId": 1})
        restored.apply({"kind": "schedule", "delay": 1, "payload": None})
        self.assertEqual(restored.snapshot()["nextTimerId"], 3)
        self.assertEqual(queue.snapshot()["nextTimerId"], 2)

        bad = queue.snapshot()
        bad["nextTimerId"] = 99
        with self.assertRaises(QueueError) as raised:
            TimerQueue.restore(bad)
        self.assertEqual(raised.exception.code, "E_INVALID_SNAPSHOT")

    def test_candidate_snapshot_budget_rejects_atomically(self) -> None:
        queue = TimerQueue(1)
        before = queue.snapshot()
        # This payload fits alone; retaining it in both the active timer and
        # committed operation history would exceed the complete envelope.
        result = queue.apply(
            {"kind": "schedule", "delay": 1, "payload": [None] * 50_000}
        )
        self.assertEqual(
            result,
            {"error": "E_LIMIT_EXCEEDED", "unchanged": True},
        )
        self.assertEqual(queue.snapshot(), before)

    def test_depth_budget_uses_complete_snapshot_envelope(self) -> None:
        fitting_payload: object = None
        for _ in range(61):
            fitting_payload = [fitting_payload]
        fitting = TimerQueue(1)
        self.assertIn(
            "ok",
            fitting.apply({"kind": "schedule", "delay": 1, "payload": fitting_payload}),
        )

        too_deep_payload: object = None
        for _ in range(62):
            too_deep_payload = [too_deep_payload]
        queue = TimerQueue(1)
        before = queue.snapshot()
        self.assertEqual(
            queue.apply({"kind": "schedule", "delay": 1, "payload": too_deep_payload}),
            {"error": "E_LIMIT_EXCEEDED", "unchanged": True},
        )
        self.assertEqual(queue.snapshot(), before)

    def test_string_and_key_limits_apply_to_payloads(self) -> None:
        queue = TimerQueue(1)
        before = queue.snapshot()
        result = queue.apply(
            {"kind": "schedule", "delay": 1, "payload": "x" * 1_000_001}
        )
        self.assertEqual(result, {"error": "E_INVALID_REQUEST", "unchanged": True})
        self.assertEqual(queue.snapshot(), before)

    def test_history_cap_makes_id_exhaustion_unreachable(self) -> None:
        queue = TimerQueue(1)
        for timer_id in range(1, MAX_HISTORY_OPERATIONS // 2 + 1):
            self.assertIn(
                "ok",
                queue.apply({"kind": "schedule", "delay": 1, "payload": None}),
            )
            self.assertIn("ok", queue.apply({"kind": "cancel", "timerId": timer_id}))
        self.assertEqual(len(queue.snapshot()["history"]), MAX_HISTORY_OPERATIONS)
        before = queue.snapshot()
        self.assertEqual(
            queue.apply({"kind": "schedule", "delay": 1, "payload": None}),
            {"error": "E_LIMIT_EXCEEDED", "unchanged": True},
        )
        self.assertEqual(queue.snapshot(), before)

    def test_bounded_exhaustive_small_operation_histories(self) -> None:
        """Compare all short histories with a deliberately simple list model."""
        alphabet = (
            {"kind": "schedule", "delay": 1, "payload": {"v": 1}},
            {"kind": "schedule", "delay": 2, "payload": {"v": 2}},
            {"kind": "cancel", "timerId": 1},
            {"kind": "cancel", "timerId": 2},
            {"kind": "advance", "to": 0},
            {"kind": "advance", "to": 1},
            {"kind": "advance", "to": 2},
        )
        checked = 0
        for operations in itertools.product(alphabet, repeat=4):
            queue = TimerQueue(2)
            now = 0
            next_id = 1
            timers: list[dict[str, object]] = []
            history: list[dict[str, object]] = []
            for request in operations:
                old = (now, next_id, timers.copy(), history.copy())
                expected: dict[str, object]
                if request["kind"] == "schedule":
                    deadline = now + request["delay"]
                    if len(timers) == 2:
                        expected = {"error": "E_CAPACITY_EXHAUSTED", "unchanged": True}
                    else:
                        timer = {
                            "timerId": next_id,
                            "deadline": deadline,
                            "payload": request["payload"],
                        }
                        timers.append(timer)
                        timers.sort(
                            key=lambda item: (item["deadline"], item["timerId"])
                        )
                        expected = {"ok": {"timerId": next_id, "deadline": deadline}}
                        next_id += 1
                        history.append(request)
                elif request["kind"] == "cancel":
                    found = next(
                        (
                            timer
                            for timer in timers
                            if timer["timerId"] == request["timerId"]
                        ),
                        None,
                    )
                    if found is None:
                        expected = {"error": "E_TIMER_UNKNOWN", "unchanged": True}
                    else:
                        timers.remove(found)
                        expected = {
                            "ok": {"timerId": request["timerId"], "cancelled": True}
                        }
                        history.append(request)
                else:
                    target = request["to"]
                    if target < now:
                        expected = {"error": "E_TIME_REVERSED", "unchanged": True}
                    else:
                        now = target
                        expired = [
                            timer for timer in timers if timer["deadline"] <= now
                        ]
                        timers = [timer for timer in timers if timer["deadline"] > now]
                        expected = {"ok": {"now": now, "expired": expired}}
                        history.append(request)

                actual = queue.apply(request)
                self.assertEqual(actual, expected)
                if "error" in expected:
                    now, next_id, timers, history = old
                self.assertEqual(
                    queue.snapshot(),
                    {
                        "version": 1,
                        "capacity": 2,
                        "now": now,
                        "nextTimerId": next_id,
                        "timers": timers,
                        "history": history,
                    },
                )
            checked += 1
        self.assertEqual(checked, len(alphabet) ** 4)


def _wrap_method(method_name: str) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a ``TimerQueueTests`` method to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            getattr(TimerQueueTests(), method_name)()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all virtual deadline queue tests into a deterministic ``Suite``."""
    suite = Suite()
    for name, member in TimerQueueTests.__dict__.items():
        if name.startswith("test_") and callable(member):
            suite.add(f"TimerQueueTests.{name}", _wrap_method(name))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))

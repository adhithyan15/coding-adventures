"""Unit tests for ownership, bounds, transition atomicity, and snapshots."""

from __future__ import annotations

import json
import math
import sys
import unittest
from typing import Any

from os_architecture_simulator import (
    MAX_JSON_DEPTH,
    MAX_JSON_NODES,
    MAX_RUN_BUDGET,
    MAX_SAFE_TICK,
    MAX_STRING_UNITS,
    BatchMonitorProfile,
    Effect,
    Machine,
    MachineError,
    Stimulus,
    Transition,
)


class CounterProfile:
    """Tiny deterministic policy used to exercise machine ownership edges."""

    profile_id = "test-counter-v1"

    def initial_state(self) -> dict[str, int]:
        return {"count": 0}

    def transition(self, state: Any, tick: int, stimulus: Stimulus) -> Transition:
        state["count"] += 1
        return Transition(
            state,
            [Effect("counted", {"tick": tick, "kind": stimulus.kind})],
        )


class RaisingProfile(CounterProfile):
    def transition(self, state: Any, tick: int, stimulus: Stimulus) -> Transition:
        state["count"] = 99
        raise RuntimeError("profile rejected the step")


class InvalidEffectProfile(CounterProfile):
    def transition(self, state: Any, tick: int, stimulus: Stimulus) -> Transition:
        state["count"] += 1
        return Transition(state, [Effect("", {})])


class InvalidInitialProfile(CounterProfile):
    profile_id = "invalid-initial-v1"

    def initial_state(self) -> Any:
        return ("tuple",)


class EmptyIDProfile(CounterProfile):
    profile_id = ""


class NoopProfile:
    profile_id = "test-noop-v1"

    def __init__(self) -> None:
        self.transition_calls = 0

    def initial_state(self) -> None:
        return None

    def transition(self, state: Any, tick: int, stimulus: Stimulus) -> Transition:
        self.transition_calls += 1
        return Transition(state, [])


class GrowingStateProfile(NoopProfile):
    profile_id = "test-growing-state-v1"

    def transition(self, state: Any, tick: int, stimulus: Stimulus) -> Transition:
        self.transition_calls += 1
        return Transition([0] * (MAX_JSON_NODES - 6), [])


class LargeTextProfile(NoopProfile):
    profile_id = "test-large-text-v1"

    def initial_state(self) -> dict[str, list[str]]:
        return {"values": ["a" * 900_000] * 6}


class LargeInitialProfile(NoopProfile):
    profile_id = "test-large-state-v1"

    def __init__(self, length: int) -> None:
        super().__init__()
        self.length = length

    def initial_state(self) -> list[int]:
        return [0] * self.length


class NestedInitialProfile(NoopProfile):
    profile_id = "test-nested-state-v1"

    def __init__(self, depth: int) -> None:
        super().__init__()
        self.depth = depth

    def initial_state(self) -> Any:
        value: Any = None
        for _ in range(self.depth):
            value = [value]
        return value


class OversizedTransitionProfile(CounterProfile):
    def transition(self, state: Any, tick: int, stimulus: Stimulus) -> Transition:
        text = "x" * 900_000
        next_state = {"payload": [text] * 6}
        effects = [Effect("large", {"payload": [text] * 6})]
        return Transition(next_state, effects)


class CoreTests(unittest.TestCase):
    def test_step_matches_run_one_and_empty_queue_ticks(self) -> None:
        profile = CounterProfile()
        stepped = Machine(profile)
        run = Machine(profile)
        step_effects = stepped.step()
        run_effects = run.run(1)
        self.assertEqual(step_effects, run_effects)
        step_effects[0]["data"]["kind"] = "changed"
        self.assertEqual(stepped.events[0]["data"]["kind"], "clock.tick")
        queued_step = Machine(profile)
        queued_run = Machine(profile)
        queued_input = {"kind": "queued", "data": {"x": 1}}
        queued_step.inject(queued_input)
        queued_run.inject(queued_input)
        self.assertEqual(queued_step.step(), queued_run.run(1))
        self.assertEqual(stepped.tick, 1)
        self.assertEqual(stepped.state, {"count": 1})
        self.assertEqual(stepped.events[0]["kind"], "counted")

    def test_injection_is_fifo_and_returns_are_detached(self) -> None:
        machine = Machine(CounterProfile())
        source = {"kind": "first", "data": {"value": [1]}}
        machine.inject(source)
        source["data"]["value"].append(2)
        machine.inject(Stimulus("second", {}))
        self.assertEqual(machine.step()[0]["data"]["kind"], "first")
        state = machine.state
        state["count"] = 100
        events = machine.events
        events[0]["data"]["kind"] = "changed"
        snapshot = machine.snapshot()
        snapshot["history"][0]["data"]["value"] = [9]
        snapshot["pending"][0]["data"]["value"] = [8]
        self.assertEqual(machine.state, {"count": 1})
        self.assertEqual(machine.history[0]["data"]["value"], [1])
        self.assertEqual(machine.events[0]["data"]["kind"], "first")
        self.assertEqual(machine.pending[0]["kind"], "second")
        self.assertNotIn("value", machine.pending[0]["data"])

    def test_constructor_rejects_invalid_profile_id_and_initial_state(self) -> None:
        for profile in (EmptyIDProfile(), InvalidInitialProfile()):
            with (
                self.subTest(profile=type(profile).__name__),
                self.assertRaises(MachineError),
            ):
                Machine(profile)

    def test_run_budget_rejects_bool_float_negative_and_oversize(self) -> None:
        machine = Machine(CounterProfile())
        for value in (True, 1.0, -1, MAX_RUN_BUDGET + 1):
            with self.subTest(value=value), self.assertRaises(MachineError):
                machine.run(value)
        self.assertEqual(machine.tick, 0)
        self.assertEqual(machine.run(0), [])

    def test_tick_limit_rejects_without_consuming_input(self) -> None:
        machine = Machine(CounterProfile())
        machine.inject({"kind": "work", "data": {}})
        machine._tick = MAX_SAFE_TICK
        before = machine.snapshot()
        with self.assertRaisesRegex(MachineError, "tick limit"):
            machine.step()
        self.assertEqual(machine.snapshot(), before)

    def test_transition_exception_is_fail_atomic(self) -> None:
        machine = Machine(RaisingProfile())
        machine.inject({"kind": "work", "data": {}})
        before = machine.snapshot()
        with self.assertRaisesRegex(RuntimeError, "rejected"):
            machine.step()
        self.assertEqual(machine.snapshot(), before)
        self.assertEqual(machine.events, [])

    def test_invalid_profile_effect_is_fail_atomic(self) -> None:
        machine = Machine(InvalidEffectProfile())
        machine.inject({"kind": "work", "data": {}})
        before = machine.snapshot()
        with self.assertRaisesRegex(MachineError, "effect kind"):
            machine.step()
        self.assertEqual(machine.snapshot(), before)

    def test_candidate_state_and_all_effects_share_one_json_budget(self) -> None:
        machine = Machine(OversizedTransitionProfile())
        machine.inject({"kind": "work", "data": {}})
        before = machine.snapshot()
        with self.assertRaisesRegex(MachineError, "aggregate text"):
            machine.step()
        self.assertEqual(machine.snapshot(), before)

    def test_json_types_and_stimulus_shape_are_strict(self) -> None:
        machine = Machine(CounterProfile())
        valid = {"kind": "nested", "data": {"v": [None, True, 2, 2.5, "ok"]}}
        machine.inject(valid)
        machine.inject({"kind": "zero", "data": {"value": -0.0}})
        self.assertEqual(machine.pending[1]["data"]["value"], 0)
        for bad in (
            {"kind": "", "data": {}},
            {"kind": 1, "data": {}},
            {"kind": "x", "data": []},
            {"kind": "x", "data": {}, "extra": 1},
            {"kind": "x", "data": {1: "bad"}},
            {"kind": "x", "data": {"nan": math.nan}},
            {"kind": "x", "data": {"inf": math.inf}},
            {"kind": "x", "data": {"tuple": (1, 2)}},
            {"kind": "x", "data": {"object": object()}},
        ):
            with self.subTest(bad=type(bad).__name__), self.assertRaises(MachineError):
                machine.inject(bad)
        self.assertEqual(len(machine.pending), 2)

    def test_json_depth_node_and_string_boundaries(self) -> None:
        machine = Machine(CounterProfile())
        allowed = "x"
        for _ in range(MAX_JSON_DEPTH - 4):
            allowed = [allowed]
        machine.inject({"kind": "depth", "data": {"value": allowed}})
        too_deep = [allowed]
        with self.assertRaisesRegex(MachineError, "depth"):
            machine.inject({"kind": "depth", "data": {"value": too_deep}})
        with self.assertRaisesRegex(MachineError, "node count"):
            machine.inject({"kind": "nodes", "data": {"value": [0] * MAX_JSON_NODES}})
        boundary = "😀" * (MAX_STRING_UNITS // 2)
        machine.inject({"kind": "string", "data": {"value": boundary}})
        with self.assertRaisesRegex(MachineError, "maximum length"):
            machine.inject({"kind": "string", "data": {"value": boundary + "😀"}})
        self.assertEqual(len(machine.pending), 2)

    def test_aggregate_text_and_key_limits_are_checked(self) -> None:
        machine = Machine(CounterProfile())
        text = "a" * 900_000
        data = {f"field{index}": text for index in range(12)}
        with self.assertRaisesRegex(MachineError, "aggregate text"):
            machine.inject({"kind": "text", "data": data})
        long_key = "k" * (MAX_STRING_UNITS + 1)
        with self.assertRaisesRegex(MachineError, "key exceeds"):
            machine.inject({"kind": "key", "data": {long_key: 1}})
        self.assertEqual(machine.pending, [])

    def test_snapshot_restores_pending_and_replayed_history(self) -> None:
        profile = BatchMonitorProfile()
        machine = Machine(profile)
        machine.inject(
            {"kind": "job.submit", "data": {"id": "one", "serviceTicks": "1"}}
        )
        machine.step()
        machine.inject(
            {"kind": "job.submit", "data": {"id": "two", "serviceTicks": "1"}}
        )
        saved = machine.serialize()
        restored = Machine.restore(profile, saved)
        replayed = Machine.replay(profile, machine.history)
        self.assertEqual(restored.snapshot(), machine.snapshot())
        self.assertEqual(replayed.tick, machine.tick)
        self.assertEqual(replayed.state, machine.state)
        self.assertEqual(len(replayed.pending), 0)
        restored.run(4)
        machine.run(4)
        self.assertEqual(restored.serialize(), machine.serialize())

    def test_restore_rejects_corruption_and_duplicate_keys(self) -> None:
        profile = CounterProfile()
        machine = Machine(profile)
        machine.step()
        valid = machine.snapshot()
        invalids = []
        wrong_tick = dict(valid)
        wrong_tick["tick"] = 5
        invalids.append(wrong_tick)
        wrong_state = dict(valid)
        wrong_state["state"] = {"count": 9}
        invalids.append(wrong_state)
        wrong_profile = dict(valid)
        wrong_profile["profile"] = "other"
        invalids.append(wrong_profile)
        missing = dict(valid)
        del missing["pending"]
        invalids.append(missing)
        for snapshot in invalids:
            with self.subTest(snapshot=snapshot), self.assertRaises(MachineError):
                Machine.restore(profile, json.dumps(snapshot))
        duplicate = '{"schemaVersion":1,"schemaVersion":1}'
        with self.assertRaisesRegex(MachineError, "duplicate"):
            Machine.restore(profile, duplicate)
        with self.assertRaises(MachineError):
            Machine.restore(profile, "{not-json")

    def test_binary64_integer_magnitude_preserves_integer_and_boolean_types(
        self,
    ) -> None:
        maximum = int(sys.float_info.max)
        machine = Machine(CounterProfile())
        machine.inject(
            {
                "kind": "numbers",
                "data": {"positive": maximum, "negative": -maximum, "flag": True},
            }
        )
        data = machine.pending[0]["data"]
        self.assertIs(type(data["positive"]), int)
        self.assertIs(type(data["negative"]), int)
        self.assertIs(type(data["flag"]), bool)
        encoded = machine.serialize()
        restored = Machine.restore(CounterProfile(), encoded)
        restored_data = restored.pending[0]["data"]
        self.assertEqual(restored_data["positive"], maximum)
        self.assertIs(type(restored_data["positive"]), int)
        for value in (maximum + 1, -maximum - 1):
            with (
                self.subTest(sign=value > 0),
                self.assertRaisesRegex(MachineError, "binary64 magnitude"),
            ):
                machine.inject({"kind": "too-large", "data": {"n": value}})
        self.assertEqual(len(machine.pending), 1)

    def test_snapshot_envelope_depth_limits_initial_state_and_queue_atomically(
        self,
    ) -> None:
        allowed_state = Machine(NestedInitialProfile(MAX_JSON_DEPTH - 1))
        self.assertTrue(allowed_state.serialize())
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON depth"
        ):
            Machine(NestedInitialProfile(MAX_JSON_DEPTH))

        machine = Machine(NoopProfile())
        allowed = "x"
        for _ in range(MAX_JSON_DEPTH - 4):
            allowed = [allowed]
        machine.inject({"kind": "nested", "data": {"value": allowed}})
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON depth"
        ):
            machine.inject({"kind": "nested", "data": {"value": [allowed]}})
        self.assertEqual(len(machine.pending), 1)

    def test_snapshot_aggregate_text_rejects_injection_and_restore_atomically(
        self,
    ) -> None:
        profile = LargeTextProfile()
        machine = Machine(profile)
        payload = {f"field{index}": "b" * 900_000 for index in range(6)}
        with self.assertRaisesRegex(MachineError, "snapshot exceeds aggregate text"):
            machine.inject({"kind": "text", "data": payload})
        self.assertEqual(machine.pending, [])
        self.assertEqual(machine.tick, 0)

        oversized = machine.snapshot()
        oversized["pending"].append({"kind": "text", "data": payload})
        profile.transition_calls = 0
        with self.assertRaisesRegex(MachineError, "snapshot exceeds aggregate text"):
            Machine.restore(profile, json.dumps(oversized))
        self.assertEqual(profile.transition_calls, 0)

    def test_snapshot_envelope_node_boundary_for_state_and_pending_restore(
        self,
    ) -> None:
        max_state_items = MAX_JSON_NODES - 7
        profile = LargeInitialProfile(max_state_items)
        machine = Machine(profile)
        snapshot = machine.snapshot()
        restored = Machine.restore(profile, json.dumps(snapshot))
        self.assertEqual(len(restored.state), max_state_items)
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON node count"
        ):
            Machine(LargeInitialProfile(max_state_items + 1))
        over_state = {
            "schemaVersion": 1,
            "profile": profile.profile_id,
            "tick": 0,
            "state": [0] * (max_state_items + 1),
            "pending": [],
            "history": [],
        }
        profile.transition_calls = 0
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON node count"
        ):
            Machine.restore(profile, json.dumps(over_state))
        self.assertEqual(profile.transition_calls, 0)

        queue_profile = NoopProfile()
        queued = Machine(queue_profile)
        max_inputs = (MAX_JSON_NODES - 7) // 3
        stimulus = {"kind": "x", "data": {}}
        for _ in range(max_inputs):
            queued.inject(stimulus)
        encoded = queued.serialize()
        queued_restored = Machine.restore(queue_profile, encoded)
        self.assertEqual(len(queued_restored.pending), max_inputs)
        before = len(queued.pending)
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON node count"
        ):
            queued.inject(stimulus)
        self.assertEqual(len(queued.pending), before)

        oversized = queued.snapshot()
        oversized["pending"].append(stimulus)
        queue_profile.transition_calls = 0
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON node count"
        ):
            Machine.restore(queue_profile, json.dumps(oversized))
        self.assertEqual(queue_profile.transition_calls, 0)

    def test_snapshot_envelope_state_growth_rejects_step_atomically(self) -> None:
        profile = GrowingStateProfile()
        machine = Machine(profile)
        machine.inject({"kind": "grow", "data": {}})
        before = machine.snapshot()
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON node count"
        ):
            machine.step()
        self.assertEqual(machine.snapshot(), before)
        self.assertEqual(machine.tick, 0)
        self.assertEqual(profile.transition_calls, 1)

    def test_snapshot_envelope_history_limit_rejects_step_atomically_and_restores(
        self,
    ) -> None:
        profile = NoopProfile()
        machine = Machine(profile)
        max_history = (MAX_JSON_NODES - 7) // 3
        machine.run(max_history)
        self.assertEqual(machine.tick, max_history)
        self.assertEqual(len(machine.history), max_history)
        encoded = machine.serialize()
        restored = Machine.restore(profile, encoded)
        self.assertEqual(restored.tick, max_history)
        self.assertEqual(len(restored.history), max_history)

        before = (machine.tick, machine.state, machine.history, machine.events)
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON node count"
        ):
            machine.step()
        after = (machine.tick, machine.state, machine.history, machine.events)
        self.assertEqual(after, before)

        oversized = machine.snapshot()
        oversized["history"].append({"kind": "clock.tick", "data": {}})
        oversized["tick"] = max_history + 1
        profile.transition_calls = 0
        with self.assertRaisesRegex(
            MachineError, "snapshot exceeds maximum JSON node count"
        ):
            Machine.restore(profile, json.dumps(oversized))
        self.assertEqual(profile.transition_calls, 0)


if __name__ == "__main__":
    unittest.main()

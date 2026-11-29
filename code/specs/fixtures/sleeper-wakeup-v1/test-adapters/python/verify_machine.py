"""Exercise the HOS04e cases through the published HOS03 Machine."""

from __future__ import annotations

import copy
import hashlib
import json
from decimal import Decimal
from pathlib import Path
from typing import Any
from unittest.mock import patch

from os_architecture_simulator import (
    Effect,
    JsonValue,
    Machine,
    MachineError,
    Stimulus,
    Transition,
)
from replay import EXPECTED_SHA256, same_json

from sleeper_wakeup_profile import SleeperWakeupProfile

PROFILE_ID = "process-sleeper-wakeup-v1"
STIMULUS_KIND = "sleeper.request"


class SleeperMachineProfile:
    """Test-only HOS03 projection over an HOS04e detached profile snapshot."""

    profile_id = PROFILE_ID

    def __init__(self, initial: object) -> None:
        if type(initial) is not dict or set(initial) != {"processTable", "timerQueue"}:
            raise AssertionError("HOS04e initial component pair has wrong shape")
        self._initial_state = SleeperWakeupProfile(
            initial["processTable"], initial["timerQueue"]
        ).snapshot()

    def initial_state(self) -> dict[str, Any]:
        return copy.deepcopy(self._initial_state)

    def transition(self, state: JsonValue, tick: int, stimulus: Stimulus) -> Transition:
        # Machine's tick is its own transition count. Never pass it as virtual time.
        _ = tick
        if stimulus.kind != STIMULUS_KIND or set(stimulus.data) != {"operation"}:
            raise ValueError("invalid sleeper Machine stimulus")
        operation = stimulus.data["operation"]

        profile = SleeperWakeupProfile.from_snapshot(state)
        result = profile.apply(operation)
        if set(result) == {"error", "unchanged"}:
            error = result["error"]
            if type(error) is not str or result["unchanged"] is not True:
                raise AssertionError("HOS04e returned a malformed rejection")
            return Transition(
                profile.snapshot(),
                [Effect("sleeper.rejected", {"error": error, "unchanged": True})],
            )
        if set(result) != {"ok"}:
            raise AssertionError("HOS04e returned an unknown result shape")
        response = result["ok"]
        if type(response) is not dict or set(response) != {"effects"}:
            raise AssertionError("HOS04e success response has wrong shape")
        raw_effects = response["effects"]
        if type(raw_effects) is not list:
            raise AssertionError("HOS04e effects must be a list")

        effects: list[Effect] = []
        for raw_effect in raw_effects:
            if type(raw_effect) is not dict or type(raw_effect.get("kind")) is not str:
                raise AssertionError("HOS04e effect has wrong shape")
            data = {key: value for key, value in raw_effect.items() if key != "kind"}
            effects.append(Effect(raw_effect["kind"], data))
        return Transition(profile.snapshot(), effects)


def machine_stimulus(operation: dict[str, Any]) -> dict[str, Any]:
    return {"kind": STIMULUS_KIND, "data": {"operation": operation}}


def expected_machine_events(
    expected: dict[str, Any], tick: int
) -> list[dict[str, Any]]:
    if expected["error"] is not None:
        effects = [
            {
                "kind": "sleeper.rejected",
                "data": {"error": expected["error"], "unchanged": True},
            }
        ]
    else:
        effects = [
            {
                "kind": effect["kind"],
                "data": {key: value for key, value in effect.items() if key != "kind"},
            }
            for effect in expected["effects"]
        ]
    return [
        {
            "tick": tick,
            "profile": PROFILE_ID,
            "kind": effect["kind"],
            "data": effect["data"],
        }
        for effect in effects
    ]


def machine_for_case(case: dict[str, Any]) -> tuple[SleeperMachineProfile, Machine]:
    profile = SleeperMachineProfile(case["initial"])
    machine = Machine(profile)
    for operation in case["operations"]:
        machine.inject(machine_stimulus(operation))
    return profile, machine


def verify_case(case: dict[str, Any]) -> None:
    _, machine = machine_for_case(case)
    accumulated_events: list[dict[str, Any]] = []
    operations = case["operations"]
    for index, expected in enumerate(case["expectedSteps"], start=1):
        step_events = machine.step() if index % 2 else machine.run(1)
        expected_events = expected_machine_events(expected, index)
        same_json(
            step_events, expected_events, f"{case['id']} Machine step {index} events"
        )
        accumulated_events.extend(expected_events)
        same_json(
            machine.state,
            expected["snapshot"],
            f"{case['id']} Machine step {index} state",
        )
        if machine.tick != index:
            raise AssertionError(
                f"{case['id']} Machine tick {machine.tick}, want {index}"
            )
        same_json(
            machine.history,
            [machine_stimulus(operation) for operation in operations[:index]],
            f"{case['id']} Machine history {index}",
        )
        if len(machine.pending) != len(operations) - index:
            raise AssertionError(
                f"{case['id']} Machine pending length changed incorrectly"
            )
    same_json(machine.events, accumulated_events, f"{case['id']} Machine full trace")


def verify_pending_machine_restore(case: dict[str, Any]) -> None:
    if case["id"] != "explicit-time-restore-continuation":
        raise AssertionError("pending restore case identity changed")
    profile, machine = machine_for_case(case)
    prefix = 2
    prefix_events = machine.run(prefix)
    expected_prefix = [
        event
        for index, expected in enumerate(case["expectedSteps"][:prefix], start=1)
        for event in expected_machine_events(expected, index)
    ]
    same_json(prefix_events, expected_prefix, "pending restore prefix events")

    before = machine.snapshot()
    state = before["state"]
    current = state["current"]
    queue = current["timerQueue"]
    if (
        machine.tick != prefix
        or len(machine.pending) != 3
        or len(machine.history) != prefix
        or queue["now"] != 0
        or len(queue["timers"]) != 1
        or queue["timers"][0]["deadline"] != 3
    ):
        raise AssertionError(
            "checkpoint lacks one pending timer and three Machine inputs"
        )
    same_json(
        machine.pending,
        [machine_stimulus(operation) for operation in case["operations"][prefix:]],
        "pending restore suffix queue",
    )

    restored = Machine.restore(profile, machine.serialize())
    same_json(restored.snapshot(), before, "restored pending Machine snapshot")
    same_json(restored.events, machine.events, "restored Machine prefix trace")
    for index in range(prefix, len(case["operations"])):
        expected = case["expectedSteps"][index]
        actual_events = restored.step()
        same_json(
            actual_events,
            expected_machine_events(expected, index + 1),
            f"restored Machine suffix step {index + 1}",
        )
        same_json(
            restored.state,
            expected["snapshot"],
            f"restored Machine suffix state {index + 1}",
        )
    same_json(
        restored.snapshot(), machine_after_case(case), "restored Machine final snapshot"
    )
    same_json(
        restored.events, machine_events_for_case(case), "restored Machine final trace"
    )


def machine_after_case(case: dict[str, Any]) -> dict[str, Any]:
    profile = SleeperMachineProfile(case["initial"])
    machine = Machine(profile)
    for operation in case["operations"]:
        machine.inject(machine_stimulus(operation))
    machine.run(len(case["operations"]))
    return machine.snapshot()


def machine_events_for_case(case: dict[str, Any]) -> list[dict[str, Any]]:
    return [
        event
        for tick, expected in enumerate(case["expectedSteps"], start=1)
        for event in expected_machine_events(expected, tick)
    ]


def verify_invalid_machine_inputs(initial: dict[str, Any]) -> int:
    machine = Machine(SleeperMachineProfile(initial))
    before = machine.snapshot()
    invalid = [
        {"kind": 7, "data": {}},
        {"kind": STIMULUS_KIND, "data": []},
    ]
    for stimulus in invalid:
        try:
            machine.inject(stimulus)  # type: ignore[arg-type]
        except MachineError:
            pass
        else:
            raise AssertionError("malformed Machine input was queued")
        same_json(
            machine.snapshot(), before, "invalid Machine input changed the snapshot"
        )
        if machine.tick != 0 or machine.events or machine.pending or machine.history:
            raise AssertionError("invalid Machine input changed tick, trace, or queues")
    return len(invalid)


def verify_unexpected_transition_failure(
    initial: dict[str, Any], operation: dict[str, Any], expected: dict[str, Any]
) -> None:
    profile = SleeperMachineProfile(initial)
    machine = Machine(profile)
    stimulus = machine_stimulus(operation)
    machine.inject(stimulus)
    before = machine.snapshot()

    with patch.object(
        SleeperWakeupProfile, "apply", side_effect=RuntimeError("injected failure")
    ):
        try:
            machine.step()
        except RuntimeError as error:
            if str(error) != "injected failure":
                raise
        else:
            raise AssertionError(
                "unexpected HOS04e error did not escape the transition"
            )

    same_json(
        machine.snapshot(), before, "unexpected transition failure committed state"
    )
    same_json(
        machine.pending,
        [stimulus],
        "unexpected transition failure consumed pending input",
    )
    if machine.tick != 0 or machine.history or machine.events:
        raise AssertionError(
            "unexpected transition failure changed Machine bookkeeping"
        )

    # Removing the one-shot failure lets the same queued request retry once.
    retry_events = machine.step()
    same_json(retry_events, expected_machine_events(expected, 1), "retry event")
    same_json(machine.state, expected["snapshot"], "retry state")
    if machine.tick != 1 or machine.pending or len(machine.history) != 1:
        raise AssertionError(
            "retry after unexpected failure did not consume exactly once"
        )


def _assert_machine_numbers_are_supported(value: object, path: str = "$") -> None:
    if type(value) is Decimal:
        raise AssertionError(
            f"Machine adapter fixture contains Decimal token at {path}"
        )
    if type(value) is list:
        for index, item in enumerate(value):
            _assert_machine_numbers_are_supported(item, f"{path}[{index}]")
    elif type(value) is dict:
        for key, item in value.items():
            _assert_machine_numbers_are_supported(item, f"{path}.{key}")


def run() -> None:
    fixture_dir = Path(__file__).resolve().parents[2]
    raw = (fixture_dir / "cases.json").read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    if digest != EXPECTED_SHA256:
        raise AssertionError(f"fixture digest changed: {digest}")
    fixture = json.loads(
        raw,
        parse_float=Decimal,
        parse_constant=lambda value: (_ for _ in ()).throw(ValueError(value)),
    )
    if fixture["schemaVersion"] != 1 or len(fixture["cases"]) != 4:
        raise AssertionError("HOS04e fixture version/case count changed")
    if sum(len(case["operations"]) for case in fixture["cases"]) != 17:
        raise AssertionError("HOS04e fixture operation count changed")
    if len(fixture["invalidSnapshots"]) != 3:
        raise AssertionError("HOS04e invalid snapshot count changed")
    _assert_machine_numbers_are_supported(fixture["cases"])

    semantic_rejections = 0
    total_operations = 0
    for case in fixture["cases"]:
        verify_case(case)
        semantic_rejections += sum(
            step["error"] is not None for step in case["expectedSteps"]
        )
        total_operations += len(case["operations"])

    continuation = next(
        case
        for case in fixture["cases"]
        if case["id"] == "explicit-time-restore-continuation"
    )
    verify_pending_machine_restore(continuation)
    invalid_inputs = verify_invalid_machine_inputs(fixture["cases"][0]["initial"])
    verify_unexpected_transition_failure(
        fixture["cases"][0]["initial"],
        fixture["cases"][0]["operations"][0],
        fixture["cases"][0]["expectedSteps"][0],
    )

    print(
        "HOS04e HOS03 Machine adapter passed: "
        f"{len(fixture['cases'])} cases, {total_operations} transitions, "
        f"{semantic_rejections} consumed semantic rejections, "
        "one pending-timer Machine restore, "
        f"{invalid_inputs} rejected outer inputs, one unexpected-failure retry"
    )


if __name__ == "__main__":
    run()

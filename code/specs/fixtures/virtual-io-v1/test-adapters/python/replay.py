"""Replay the shared virtual-I/O cases through the native Python HOS03 Machine."""

from __future__ import annotations

import importlib
import json
import sys
from pathlib import Path
from typing import Any

from virtual_io_profiles import (
    VirtualCompletionProfile,
    VirtualReadinessProfile,
)

REPOSITORY = Path(__file__).resolve().parents[6]
PYTHON_MACHINE_SOURCE = (
    REPOSITORY / "code/packages/python/os-architecture-simulator/src"
)
sys.path.insert(0, str(PYTHON_MACHINE_SOURCE))
_machine_api = importlib.import_module("os_architecture_simulator")
Effect = _machine_api.Effect
Machine = _machine_api.Machine
Stimulus = _machine_api.Stimulus
Transition = _machine_api.Transition

FIXTURE = Path(__file__).resolve().parents[2] / "cases.json"


class _MachineProfile:
    """Translate the package's immutable policy records into HOS03 JSON values."""

    def __init__(self, policy: Any) -> None:
        self.policy = policy
        self.profile_id = policy.profile_id

    def initial_state(self) -> object:
        return self.policy.initial_state().to_json()

    def transition(self, state: object, tick: int, stimulus: Stimulus) -> Transition:
        _ = tick
        current = self.policy.state_from_json(state)
        reduction = self.policy.apply(current, stimulus.kind, stimulus.data)
        effects = [Effect(item.kind, item.to_json()) for item in reduction.effects]
        return Transition(reduction.state.to_json(), effects)


def _canonical(value: object) -> str:
    return json.dumps(value, ensure_ascii=True, sort_keys=True, separators=(",", ":"))


def _verify_case(case: dict[str, Any], policy: Any) -> None:
    if case.get("profile") != policy.profile_id:
        raise AssertionError("case/profile mismatch")
    stimuli = case.get("stimuli")
    budgets = case.get("budgets")
    if type(stimuli) is not list or type(budgets) is not list:
        raise AssertionError(f"{policy.profile_id}: malformed case arrays")
    if sum(budgets) != len(stimuli) or len(stimuli) != case.get("expectedTick"):
        raise AssertionError(f"{policy.profile_id}: budgets do not cover stimuli")
    split = case.get("restoreAfterBudget")
    if type(split) is not int or not 1 <= split < len(budgets):
        raise AssertionError(f"{policy.profile_id}: restore split must have a suffix")

    profile = _MachineProfile(policy)
    uninterrupted = Machine(profile)
    for stimulus in stimuli:
        uninterrupted.inject(stimulus)
    for budget in budgets[:split]:
        uninterrupted.run(budget)

    restored = Machine.restore(profile, uninterrupted.serialize())
    if not restored.pending:
        raise AssertionError(
            f"{policy.profile_id}: restore checkpoint has no queued suffix"
        )
    for budget in budgets[split:]:
        uninterrupted.run(budget)
        restored.run(budget)

    if uninterrupted.tick != case["expectedTick"]:
        raise AssertionError(f"{policy.profile_id}: wrong logical tick")
    if _canonical(uninterrupted.state) != _canonical(case["expectedState"]):
        raise AssertionError(f"{policy.profile_id}: final state mismatch")
    if _canonical(uninterrupted.events) != _canonical(case["expectedEffects"]):
        raise AssertionError(f"{policy.profile_id}: effect trace mismatch")
    if uninterrupted.serialize() != restored.serialize():
        raise AssertionError(f"{policy.profile_id}: restored suffix differs")


def _verify_idle_machine_ticks(policy: Any) -> None:
    """Empty virtual ticks advance Machine history without profile effects."""
    profile = _MachineProfile(policy)
    machine = Machine(profile)
    initial_state = machine.state

    if machine.step() != [] or machine.tick != 1 or machine.state != initial_state:
        raise AssertionError(f"{policy.profile_id}: empty step changed virtual state")
    if machine.events or machine.history != [{"kind": "clock.tick", "data": {}}]:
        raise AssertionError(f"{policy.profile_id}: empty step history/effects differ")

    restored = Machine.restore(profile, machine.serialize())
    if restored.tick != 1 or restored.state != initial_state or restored.events:
        raise AssertionError(f"{policy.profile_id}: empty-tick restore differs")
    if restored.run(1) != [] or restored.tick != 2 or restored.state != initial_state:
        raise AssertionError(f"{policy.profile_id}: run(1) did not idle-tick")
    if restored.events or restored.history != [
        {"kind": "clock.tick", "data": {}},
        {"kind": "clock.tick", "data": {}},
    ]:
        raise AssertionError(f"{policy.profile_id}: idle run history/effects differ")

    queued = Machine(profile)
    if policy.profile_id == "virtual-readiness-v1":
        queued.inject(
            {
                "kind": "descriptor.open",
                "data": {"id": "idle", "interest": ["read"], "writable": False},
            }
        )
    else:
        queued.inject({"kind": "descriptor.open", "data": {"id": "idle"}})
    queued.run(1)
    state_after_queue = queued.state
    prior_events = queued.events
    if queued.run(1) != [] or queued.tick != 2 or queued.state != state_after_queue:
        raise AssertionError(f"{policy.profile_id}: drained queue did not idle-tick")
    if queued.events != prior_events or queued.history[-1] != {
        "kind": "clock.tick",
        "data": {},
    }:
        raise AssertionError(f"{policy.profile_id}: drained queue tick differed")

    malformed = Machine(profile)
    malformed.inject({"kind": "clock.tick", "data": {"unexpected": True}})
    before = malformed.serialize()
    try:
        malformed.step()
    except ValueError:
        pass
    else:
        raise AssertionError(f"{policy.profile_id}: nonempty clock.tick was accepted")
    if malformed.serialize() != before:
        raise AssertionError(
            f"{policy.profile_id}: malformed clock.tick was not atomic"
        )


def main() -> int:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    if type(fixture) is not dict or fixture.get("schemaVersion") != 1:
        raise AssertionError("unsupported virtual-I/O fixture schema")
    cases = fixture.get("cases")
    if type(cases) is not list or len(cases) != 2:
        raise AssertionError("expected exactly two virtual-I/O profile cases")
    policies = {
        profile.profile_id: profile
        for profile in (VirtualReadinessProfile(), VirtualCompletionProfile())
    }
    observed: set[str] = set()
    for case in cases:
        if type(case) is not dict or type(case.get("profile")) is not str:
            raise AssertionError("malformed virtual-I/O case")
        profile_id = case["profile"]
        if profile_id not in policies or profile_id in observed:
            raise AssertionError(f"unknown or duplicate profile: {profile_id}")
        observed.add(profile_id)
        _verify_case(case, policies[profile_id])
        _verify_idle_machine_ticks(policies[profile_id])
    if observed != set(policies):
        raise AssertionError("fixture is missing a virtual-I/O profile")
    print("verified 2 native Python virtual-I/O profile cases with restore suffix")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

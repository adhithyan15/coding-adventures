"""Exercise the reusable Python machine against the canonical shared fixture."""

from __future__ import annotations

import json
import sys
from pathlib import Path

REPOSITORY = Path(__file__).resolve().parents[6]
PACKAGE = REPOSITORY / "code/packages/python/os-architecture-simulator"
sys.path.insert(0, str(PACKAGE / "src"))

from os_architecture_simulator import (  # noqa: E402
    BatchMonitorProfile,
    Machine,
    ProtectedMessageSchedulerProfile,
)

FIXTURE = Path(__file__).resolve().parents[2] / "profiles.json"


def _canonical(value: object) -> str:
    return json.dumps(value, ensure_ascii=True, sort_keys=True, separators=(",", ":"))


def main() -> int:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    profiles = {
        profile.profile_id: profile
        for profile in (
            BatchMonitorProfile(),
            ProtectedMessageSchedulerProfile(),
        )
    }
    if fixture.get("schemaVersion") != 1 or not isinstance(fixture.get("cases"), list):
        raise AssertionError("unexpected HOS03 fixture envelope")
    for case in fixture["cases"]:
        profile = profiles.get(case["profile"])
        if profile is None:
            raise AssertionError(f"unknown profile: {case['profile']}")
        machine = Machine(profile)
        for stimulus in case["stimuli"]:
            machine.inject(stimulus)
        for budget in case["budgets"]:
            machine.run(budget)
        if machine.tick != case["expectedTick"]:
            raise AssertionError(f"{case['profile']}: wrong tick {machine.tick}")
        if _canonical(machine.state) != _canonical(case["expectedState"]):
            raise AssertionError(f"{case['profile']}: state mismatch")
        if _canonical(machine.events) != _canonical(case["expectedEffects"]):
            raise AssertionError(f"{case['profile']}: effects mismatch")

        encoded = machine.serialize()
        restored = Machine.restore(profile, encoded)
        replayed = Machine.replay(profile, machine.history)
        if restored.serialize() != encoded or replayed.serialize() != encoded:
            raise AssertionError(f"{case['profile']}: restore/replay mismatch")
        restored.run(3)
        replayed.run(3)
        if restored.serialize() != replayed.serialize():
            raise AssertionError(f"{case['profile']}: continuation mismatch")
    print(f"verified {len(fixture['cases'])} canonical HOS03 Python profile cases")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

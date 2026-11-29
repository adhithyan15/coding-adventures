"""Direct policy tests beyond the two shared HOS03 fixture trajectories."""

from __future__ import annotations

import unittest

from os_architecture_simulator import (
    BatchMonitorProfile,
    Machine,
    ProtectedMessageSchedulerProfile,
)


class ProfileTests(unittest.TestCase):
    def test_batch_duplicate_and_unsupported_inputs(self) -> None:
        machine = Machine(BatchMonitorProfile())
        machine.inject({"kind": "job.submit", "data": {"id": "j", "serviceTicks": 1}})
        machine.step()
        machine.inject({"kind": "job.submit", "data": {"id": "j", "serviceTicks": 2}})
        rejected = machine.step()
        self.assertEqual(rejected[0]["kind"], "job.rejected")
        machine.inject(
            {
                "kind": "job.submit",
                "data": {"id": "bad", "serviceTicks": "2.5"},
            }
        )
        self.assertEqual(machine.step()[0]["kind"], "job.rejected")
        machine.inject(
            {"kind": "job.submit", "data": {"id": "trimmed", "serviceTicks": " 1 "}}
        )
        self.assertEqual(machine.step()[0]["kind"], "job.accepted")
        machine.inject({"kind": "unknown", "data": {}})
        ignored = machine.step()
        self.assertEqual(ignored[0]["kind"], "stimulus.ignored")
        self.assertEqual(ignored[0]["data"]["kind"], "unknown")

    def test_scheduler_rejects_duplicate_and_delivers_in_fifo_order(self) -> None:
        machine = Machine(ProtectedMessageSchedulerProfile())
        machine.inject({"kind": "task.create", "data": {"id": "worker", "quantum": 1}})
        machine.step()
        machine.inject({"kind": "task.create", "data": {"id": "worker", "quantum": 2}})
        self.assertEqual(machine.step()[0]["kind"], "task.rejected")
        machine.inject(
            {
                "kind": "message.send",
                "data": {"to": "worker", "capability": "cap:worker", "body": "a"},
            }
        )
        machine.step()
        machine.inject(
            {
                "kind": "message.send",
                "data": {"to": "worker", "capability": "cap:worker", "body": "b"},
            }
        )
        machine.step()
        machine.step()
        self.assertEqual(machine.state["messages"], [{"to": "worker", "body": "b"}])

    def test_scheduler_empty_and_unsupported_stimuli(self) -> None:
        machine = Machine(ProtectedMessageSchedulerProfile())
        self.assertEqual(machine.step(), [])
        machine.inject({"kind": "invalid", "data": {}})
        effect = machine.step()[0]
        self.assertEqual(effect["kind"], "stimulus.ignored")
        self.assertEqual(effect["data"]["kind"], "invalid")


if __name__ == "__main__":
    unittest.main()

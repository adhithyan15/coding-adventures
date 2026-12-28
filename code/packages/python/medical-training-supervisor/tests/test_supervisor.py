"""Owned collaborators record transaction ordering; no host process is launched."""

import unittest
from dataclasses import dataclass

from medical_training_supervisor import LaunchSnapshot, supervise


@dataclass(frozen=True)
class Epoch:
    qualification_sha256: str = "a" * 64


@dataclass(frozen=True)
class Identity:
    pid: int = 37
    start_ticks: str = "901"
    command: tuple = ("reader", "train")
    state: str = "S"


class Lease:
    def __init__(self, owner, name):
        self.owner, self.name = owner, name

    def __enter__(self):
        self.owner.events.append("enter:" + self.name)
        return self

    def __exit__(self, *_):
        self.owner.events.append("exit:" + self.name)


class Scenario:
    def __init__(self, first="queued_worker_busy", second="eligible_new"):
        self.events, self.decisions, self.calls = [], [first, second], []
        self.snapshot = LaunchSnapshot(None, "version-7")
        self.failure = self.complete = self.busy = False
        self.error = None
        self.identity_value = Identity()
        self.epoch, self.log, self.probe = Epoch(), object(), object()
        self.published = None
        self.shared = Lease(self, "worker")

    def fail(self, point):
        self.events.append(point)
        if self.error == point:
            raise RuntimeError(point)

    def authorize(self):
        self.fail("authorize")
        return self.epoch

    def read_launch(self):
        self.fail("read")
        return self.snapshot

    def failure_present(self):
        return self.failure

    def pipeline_complete(self):
        return self.complete

    def decide(self, epoch, command, prior, probe, **flags):
        self.events.append("decide")
        self.calls.append((epoch, command, prior, probe, flags))
        return self.decisions[len(self.calls) - 1]

    def worker(self):
        self.fail("worker")
        if self.busy:
            raise BlockingIOError("owned busy control")
        return self.shared

    def free_bytes(self):
        self.fail("storage")
        return 5000

    def spawn_blocked(self, command, lease, log, qualification, *, launch_mode):
        self.fail("spawn")
        assert (command, lease, log, qualification) == (
            Identity().command,
            self.shared,
            self.log,
            self.epoch.qualification_sha256,
        )
        self.spawn_mode = launch_mode
        return self

    def identity(self):
        self.fail("identity")
        return self.identity_value

    def publish_launch(self, record, *, expected_version):
        self.fail("publish")
        assert expected_version == "version-7"
        self.published = record

    def release(self):
        self.fail("release")

    def abort_before_release(self):
        self.fail("abort")

    def run(self):
        return supervise(
            command=Identity().command,
            launch_decision=self.decide,
            authorize_epoch=self.authorize,
            records=self,
            process_probe=self.probe,
            run_lease=lambda: Lease(self, "run"),
            worker_lease=self.worker,
            storage_probe=self,
            scheduler=self,
            log_sink=self.log,
        )


class SupervisorTests(unittest.TestCase):
    def test_new_and_resume_publish_before_release_under_both_leases(self):
        for decision, status in [
            ("eligible_new", "launched"),
            ("eligible_resume_complete_checkpoint_only", "resumed"),
        ]:
            with self.subTest(decision=decision):
                s = Scenario(second=decision)
                result = s.run()
                self.assertEqual(result["status"], status)
                self.assertEqual(
                    s.events,
                    [
                        "authorize",
                        "enter:run",
                        "read",
                        "decide",
                        "worker",
                        "enter:worker",
                        "storage",
                        "decide",
                        "spawn",
                        "identity",
                        "publish",
                        "release",
                        "exit:worker",
                        "exit:run",
                    ],
                )
                self.assertEqual(
                    s.published,
                    {
                        "pid": 37,
                        "proc_start_ticks": "901",
                        "command": ["reader", "train"],
                        "qualification_sha256": "a" * 64,
                        "launch_mode": "fresh" if status == "launched" else "resume",
                    },
                )
                self.assertEqual(s.spawn_mode, s.published["launch_mode"])
                self.assertIs(s.calls[0][0], s.epoch)
                self.assertIs(s.calls[0][3], s.probe)
                self.assertEqual(
                    s.calls[0][4],
                    {
                        "failure_exists": False,
                        "training_complete": False,
                        "free_bytes": 0,
                        "shared_worker_available": False,
                    },
                )
                self.assertEqual(s.calls[1][4]["free_bytes"], 5000)
                self.assertTrue(s.calls[1][4]["shared_worker_available"])

    def test_existing_and_complete_never_acquire_shared_lease_or_spawn(self):
        for status in ["already_running", "training_complete"]:
            s = Scenario(first=status)
            s.failure = s.complete = True
            self.assertEqual(s.run()["status"], status)
            self.assertEqual(s.events, ["authorize", "enter:run", "read", "decide", "exit:run"])
            self.assertTrue(s.calls[0][4]["failure_exists"])
            self.assertTrue(s.calls[0][4]["training_complete"])

    def test_busy_worker_queues_and_releases_only_run_lease(self):
        s = Scenario()
        s.busy = True
        self.assertEqual(
            s.run(), {"status": "queued_worker_busy", "qualification_sha256": "a" * 64}
        )
        self.assertEqual(s.events[-2:], ["worker", "exit:run"])
        self.assertNotIn("spawn", s.events)

    def test_refused_storage_decision_unwinds_without_spawn(self):
        s = Scenario(second="insufficient_storage")
        self.assertEqual(s.run(), {"status": "insufficient_storage"})
        self.assertEqual(s.events[-2:], ["exit:worker", "exit:run"])
        self.assertNotIn("spawn", s.events)

    def test_wrong_snapshot_rejects_before_worker_acquisition(self):
        s = Scenario()
        s.snapshot = object()
        with self.assertRaisesRegex(ValueError, "snapshot"):
            s.run()
        self.assertEqual(s.events[-1], "exit:run")
        self.assertNotIn("worker", s.events)

    def test_identity_mismatch_and_zombie_abort_only_unreleased_child(self):
        for identity in [
            Identity(command=("other",)),
            Identity(state="Z"),
            Identity(state="X"),
            Identity(state="x"),
        ]:
            s = Scenario()
            s.identity_value = identity
            with self.assertRaisesRegex(ValueError, "identity"):
                s.run()
            self.assertEqual(s.events[-3:], ["abort", "exit:worker", "exit:run"])
            self.assertNotIn("publish", s.events)
            self.assertNotIn("release", s.events)

    def test_identity_cas_or_release_errors_abort_child_then_unwind(self):
        for point in ["identity", "publish", "release"]:
            s = Scenario()
            s.error = point
            with self.assertRaisesRegex(RuntimeError, point):
                s.run()
            self.assertEqual(s.events[-3:], ["abort", "exit:worker", "exit:run"])
            self.assertEqual(s.events.count("abort"), 1)
            if point != "release":
                self.assertNotIn("release", s.events)

    def test_authorization_read_storage_and_spawn_failures_preserve_ownership(self):
        for point in ["authorize", "read", "storage", "spawn"]:
            s = Scenario()
            s.error = point
            with self.assertRaisesRegex(RuntimeError, point):
                s.run()
            self.assertNotIn("abort", s.events)
            self.assertNotIn("release", s.events)
            if point == "authorize":
                self.assertEqual(s.events, ["authorize"])
            else:
                self.assertEqual(s.events[-1], "exit:run")


if __name__ == "__main__":
    unittest.main()

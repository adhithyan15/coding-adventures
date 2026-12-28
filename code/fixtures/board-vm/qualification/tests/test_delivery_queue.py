import os
import sqlite3
import subprocess
import sys
import unittest
from collections.abc import Iterator
from contextlib import closing, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from delivery_queue import (
    CompletionUnknown,
    DeliveryQueue,
    LoadSession,
    Reason,
    Receipt,
    SqliteOutbox,
    State,
    Target,
    Unavailable,
)

LAB = Path(__file__).resolve().parents[1]
RECEIVER_NAME = "fake_receive.exe" if os.name == "nt" else "fake_receive"
RECEIVER = Path(os.environ.get("BVM_FAKE_RECEIVER", LAB / "target/debug" / RECEIVER_NAME))
PICO = Target("lab-pico-01", "pico")
OTHER = Target("lab-pico-02", "pico")
# The independently checked Blink fixture from board-vm-host.
BLINK = bytes.fromhex(
    "42 56 4d 31 01 01 04 00 1a 12 0d 12 01 40 01 20 11 40 "
    "02 13 fa 00 40 10 20 10 40 02 13 fa 00 40 10 30 ec 00"
)
BLINK_CRC = 0xBAD6949E


class Route:
    def __init__(
        self,
        framing: str = "stream",
        peer: Target = PICO,
        online: bool = True,
        uncertain: bool = False,
        receipt: Receipt | None = None,
    ):
        self.framing = framing
        self.peer = peer
        self.online = online
        self.uncertain = uncertain
        self.receipt = receipt
        self.opened: list[Target] = []
        self.loaded: list[tuple[int, bytes]] = []

    @contextmanager
    def open_for_load(self, target: Target) -> Iterator[LoadSession]:
        self.opened.append(target)
        if not self.online:
            raise Unavailable
        yield self

    def load(self, program_id: int, module: bytes) -> Receipt:
        self.loaded.append((program_id, module))
        if self.receipt is not None:
            return self.receipt
        reply = subprocess.run(
            [RECEIVER, self.framing, str(program_id)],
            input=module,
            capture_output=True,
            check=True,
            timeout=5,
        )
        if self.uncertain:
            raise CompletionUnknown
        reported_id, length, crc = reply.stdout.split()
        return Receipt(int(reported_id), int(length), int(crc, 16))


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        scratch = TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.path = Path(scratch.name) / "jobs.sqlite"

    @contextmanager
    def reopen(self):
        with closing(sqlite3.connect(self.path)) as db:
            outbox = SqliteOutbox(db)
            yield outbox, DeliveryQueue(outbox, retry_ms=10)

    def test_offline_job_reopens_and_delivers_over_replacement_framing(self):
        stream = Route("stream")
        bluetooth = Route("gatt")
        with self.reopen() as (store, queue):
            queue.enqueue("initial", PICO, 5, BLINK)
            queue.deliver_once(PICO.unit, stream, 0)
            self.assertEqual(store.get("initial").state, State.DELIVERED_TO_RAM)
            original = queue.enqueue("offline", PICO, 6, BLINK)
            stream.online = False
            queue.deliver_once(PICO.unit, stream, 0)
            self.assertEqual(store.get("offline").reason, Reason.UNAVAILABLE)
        with self.reopen() as (store, queue):
            queue.deliver_once(PICO.unit, bluetooth, 9)
            self.assertEqual(bluetooth.opened, [])
            queue.deliver_once(PICO.unit, bluetooth, 10)
            delivered = store.get("offline")
            self.assertEqual(delivered.state, State.DELIVERED_TO_RAM)
            self.assertEqual(delivered.program, original.program)
            self.assertEqual(delivered.digest, original.digest)
        self.assertEqual(stream.loaded, [(5, BLINK)])
        self.assertEqual(bluetooth.loaded, [(6, BLINK)])
        self.assertEqual(bluetooth.opened, [PICO])

    def test_all_routes_return_the_same_checked_receipt(self):
        for framing in ("stream", "gatt", "packet"):
            with self.subTest(framing=framing):
                self.assertEqual(
                    Route(framing).load(5, BLINK), Receipt(5, 36, BLINK_CRC)
                )

    def test_wrong_unit_same_profile_never_receives_bytes(self):
        route = Route(peer=OTHER)
        with self.reopen() as (store, queue):
            queue.enqueue("first", PICO, 5, BLINK)
            queue.deliver_once(PICO.unit, route, 0)
            job = store.get("first")
            self.assertEqual((job.state, job.reason), (State.HELD, Reason.WRONG_TARGET))
        self.assertEqual(route.loaded, [])

    def test_lost_response_holds_this_unit_across_restart(self):
        failing = Route(uncertain=True)
        with self.reopen() as (store, queue):
            queue.enqueue("first", PICO, 5, BLINK)
            queue.enqueue("second", PICO, 6, BLINK)
            queue.enqueue("other", OTHER, 6, BLINK)
            queue.deliver_once(PICO.unit, failing, 0)
            job = store.get("first")
            self.assertEqual((job.state, job.reason), (State.HELD, Reason.UNKNOWN))
        replacement = Route("packet", peer=OTHER)
        with self.reopen() as (store, queue):
            queue.deliver_once(PICO.unit, replacement, 100)
            queue.deliver_once(OTHER.unit, replacement, 100)
            self.assertEqual(store.get("second").state, State.QUEUED)
            self.assertEqual(store.get("other").state, State.DELIVERED_TO_RAM)
        self.assertEqual(failing.loaded, [(5, BLINK)])
        self.assertEqual(replacement.opened, [OTHER])

    def test_worker_exit_after_receiver_ack_preserves_uncertainty(self):
        with self.reopen() as (_, queue):
            queue.enqueue("first", PICO, 5, BLINK)
        worker = """
import os
import sqlite3
import sys
from delivery_queue import DeliveryQueue, SqliteOutbox
from test_delivery_queue import PICO, Route

class Interrupted(Route):
    def load(self, program_id, module):
        super().load(program_id, module)
        os._exit(73)

db = sqlite3.connect(sys.argv[1])
DeliveryQueue(SqliteOutbox(db), retry_ms=10).deliver_once(PICO.unit, Interrupted(), 0)
"""
        result = subprocess.run(
            [sys.executable, "-c", worker, str(self.path)],
            env={
                **os.environ,
                "PYTHONPATH": os.pathsep.join((str(LAB), str(LAB / "tests"))),
            },
            check=False,
            timeout=10,
        )
        self.assertEqual(result.returncode, 73)
        route = Route("packet")
        with self.reopen() as (store, queue):
            self.assertEqual(store.get("first").state, State.SENDING)
            queue.deliver_once(PICO.unit, route, 100)
        self.assertEqual(route.opened, [])

    def test_duplicate_enqueue_and_bad_receipt(self):
        with self.reopen() as (store, queue):
            first = queue.enqueue("first", PICO, 5, BLINK)
            self.assertEqual(queue.enqueue("first", PICO, 5, BLINK), first)
            with self.assertRaises(ValueError):
                queue.enqueue("first", OTHER, 5, BLINK)
            queue.deliver_once(PICO.unit, Route(receipt=Receipt(5, 36, 0)), 0)
            held = store.get("first")
            self.assertEqual(
                (held.state, held.reason), (State.HELD, Reason.BAD_RECEIPT)
            )

    def test_second_worker_cannot_dispatch_a_claimed_job(self):
        with self.reopen() as (store, queue), self.reopen() as (_, competing_queue):
            queue.enqueue("first", PICO, 5, BLINK)
            other_worker = Route("packet")

            class Interleaved(Route):
                def load(self, program_id, module):
                    competing_queue.deliver_once(PICO.unit, other_worker, 0)
                    return super().load(program_id, module)

            queue.deliver_once(PICO.unit, Interleaved(), 0)
            self.assertEqual(store.get("first").state, State.DELIVERED_TO_RAM)
        self.assertEqual(other_worker.opened, [])


if __name__ == "__main__":
    unittest.main()

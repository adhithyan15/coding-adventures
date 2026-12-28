"""Connect the lab outbox to a real Board VM session over USB or BLE."""

import argparse
import os
import select
import sqlite3
import subprocess
import time
from contextlib import AbstractContextManager, closing, contextmanager
from pathlib import Path
from typing import Protocol
from zlib import crc32

from delivery_queue import (
    CompletionUnknown,
    DeliveryQueue,
    Receipt,
    SqliteOutbox,
    State,
    Target,
    Unavailable,
)

HERE = Path(__file__).resolve().parent
RECEIVER = Path(os.environ.get("BVM_ESP32_RECEIVER", HERE / "host/target/debug/board-vm-esp32-bench"))
PROFILE = "esp32-devkit-v1"
PROGRAM_ID = 7


class ClientIo(Protocol):
    def send(self, line: str) -> None: ...

    def receive(self, timeout: float) -> str: ...


class BenchHost(Protocol):
    def usb_present(self, address: str) -> bool: ...

    def open_client(
        self, route: str, address: str
    ) -> AbstractContextManager[ClientIo]: ...


class Session:
    def __init__(self, client: ClientIo, peer: Target):
        self.client = client
        self.peer = peer

    def load(self, program_id: int, module: bytes) -> Receipt:
        try:
            self.client.send(f"LOAD {program_id} {module.hex()}")
            tag, ident, size, digest = self.client.receive(20).split()
            if tag != "RECEIPT":
                raise ValueError("missing receipt")
            return Receipt(int(ident), int(size), int(digest, 16))
        except (OSError, EOFError, ValueError) as exc:
            raise CompletionUnknown from exc

    def blink(self, duration: int) -> None:
        self.client.send(f"BLINK {duration}")
        run = self.client.receive(8)
        stop = self.client.receive(duration + 10)
        if not run.startswith("RUN ") or stop != "STOP Stopped handles=0 ping=true":
            raise RuntimeError(f"unexpected Blink response {run!r}, {stop!r}")


class ProcessClient:
    def __init__(self, process: subprocess.Popen):
        self.process = process

    def send(self, line: str) -> None:
        self.process.stdin.write((line + "\n").encode("ascii"))
        self.process.stdin.flush()

    def receive(self, timeout: float) -> str:
        ready, _, _ = select.select([self.process.stdout], [], [], timeout)
        if not ready:
            raise TimeoutError("Board VM client timed out")
        line = self.process.stdout.readline()
        if not line:
            raise EOFError(f"Board VM client exited ({self.process.wait(timeout=4)})")
        result = line.decode("ascii").strip()
        print(result, flush=True)
        return result


class MacBenchHost:
    def usb_present(self, address: str) -> bool:
        return Path(address).exists()

    @contextmanager
    def open_client(self, route: str, address: str):
        process = subprocess.Popen(
            [RECEIVER, route, address],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            bufsize=0,
        )
        try:
            yield ProcessClient(process)
        finally:
            process.stdin.close()
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                process.terminate()
                process.wait(timeout=2)
            process.stdout.close()


class PhysicalProvider:
    def __init__(self, host: BenchHost, route: str, address: str):
        self.host = host
        self.route = route
        self.address = address
        self.after_session = None

    @contextmanager
    def open_for_load(self, target: Target):
        if self.route == "usb" and not self.host.usb_present(self.address):
            raise Unavailable("USB bridge absent")
        with self.host.open_client(self.route, self.address) as client:
            try:
                tag, unit, profile, boot, caps = client.receive(25).split()
                if tag != "READY" or int(caps) < 1:
                    raise ValueError("expected matching HELLO and CAPS")
                int(boot, 16)
            except (OSError, EOFError, ValueError) as exc:
                raise Unavailable(str(exc)) from exc
            session = Session(client, Target(unit, profile))
            yield session
            if self.after_session is not None:
                self.after_session(session)


def report(outbox: SqliteOutbox, job_id: str):
    job = outbox.get(job_id)
    print(
        f"JOB {job_id} {job.state} {job.reason or '-'} sha256={job.digest.hex()}",
        flush=True,
    )
    return job


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=["demo", "probe", "enqueue", "watch"])
    parser.add_argument("--route", choices=["usb", "ble"], default="usb")
    parser.add_argument("--usb", default="/dev/cu.usbserial-0001")
    parser.add_argument("--unit", required=True)
    parser.add_argument("--module", type=Path)
    parser.add_argument("--db", type=Path)
    parser.add_argument("--job", default="offline-blink")
    parser.add_argument("--blink-seconds", type=int, default=10, choices=range(0, 31))
    parser.add_argument("--wait-seconds", type=int, default=180)
    args = parser.parse_args()
    if args.command in ("demo", "enqueue") and args.module is None:
        parser.error("demo and enqueue require --module")
    if args.command in ("enqueue", "watch") and args.db is None:
        parser.error("enqueue and watch require --db")
    target = Target(args.unit, PROFILE)
    host = MacBenchHost()
    provider = PhysicalProvider(
        host, args.route, args.usb if args.route == "usb" else args.unit
    )
    if args.command in ("probe", "demo"):
        with provider.open_for_load(target) as session:
            if session.peer != target:
                raise RuntimeError(f"wrong unit {session.peer}")
            if args.command == "demo":
                module = args.module.read_bytes()
                receipt = session.load(PROGRAM_ID, module)
                if receipt != Receipt(PROGRAM_ID, len(module), crc32(module)):
                    raise RuntimeError("receipt mismatch")
                if args.blink_seconds:
                    session.blink(args.blink_seconds)
        return

    with closing(sqlite3.connect(args.db)) as db:
        outbox = SqliteOutbox(db)
        queue = DeliveryQueue(outbox, retry_ms=1500)
        if args.command == "enqueue":
            if host.usb_present(args.usb):
                raise RuntimeError("unplug the ESP32 before the offline enqueue")
            queue.enqueue(args.job, target, PROGRAM_ID, args.module.read_bytes())
            usb = PhysicalProvider(host, "usb", args.usb)
            queue.deliver_once(target.unit, usb, time.time_ns() // 1_000_000)
            job = report(outbox, args.job)
            if job.state != State.QUEUED:
                raise RuntimeError("expected a queued offline job")
            return
        if outbox.get(args.job) is None:
            raise RuntimeError("enqueue this job first")

        def observe_delivery(session):
            if outbox.get(args.job).state == State.DELIVERED_TO_RAM:
                report(outbox, args.job)
                if args.blink_seconds:
                    session.blink(args.blink_seconds)

        provider.after_session = observe_delivery
        deadline = time.monotonic() + args.wait_seconds
        while time.monotonic() < deadline:
            queue.deliver_once(target.unit, provider, time.time_ns() // 1_000_000)
            job = outbox.get(args.job)
            if job.state != State.QUEUED:
                if job.state != State.DELIVERED_TO_RAM:
                    report(outbox, args.job)
                    raise RuntimeError(f"delivery needs review: {job.state}")
                return
            time.sleep(1)
        report(outbox, args.job)
        raise TimeoutError("target never became available")


if __name__ == "__main__":
    main()

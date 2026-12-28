"""A fake Board VM board on the far side of a pseudo-terminal.

The real native transport opens, synchronises, times out and closes against
it::

    SDK -> Rust link -> /dev/ttys0NN (slave) <-> master <- this thread

The framing is implemented here independently (COBS + CRC16), so a bug in the
Rust encoder is not silently mirrored by the test double.  Each fault is a name
queued with ``inject``; the next request after start-up (or the next HELLO, for
``hello=True``) uses it.
"""

from __future__ import annotations

import os
import select
import struct
import threading
import tty

HELLO, CAPS_QUERY, RUN, PING, PONG = 0x01, 0x03, 0x08, 0x14, 0x15
IS_RESPONSE = 0x02
CAPABILITIES = ("gpio.open", "gpio.write", "gpio.read", "gpio.close")


def _crc16(data: bytes) -> int:
    crc = 0xFFFF
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021 if crc & 0x8000 else crc << 1) & 0xFFFF
    return crc


def _cobs_encode(data: bytes) -> bytes:
    out = bytearray()
    block = bytearray()
    for byte in data:
        if byte == 0:
            out += bytes([len(block) + 1]) + block
            block.clear()
        else:
            block.append(byte)
            if len(block) == 254:
                out += b"\xff" + block
                block.clear()
    out += bytes([len(block) + 1]) + block
    return bytes(out)


def _cobs_decode(data: bytes) -> bytes:
    out = bytearray()
    index = 0
    while index < len(data):
        code = data[index]
        out += data[index + 1 : index + code]
        index += code
        if code < 255 and index < len(data):
            out.append(0)
    return bytes(out)


def _uleb(value: int) -> bytes:
    out = bytearray()
    while True:
        byte, value = value & 0x7F, value >> 7
        out.append(byte | 0x80 if value else byte)
        if not value:
            return bytes(out)


def _string(text: str) -> bytes:
    return _uleb(len(text)) + text.encode()


def frame(kind: int, request_id: int, payload: bytes, flags: int = IS_RESPONSE) -> bytes:
    raw = struct.pack("<BBBH", 1, flags, kind, request_id) + _uleb(len(payload)) + payload
    return _cobs_encode(raw + struct.pack("<H", _crc16(raw))) + b"\x00"


def parse(wire: bytes) -> tuple[int, int, bytes]:
    raw = _cobs_decode(wire[:-1])
    _version, _flags, kind, request_id = struct.unpack("<BBBH", raw[:5])
    index = 5
    while raw[index] & 0x80:
        index += 1
    return kind, request_id, raw[index + 1 : -2]


def hello_ack(request_id: int, nonce: int) -> bytes:
    body = b"\x01" + _string("fake") + _string("fake-vm") + struct.pack("<IIH", nonce, 2, 512)
    return frame(0x02, request_id, body)


def _reply(kind: int, request_id: int, payload: bytes) -> bytes:
    if kind == HELLO:
        # min version, max version, host name (length byte), nonce
        start = 3 + payload[2]
        return hello_ack(request_id, struct.unpack("<I", payload[start : start + 4])[0])
    if kind == PING:
        return frame(PONG, request_id, b"")
    if kind == CAPS_QUERY:
        items = b"".join(
            struct.pack("<HBH", number, 1, 1) + _string(name)
            for number, name in enumerate(CAPABILITIES, 1)
        )
        header = _string("fake") + _string("fake-vm") + struct.pack("<IBBB", 1024, 8, 4, 1)
        return frame(0x04, request_id, header + _uleb(len(CAPABILITIES)) + items)
    if kind == RUN:
        body = struct.pack("<HBIIBB", 1, 0, 3, 1, 0, 0) + _uleb(0)
        return frame(0x09, request_id, body)
    return frame(kind, request_id, payload)  # PROGRAM_BEGIN/CHUNK/END echo


class PtyBoard:
    def __init__(self) -> None:
        self._master, self._slave = os.openpty()
        tty.setraw(self._slave)
        self.path = os.ttyname(self._slave)
        self.types: list[int] = []
        # Every fault actually put on the line, so a test can show that the
        # trouble it survived really happened: (name, bytes).
        self.emitted: list[tuple[str, int]] = []
        self.mute = False
        self._faults: list[tuple[str, bool]] = []
        self._previous = b""
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self._thread.start()

    def inject(self, fault: str, *, hello: bool = False) -> None:
        self._faults.append((fault, hello))

    def faults_pending(self) -> bool:
        return bool(self._faults)

    def unplug(self) -> None:
        """The cable is pulled: the master side goes away."""
        self._stop.set()
        self._thread.join()
        if self._master >= 0:
            os.close(self._master)
            self._master = -1

    def close(self) -> None:
        self.unplug()
        os.close(self._slave)

    def _serve(self) -> None:
        pending = b""
        while not self._stop.is_set():
            ready, _, _ = select.select([self._master], [], [], 0.02)
            if not ready:
                continue
            try:
                pending += os.read(self._master, 4096)
            except OSError:
                return
            while b"\x00" in pending:
                cut = pending.index(b"\x00") + 1
                wire, pending = pending[:cut], pending[cut:]
                self._handle(wire)

    def _take_fault(self, kind: int) -> str | None:
        for index, (fault, hello) in enumerate(self._faults):
            if hello == (kind == HELLO):
                del self._faults[index]
                return fault
        return None

    def _handle(self, wire: bytes) -> None:
        if len(wire) == 1 or self.mute:
            return
        kind, request_id, payload = parse(wire)
        self.types.append(kind)
        fault = self._take_fault(kind)
        if fault == "silent":
            return
        if fault == "stale":
            self._send_fault(fault, self._previous)
            return
        if fault == "flood":
            self._send_fault(fault, b"#BVMTRACE x\x00" * 40)
            return
        if fault == "garbage":
            self._send_fault(fault, b"\x05\x01\x02\x00")
            return
        answer = _reply(kind, request_id, payload)
        if fault == "dirty":
            # An answer to another session's HELLO, a console tail, half a frame.
            old = hello_ack(0xB000, 0x1111_1111)
            self._send_fault(fault, old + b"511927\n#SUM 125247427\n\x00" + old[:7] + b"\x00")
        if fault == "chatter":
            self._send_fault(fault, b"#BVMTRACE ok\x00" * 3)
        self._send(answer)
        self._previous = answer

    def _send_fault(self, fault: str, data: bytes) -> None:
        self._send(data)
        self.emitted.append((fault, len(data)))

    def _send(self, data: bytes) -> None:
        os.write(self._master, data)

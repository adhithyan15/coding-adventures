"""A fake Board VM board that answers in memory, and the wire format it uses.

The framing is implemented here independently (COBS + CRC16), so a bug in the
Rust encoder is not silently mirrored by the test double.  ``pty_board`` puts
the same framing behind a pseudo-terminal.

``AnsweringBoard`` answers every request properly, except the one it is told to
spoil::

    board = AnsweringBoard({2: "error"})     # the third request is refused

    error          the board's ERROR frame
    wrong_kind     a PONG, whatever was asked
    wrong_request  the right reply, to another request
    nothing        no reply at all
    echo           the request itself, as a shorted TX and RX would
    faulted        a run report saying the program faulted

or a function of the request id that returns whatever bytes a test wants.
"""

from __future__ import annotations

import struct

HELLO, HELLO_ACK, CAPS_QUERY, CAPS_REPORT = 0x01, 0x02, 0x03, 0x04
PROGRAM_BEGIN, PROGRAM_CHUNK, PROGRAM_END = 0x05, 0x06, 0x07
RUN, RUN_REPORT, STOP, RESET_VM, STORE_PROGRAM = 0x08, 0x09, 0x0A, 0x0B, 0x0C
ERROR, PING, PONG = 0x13, 0x14, 0x15
IS_RESPONSE, IS_ERROR_RESPONSE = 0x02, 0x04
FAULTED, HALTED = 4, 0
CAPABILITIES = ("gpio.open", "gpio.write", "gpio.read", "gpio.close")


def crc16(data: bytes) -> int:
    crc = 0xFFFF
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021 if crc & 0x8000 else crc << 1) & 0xFFFF
    return crc


def cobs_encode(data: bytes) -> bytes:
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


def cobs_decode(data: bytes) -> bytes:
    out = bytearray()
    index = 0
    while index < len(data):
        code = data[index]
        out += data[index + 1 : index + code]
        index += code
        if code < 255 and index < len(data):
            out.append(0)
    return bytes(out)


def uleb(value: int) -> bytes:
    out = bytearray()
    while True:
        byte, value = value & 0x7F, value >> 7
        out.append(byte | 0x80 if value else byte)
        if not value:
            return bytes(out)


def string(text: str) -> bytes:
    data = text.encode()
    return uleb(len(data)) + data


def frame(kind: int, request_id: int, payload: bytes, flags: int = IS_RESPONSE) -> bytes:
    raw = struct.pack("<BBBH", 1, flags, kind, request_id) + uleb(len(payload)) + payload
    return cobs_encode(raw + struct.pack("<H", crc16(raw))) + b"\x00"


def parse(wire: bytes) -> tuple[int, int, bytes]:
    """A request frame's message type, request id and payload."""
    raw = cobs_decode(wire[:-1])
    _version, _flags, kind, request_id = struct.unpack("<BBBH", raw[:5])
    index = 5
    while raw[index] & 0x80:
        index += 1
    return kind, request_id, raw[index + 1 : -2]


def hello_ack(request_id: int, nonce: int) -> bytes:
    body = b"\x01" + string("fake") + string("fake-vm") + struct.pack("<IIH", nonce, 2, 512)
    return frame(HELLO_ACK, request_id, body)


def error(request_id: int, code: int = 7, message: str = "refused") -> bytes:
    payload = struct.pack("<HHHI", code, request_id, 0, 0) + string(message)
    return frame(ERROR, request_id, payload, IS_RESPONSE | IS_ERROR_RESPONSE)


def caps_report(request_id: int) -> bytes:
    items = b"".join(
        struct.pack("<HBH", number, 1, 1) + string(name)
        for number, name in enumerate(CAPABILITIES, 1)
    )
    header = string("fake") + string("fake-vm") + struct.pack("<IBBB", 1024, 8, 4, 1)
    return frame(CAPS_REPORT, request_id, header + uleb(len(CAPABILITIES)) + items)


def run_report(request_id: int, status: int = HALTED) -> bytes:
    payload = struct.pack("<HBIIBB", 1, status, 1, 0, 0, 0) + uleb(0)
    return frame(RUN_REPORT, request_id, payload)


def reply(kind: int, request_id: int, payload: bytes) -> bytes:
    """What a board that does everything asked of it sends back."""
    if kind == HELLO:
        # min version, max version, host name (length byte), nonce
        start = 3 + payload[2]
        return hello_ack(request_id, struct.unpack("<I", payload[start : start + 4])[0])
    if kind == CAPS_QUERY:
        return caps_report(request_id)
    if kind in (PROGRAM_BEGIN, PROGRAM_CHUNK, PROGRAM_END):
        # These are acknowledged with their own body.
        return frame(kind, request_id, payload)
    if kind in (RUN, STOP):
        return run_report(request_id)
    if kind == STORE_PROGRAM:
        return frame(STORE_PROGRAM, request_id, b"")
    if kind == RESET_VM:
        return frame(RESET_VM, request_id, b"")
    if kind == PING:
        return frame(PONG, request_id, b"")
    return error(request_id, 1, "unsupported message")


class AnsweringBoard:
    """A transport whose far end is a board that answers, or misbehaves once."""

    def __init__(self, faults: dict[int, str] | None = None):
        self.faults = dict(faults or {})
        self.frames: list[bytes] = []
        self.closed = False

    def transact(self, wire: bytes, *, timeout_ms: int | None = None) -> bytes | None:
        fault = self.faults.get(len(self.frames))
        self.frames.append(wire)
        kind, request_id, payload = parse(wire)
        if callable(fault):
            return fault(request_id)
        if fault is None:
            return reply(kind, request_id, payload)
        if fault == "echo":
            return wire
        if fault == "error":
            return error(request_id)
        if fault == "wrong_kind":
            return frame(PONG, request_id, b"")
        if fault == "wrong_request":
            return reply(kind, request_id + 1, payload)
        if fault == "nothing":
            return None
        if fault == "faulted":
            return run_report(request_id, FAULTED)
        raise ValueError(f"unknown fault: {fault}")

    def close(self) -> None:
        self.closed = True

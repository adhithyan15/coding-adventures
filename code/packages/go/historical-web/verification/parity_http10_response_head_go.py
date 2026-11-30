"""Replay HWEB31 response heads against Go, Python, and a byte grammar oracle."""

from __future__ import annotations

import importlib
import json
import os
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
FIXTURE = CODE / "specs/fixtures/historical-web-http10-response-head-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))

historical_web = importlib.import_module("historical_web")
parse_http10_response_head = historical_web.parse_http10_response_head
PROFILE = "http-1.0-response-head-1996"
CRLF = b"\r\n"


def _status(line: bytes) -> tuple[int, bytes] | None:
    if len(line) < 15 or line[:9] != b"HTTP/1.0 " or not line.endswith(CRLF):
        return None
    digits = line[9:12]
    if len(digits) != 3 or any(octet < 0x30 or octet > 0x39 for octet in digits):
        return None
    if line[12] != 0x20:
        return None
    code = (digits[0] - 48) * 100 + (digits[1] - 48) * 10 + digits[2] - 48
    reason = line[13:-2]
    if not 100 <= code <= 599:
        return None
    if any(octet != 9 and (octet < 0x20 or octet == 0x7F) for octet in reason):
        return None
    return code, reason


def _field(line: bytes) -> dict[str, str] | None:
    delimiter = line.find(b":")
    if delimiter <= 0:
        return None
    name, value = line[:delimiter], line[delimiter + 1 :]
    specials = b"()<>@,;:\\\"/[]?={}"
    if any(octet < 0x21 or octet > 0x7E or octet in specials for octet in name):
        return None
    if any(octet != 9 and (octet < 0x20 or octet == 0x7F) for octet in value):
        return None
    return {"name_hex": name.hex(), "value_hex": value.hex()}


def _block(wire: bytes) -> list[dict[str, str]] | None:
    if not wire:
        return None
    fields: list[dict[str, str]] = []
    cursor = 0
    while cursor < len(wire):
        ending = wire.find(CRLF, cursor)
        if ending < 0:
            return None
        next_cursor = ending + 2
        line = wire[cursor:ending]
        if not line:
            return fields if next_cursor == len(wire) else None
        parsed = _field(line)
        if parsed is None:
            return None
        fields.append(parsed)
        cursor = next_cursor
    return None


def _oracle(wire: bytes) -> dict[str, object] | None:
    first_crlf = wire.find(CRLF)
    if first_crlf < 0:
        return None
    status_wire = wire[: first_crlf + 2]
    parsed_status = _status(status_wire)
    if parsed_status is None:
        return None
    headers = _block(wire[first_crlf + 2 :])
    if headers is None:
        return None
    code, reason = parsed_status
    return {"status_code": code, "reason_hex": reason.hex(), "headers": headers}


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    if fixture["format"] != "historical-web-http10-response-head-v1" or fixture["profile"] != PROFILE:
        raise AssertionError("unexpected HWEB31 fixture identity")
    cases: list[dict[str, str]] = []

    def add(case_id: str, wire: bytes) -> None:
        cases.append({"id": case_id, "profile": PROFILE, "wire_hex": wire.hex()})

    for group in ("positive", "negative"):
        for vector in fixture[group]:
            add(f"fixture:{vector['id']}", bytes.fromhex(vector["wire_hex"]))

    blocks = (b"\r\n", b"X:a\r\n\r\n", b"X:a\r\n", b"\r\nx", b"X:a\r\n\r\nZ:b\r\n")
    for code in range(1000):
        status = b"HTTP/1.0 " + f"{code:03d}".encode("ascii") + b" x\r\n"
        for index, block in enumerate(blocks):
            add(f"status-block:{code}:{index}", status + block)

    base_status = b"HTTP/1.0 200 OK\r\n"
    base_block = b"X:v\r\n\r\n"
    for octet in range(256):
        for position in range(2):
            ending = bytearray(CRLF)
            ending[position] = octet
            add(f"status-crlf:{position}:{octet:02x}", base_status[:-2] + bytes(ending) + base_block)

            ending = bytearray(CRLF)
            ending[position] = octet
            add(f"block-crlf:{position}:{octet:02x}", base_status + b"X:v\r\n" + bytes(ending))
        add(f"suffix:{octet:02x}", base_status + CRLF + bytes((octet,)))
    return cases


def run() -> None:
    cases = _cases()
    go = os.environ.get("HWEB_GO", "go")
    process = subprocess.run(
        [go, "run", "./verification/parity_runner"],
        cwd=PACKAGE,
        input=json.dumps(cases, ensure_ascii=True),
        text=True,
        capture_output=True,
        check=True,
        timeout=180,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    outputs = json.loads(process.stdout)
    if len(outputs) != len(cases):
        raise AssertionError(f"runner returned {len(outputs)} outputs for {len(cases)} cases")

    for case, output in zip(cases, outputs, strict=True):
        wire = bytes.fromhex(case["wire_hex"])
        expected = _oracle(wire)
        actual = output.get("response_head")
        if output.get("id") != case["id"] or actual != expected:
            raise AssertionError(f"Go mismatch {case['id']}: {actual!r}, expected {expected!r}")
        try:
            head = parse_http10_response_head(wire)
            python_result = {
                "status_code": head.status_line.status_code,
                "reason_hex": head.status_line.reason.hex(),
                "headers": [
                    {"name_hex": field.name.hex(), "value_hex": field.value.hex()}
                    for field in head.headers
                ],
            }
        except ValueError:
            python_result = None
        if python_result != expected:
            raise AssertionError(f"Python mismatch {case['id']}: {python_result!r}, expected {expected!r}")

    print(f"HWEB37 parity passed: {len(cases)} heads, Go/Python/byte oracle agree")


if __name__ == "__main__":
    run()

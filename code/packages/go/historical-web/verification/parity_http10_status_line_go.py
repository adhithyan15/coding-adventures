"""Replay HWEB23 status lines against Go, Python, and a byte-level oracle."""

from __future__ import annotations

import importlib
import itertools
import json
import os
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
FIXTURE = CODE / "specs/fixtures/historical-web-http10-status-line-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))

historical_web = importlib.import_module("historical_web")
parse_http10_status_line = historical_web.parse_http10_status_line
encode_http10_status_line = historical_web.encode_http10_status_line
PROFILE = "http-1.0-status-line-1996"
PREFIX = b"HTTP/1.0 "
SUFFIX = b"\r\n"


def _oracle(wire: bytes) -> dict[str, object] | None:
    if len(wire) < 15 or wire[:9] != PREFIX or wire[-2:] != SUFFIX:
        return None
    digits = wire[9:12]
    if len(digits) != 3 or any(octet < 0x30 or octet > 0x39 for octet in digits):
        return None
    if wire[12] != 0x20:
        return None
    status = (digits[0] - 48) * 100 + (digits[1] - 48) * 10 + digits[2] - 48
    reason = wire[13:-2]
    if status < 100 or status > 599:
        return None
    if any(octet != 0x09 and (octet < 0x20 or octet == 0x7F) for octet in reason):
        return None
    return {"status_code": status, "reason_hex": reason.hex()}


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    if fixture["profile"] != PROFILE:
        raise AssertionError(f"unexpected fixture profile {fixture['profile']}")
    cases: list[dict[str, str]] = []

    def add(case_id: str, wire: bytes) -> None:
        cases.append({"id": case_id, "profile": PROFILE, "wire_hex": wire.hex()})

    for group in ("accepted", "invalid_wire"):
        for vector in fixture[group]:
            add(f"fixture:{vector['id']}", bytes.fromhex(vector["wire_hex"]))

    for code in range(1000):
        add(f"decimal:{code:03d}", PREFIX + f"{code:03d}".encode("ascii") + b" x\r\n")

    for length in range(3):
        for reason in itertools.product(range(256), repeat=length):
            add(f"reason:{length}:" + ".".join(map(str, reason)), PREFIX + b"200 " + bytes(reason) + SUFFIX)

    structural = bytearray(b"HTTP/1.0 200 x\r\n")
    for offset in [*range(9), *range(9, 13), len(structural) - 2, len(structural) - 1]:
        for octet in range(256):
            candidate = bytearray(structural)
            candidate[offset] = octet
            add(f"structure:{offset}:{octet}", bytes(candidate))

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
        raise AssertionError(f"runner returned {len(outputs)} lines for {len(cases)} cases")

    for case, output in zip(cases, outputs, strict=True):
        wire = bytes.fromhex(case["wire_hex"])
        expected = _oracle(wire)
        actual = output.get("status_line")
        if output.get("id") != case["id"] or actual != expected:
            raise AssertionError(f"Go mismatch {case['id']}: {actual!r}, expected {expected!r}")
        try:
            parsed = parse_http10_status_line(wire)
            python_result = {"status_code": parsed.status_code, "reason_hex": parsed.reason.hex()}
        except ValueError:
            python_result = None
        if python_result != expected:
            raise AssertionError(f"Python mismatch {case['id']}: {python_result!r}, expected {expected!r}")
        if expected is not None:
            encoded = encode_http10_status_line(expected["status_code"], bytes.fromhex(expected["reason_hex"]))
            if encoded != wire:
                raise AssertionError(f"Python encode changed accepted case {case['id']}")

    print(f"HWEB34 parity passed: {len(cases)} lines, Go/Python/byte oracle agree")


if __name__ == "__main__":
    run()

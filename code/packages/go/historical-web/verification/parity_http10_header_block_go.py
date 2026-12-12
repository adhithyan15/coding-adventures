"""Replay HWEB30 blocks against Go, Python, and independent byte rules."""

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
FIXTURE = CODE / "specs/fixtures/historical-web-http10-header-block-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))

historical_web = importlib.import_module("historical_web")
parse_http10_header_block = historical_web.parse_http10_header_block
PROFILE = "http-1.0-header-block-1996"
CRLF = b"\r\n"
TSPECIALS = frozenset(b"()<>@,;:\\\"/[]?={}")
ROW_ATOMS = (
    b"A:x\r\n", b"A:y\r\n", b"a:X\r\n", b"X:\r\n",
    b"\r\n", b"bad\r\n", b"\t\r\n", b"A:\x00\r\n",
)


def _field(line: bytes) -> dict[str, str] | None:
    delimiter = line.find(b":")
    if delimiter <= 0:
        return None
    name, value = line[:delimiter], line[delimiter + 1 :]
    if any(octet < 0x21 or octet > 0x7E or octet in TSPECIALS for octet in name):
        return None
    if any(octet != 9 and (octet < 0x20 or octet == 0x7F) for octet in value):
        return None
    return {"name_hex": name.hex(), "value_hex": value.hex()}


def _oracle(wire: bytes) -> list[dict[str, str]] | None:
    if not wire:
        return None
    fields: list[dict[str, str]] = []
    cursor = 0
    while cursor < len(wire):
        ending = wire.find(CRLF, cursor)
        if ending < 0:
            return None
        next_cursor = ending + len(CRLF)
        line = wire[cursor:ending]
        if not line:
            return fields if next_cursor == len(wire) else None
        field = _field(line)
        if field is None:
            return None
        fields.append(field)
        cursor = next_cursor
    return None


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    if fixture["format"] != "historical-web-http10-header-block-v1" or fixture["profile"] != PROFILE:
        raise AssertionError("unexpected HWEB30 fixture identity")
    cases: list[dict[str, str]] = []

    def add(case_id: str, wire: bytes) -> None:
        cases.append({"id": case_id, "profile": PROFILE, "wire_hex": wire.hex()})

    for group in ("positive", "negative"):
        for vector in fixture[group]:
            add(f"fixture:{vector['id']}", bytes.fromhex(vector["wire_hex"]))

    for length in range(5):
        for index, rows in enumerate(itertools.product(ROW_ATOMS, repeat=length)):
            add(f"rows:{length}:{index}", b"".join(rows) + CRLF)

    for octet in range(256):
        add(f"value:{octet:02x}", b"X:" + bytes((octet,)) + CRLF + CRLF)
        for position in range(2):
            ending = bytearray(CRLF)
            ending[position] = octet
            add(f"end:{position}:{octet:02x}", b"X:v\r\n" + bytes(ending))

    for first, second in itertools.product(range(256), repeat=2):
        add(f"empty-end:{first:02x}:{second:02x}", bytes((first, second)))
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
        raise AssertionError(f"runner returned {len(outputs)} results for {len(cases)} cases")

    for case, output in zip(cases, outputs, strict=True):
        wire = bytes.fromhex(case["wire_hex"])
        expected = _oracle(wire)
        actual = output.get("header_block")
        if output.get("id") != case["id"] or actual != expected:
            raise AssertionError(f"Go mismatch {case['id']}: {actual!r}, expected {expected!r}")
        try:
            fields = parse_http10_header_block(wire)
            python_result = [
                {"name_hex": field.name.hex(), "value_hex": field.value.hex()}
                for field in fields
            ]
        except ValueError:
            python_result = None
        if python_result != expected:
            raise AssertionError(f"Python mismatch {case['id']}: {python_result!r}, expected {expected!r}")

    print(f"HWEB36 parity passed: {len(cases)} blocks, Go/Python/byte oracle agree")


if __name__ == "__main__":
    run()

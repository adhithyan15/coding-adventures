"""Replay HWEB29 header field lines against Go, Python, and a byte oracle."""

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
FIXTURE = CODE / "specs/fixtures/historical-web-http10-header-field-line-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))

historical_web = importlib.import_module("historical_web")
parse_http10_header_field_line = historical_web.parse_http10_header_field_line
PROFILE = "http-1.0-header-field-line-1996"
CRLF = b"\r\n"
TSPECIALS = frozenset(b"()<>@,;:\\\"/[]?={}")


def _name_octet_allowed(octet: int) -> bool:
    return 0x21 <= octet <= 0x7E and octet not in TSPECIALS


def _value_octet_allowed(octet: int) -> bool:
    return octet == 0x09 or (0x20 <= octet <= 0xFF and octet != 0x7F)


def _oracle(wire: bytes) -> dict[str, str] | None:
    if len(wire) < 4 or not wire.endswith(CRLF):
        return None
    line = wire[:-2]
    delimiter = line.find(b":")
    if delimiter <= 0:
        return None
    name, value = line[:delimiter], line[delimiter + 1 :]
    if any(not _name_octet_allowed(octet) for octet in name):
        return None
    if any(not _value_octet_allowed(octet) for octet in value):
        return None
    return {"name_hex": name.hex(), "value_hex": value.hex()}


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    if fixture["format"] != "historical-web-http10-header-field-line-v1" or fixture["profile"] != PROFILE:
        raise AssertionError("unexpected HWEB29 fixture identity")
    cases: list[dict[str, str]] = []

    def add(case_id: str, wire: bytes) -> None:
        cases.append({"id": case_id, "profile": PROFILE, "wire_hex": wire.hex()})

    for group in ("positive", "negative"):
        for vector in fixture[group]:
            add(f"fixture:{vector['id']}", bytes.fromhex(vector["wire_hex"]))

    # Every single name/value octet and every ordered pair is checked across
    # the first-colon seam, preserving colons that become opaque value bytes.
    for octet in range(256):
        add(f"n:{octet:02x}", bytes((octet,)) + b":z\r\n")
        add(f"v:{octet:02x}", b"A:" + bytes((octet,)) + CRLF)
    for first, second in itertools.product(range(256), repeat=2):
        pair = bytes((first, second))
        add(f"np:{first:02x}:{second:02x}", pair + b":z\r\n")
        add(f"vp:{first:02x}:{second:02x}", b"A:" + pair + CRLF)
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
        actual = output.get("header_field_line")
        if output.get("id") != case["id"] or actual != expected:
            raise AssertionError(f"Go mismatch {case['id']}: {actual!r}, expected {expected!r}")
        try:
            parsed = parse_http10_header_field_line(wire)
            python_result = {"name_hex": parsed.name.hex(), "value_hex": parsed.value.hex()}
        except ValueError:
            python_result = None
        if python_result != expected:
            raise AssertionError(f"Python mismatch {case['id']}: {python_result!r}, expected {expected!r}")

    print(f"HWEB35 parity passed: {len(cases)} lines, Go/Python/byte oracle agree")


if __name__ == "__main__":
    run()

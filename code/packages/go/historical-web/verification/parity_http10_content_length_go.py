"""Replay the shared HWEB38 vectors against Go, Python, and a byte oracle."""

from __future__ import annotations

import importlib
import json
import os
import random
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
FIXTURE = CODE / "specs/fixtures/historical-web-http10-content-length-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))
parse_content_length = importlib.import_module("historical_web").parse_http10_content_length
PROFILE = "http-1.0-content-length-value-1996"
MAX_VALUE = b"9223372036854775807"


def _oracle(raw: bytes) -> str | None:
    start, end = 0, len(raw)
    while start < end and raw[start] in (0x20, 0x09):
        start += 1
    while end > start and raw[end - 1] in (0x20, 0x09):
        end -= 1
    digits = raw[start:end]
    if not digits or any(octet < 0x30 or octet > 0x39 for octet in digits):
        return None
    significant = digits.lstrip(b"0") or b"0"
    if len(significant) > len(MAX_VALUE) or (
        len(significant) == len(MAX_VALUE) and significant > MAX_VALUE
    ):
        return None
    return str(int(significant))


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    if (
        fixture["format"] != "historical-web-http10-content-length-v1"
        or fixture["profile"] != PROFILE
    ):
        raise AssertionError("unexpected HWEB38 fixture identity")
    cases: list[dict[str, str]] = []

    def add(case_id: str, value: bytes) -> None:
        cases.append({"id": case_id, "profile": PROFILE, "value_hex": value.hex()})

    for vector in fixture["positive"]:
        raw = bytes.fromhex(vector["value_hex"])
        if _oracle(raw) != vector["expected_decimal"]:
            raise AssertionError(f"positive fixture {vector['id']} disagrees with byte oracle")
        add(f"fixture:positive:{vector['id']}", raw)
    for vector in fixture["negative"]:
        raw = bytes.fromhex(vector["value_hex"])
        if _oracle(raw) is not None:
            raise AssertionError(f"negative fixture {vector['id']} is accepted by byte oracle")
        add(f"fixture:negative:{vector['id']}", raw)

    for octet in range(256):
        byte = bytes((octet,))
        add(f"single:{octet:02x}", byte)
        add(f"left-context:{octet:02x}", b"1" + byte)
        add(f"right-context:{octet:02x}", byte + b"1")
    for left in range(256):
        for right in range(256):
            add(f"pair:{left:02x}:{right:02x}", bytes((left, right)))

    # Each place in and around the maximum gets all octet substitutions.
    for position in range(len(MAX_VALUE)):
        for octet in range(256):
            candidate = bytearray(MAX_VALUE)
            candidate[position] = octet
            add(f"max-position:{position}:{octet:02x}", bytes(candidate))
    for zeros in (0, 1, 19, 1000, 100_000):
        add(f"leading-zeroes:{zeros}", b"0" * zeros + MAX_VALUE)
        add(f"leading-zeroes-over:{zeros}", b"0" * zeros + MAX_VALUE + b"8")
    for number in range(10_000):
        add(f"decimal-word:{number:04d}", f"{number:04d}".encode("ascii"))

    rng = random.Random(0x19961039)
    for index in range(4096):
        add(f"random:{index}", bytes(rng.randrange(256) for _ in range(rng.randrange(129))))
    return cases


def run() -> None:
    cases = _cases()
    process = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "./verification/parity_runner"],
        cwd=PACKAGE,
        input=json.dumps(cases, ensure_ascii=True),
        text=True,
        capture_output=True,
        check=True,
        timeout=240,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    outputs = json.loads(process.stdout)
    if len(outputs) != len(cases):
        raise AssertionError(f"runner returned {len(outputs)} outputs for {len(cases)} cases")
    for case, output in zip(cases, outputs, strict=True):
        raw = bytes.fromhex(case["value_hex"])
        expected = _oracle(raw)
        try:
            python_value = str(parse_content_length(raw))
        except ValueError:
            python_value = None
        actual = output.get("content_length")
        if output.get("id") != case["id"] or actual != expected or python_value != expected:
            raise AssertionError(
                f"{case['id']}: Go={actual!r} Python={python_value!r} oracle={expected!r} raw={raw[:96]!r}"
            )
    print(f"HWEB39 parity passed: {len(cases)} Go/Python/oracle scalar values agree")


if __name__ == "__main__":
    run()

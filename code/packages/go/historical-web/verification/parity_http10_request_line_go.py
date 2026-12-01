"""Replay HWEB08 request lines against Go, Python, and a byte grammar oracle."""

from __future__ import annotations

import importlib
import itertools
import json
import os
import random
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
FIXTURE = CODE / "specs/fixtures/historical-web-http10-request-line-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))

historical_web = importlib.import_module("historical_web")
parse_http10_request_line = historical_web.parse_http10_request_line
encode_http10_request_line = historical_web.encode_http10_request_line
PROFILE = "http-1.0-request-line-1996"
METHODS = (b"GET", b"HEAD", b"POST")
TAIL = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789/._-"
SUFFIX = b" HTTP/1.0\r\n"


def _oracle(wire: bytes) -> dict[str, str] | None:
    if not wire.endswith(b"\r\n") or any(byte in (0x0A, 0x0D) for byte in wire[:-2]):
        return None
    fields = wire[:-2].split(b" ")
    if len(fields) != 3 or fields[0] not in METHODS or fields[2] != b"HTTP/1.0":
        return None
    target = fields[1]
    if not target.startswith(b"/") or any(byte not in TAIL for byte in target[1:]):
        return None
    return {"method": fields[0].decode("ascii"), "target": target.decode("ascii")}


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    if fixture["profile"] != PROFILE:
        raise AssertionError(f"unexpected fixture profile: {fixture['profile']}")
    cases: list[dict[str, str]] = []

    def add(case_id: str, wire: bytes) -> None:
        cases.append({"id": case_id, "profile": PROFILE, "wire_hex": wire.hex()})

    for group in ("accepted", "invalid_wire"):
        for vector in fixture[group]:
            add(f"fixture:{vector['id']}", bytes.fromhex(vector["wire_hex"]))

    # Exhaust all two-octet path suffixes, including high bytes, controls,
    # separators, and every allowed pair.
    for first, second in itertools.product(range(256), repeat=2):
        add(f"target-pair:{first}:{second}", b"GET /" + bytes((first, second)) + SUFFIX)

    for method in METHODS:
        for index in range(len(method)):
            for octet in range(256):
                candidate = bytearray(method)
                candidate[index] = octet
                add(f"method-octet:{method.decode()}:{index}:{octet}", bytes(candidate) + b" /" + SUFFIX)

    for octet in range(256):
        add(f"target-octet:{octet}", b"GET /" + bytes((octet,)) + SUFFIX)

    malformed = (
        b" GET / HTTP/1.0\r\n", b"GET  / HTTP/1.0\r\n", b"GET /  HTTP/1.0\r\n",
        b"GET\t/ HTTP/1.0\r\n", b"GET / HTTP/1.0\n", b"GET / HTTP/1.0\r",
        b"GET / HTTP/1.0\r\n\r\n", b"GET / HTTP/1.0\r\nx", b"GET / HTTP/1.1\r\n",
    )
    for index, wire in enumerate(malformed):
        add(f"malformed:{index}", wire)

    rng = random.Random(0x485745423333)
    for index in range(512):
        wire = bytes(rng.randrange(256) for _ in range(rng.randrange(64)))
        add(f"raw:{index}", wire)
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
        actual = output.get("request_line")
        if output.get("id") != case["id"] or actual != expected:
            raise AssertionError(f"Go mismatch {case['id']}: {actual!r}, expected {expected!r}")
        try:
            parsed = parse_http10_request_line(wire)
            python_result = {"method": parsed.method, "target": parsed.target}
        except ValueError:
            python_result = None
        if python_result != expected:
            raise AssertionError(f"Python mismatch {case['id']}: {python_result!r}, expected {expected!r}")
        if expected is not None:
            encoded = encode_http10_request_line(expected["method"], expected["target"])
            if encoded != wire:
                raise AssertionError(f"Python encode round trip changed {case['id']}")

    print(f"HWEB33 parity passed: {len(cases)} lines, Go/Python/byte oracle agree")


if __name__ == "__main__":
    run()

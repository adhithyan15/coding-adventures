"""Source-pinned HWEB40 composition replay and bounded structural SAT.

The structural model reuses HWEB31's exact STATUS/BLOCK composition helper;
the abstract STATUS event stands for the validated HWEB08 request-line atom.
The source replay checks HWEB40, HWEB08, and HWEB30 public APIs directly.
"""

from __future__ import annotations

import hashlib
import importlib
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
SOURCE_DIR = PACKAGE / "src/historical_web"
VERIFICATION = PACKAGE / "verification"
sys.path.insert(0, str(PACKAGE / "src"))
sys.path.insert(0, str(VERIFICATION))

import sat_http10_response_head as composition_model  # noqa: E402

SOURCE_SHA256 = {
    "http10_request_head.py": (
        "fcf4c405fb6f6ef63e384a18976e2f8410198e46677bb62378bee655367df7e6"
    ),
    "http10_request_line.py": (
        "47449c1f73331d91ab93a5fb0992f67a10e5a4af16aed838c62262ee23fac91e"
    ),
    "http10_header_block.py": (
        "2b9fa8b7c09bf59074db2d6d4e20663be3037e4698b2dc8586ff11b4fbd9fe0b"
    ),
    "http10_header_field_line.py": (
        "248db03e16e5e7f8706041b8fb53c222bfc81882318b1bf698446f3210aa3909"
    ),
    "http10_status_line.py": (
        "d9a408ccee318cae9d12b7dfbc1f3962cfc3f727ce3db18d3d772fa1875d094a"
    ),
}
MODEL_SHA256 = "ea7b544a7cf47221e36907dc942a65c47be156df4b0f2e889979d5b2155b6af6"


def _pin_sources() -> None:
    for filename, expected in SOURCE_SHA256.items():
        source_path = SOURCE_DIR / filename
        relative = f"code/packages/python/historical-web/src/historical_web/{filename}"
        committed = subprocess.run(
            ["git", "show", f"HEAD:{relative}"],
            cwd=REPO,
            capture_output=True,
            check=True,
        ).stdout
        current = source_path.read_bytes()
        actual = hashlib.sha256(current).hexdigest()
        if current != committed or actual != expected:
            raise RuntimeError(f"source pin mismatch for {filename}: {actual}")

    relative_model = (
        "code/packages/python/historical-web/verification/sat_http10_response_head.py"
    )
    committed_model = subprocess.run(
        ["git", "show", f"HEAD:{relative_model}"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    actual_model = hashlib.sha256(committed_model).hexdigest()
    current_model = (VERIFICATION / "sat_http10_response_head.py").read_bytes()
    if actual_model != MODEL_SHA256 or current_model != committed_model:
        raise RuntimeError(f"HWEB31 structural helper changed: {actual_model}")


def _public_api_replay() -> int:
    _pin_sources()
    public = importlib.import_module("historical_web")
    request_head_module = importlib.import_module("historical_web.http10_request_head")
    request_line_module = importlib.import_module("historical_web.http10_request_line")
    block_module = importlib.import_module("historical_web.http10_header_block")
    field_module = importlib.import_module("historical_web.http10_header_field_line")

    aliases = (
        ("parse_http10_request_head", request_head_module),
        ("parse_http10_request_line", request_line_module),
        ("encode_http10_request_line", request_line_module),
        ("parse_http10_header_block", block_module),
        ("parse_http10_header_field_line", field_module),
        (
            "parse_http10_status_line",
            importlib.import_module("historical_web.http10_status_line"),
        ),
        (
            "encode_http10_status_line",
            importlib.import_module("historical_web.http10_status_line"),
        ),
    )
    for name, module in aliases:
        if getattr(public, name) is not getattr(module, name):
            raise RuntimeError(f"public function alias {name} differs from its module")
    for name, module in (
        ("Http10RequestHead", request_head_module),
        ("Http10RequestLine", request_line_module),
        ("Http10HeaderFieldLine", field_module),
        (
            "Http10StatusLine",
            importlib.import_module("historical_web.http10_status_line"),
        ),
    ):
        if getattr(public, name) is not getattr(module, name):
            raise RuntimeError(f"public type alias {name} differs from its module")

    parse_head = public.parse_http10_request_head
    parse_line = public.parse_http10_request_line
    parse_block = public.parse_http10_header_block
    head_type = public.Http10RequestHead
    line_type = public.Http10RequestLine
    field_type = public.Http10HeaderFieldLine

    cases = (
        (b"GET / HTTP/1.0\r\n\r\n", b"GET / HTTP/1.0\r\n", b"\r\n"),
        (
            b"HEAD /dir/a.txt HTTP/1.0\r\nX: one\r\n\r\n",
            b"HEAD /dir/a.txt HTTP/1.0\r\n",
            b"X: one\r\n\r\n",
        ),
        (
            b"POST /a-1 HTTP/1.0\r\nX:a\r\nx:b\r\nX:\xff\r\n\r\n",
            b"POST /a-1 HTTP/1.0\r\n",
            b"X:a\r\nx:b\r\nX:\xff\r\n\r\n",
        ),
    )
    checks = 0
    for wire, request_line_wire, block_wire in cases:
        result = parse_head(wire)
        if type(result) is not head_type:
            raise RuntimeError("parser returned a non-exact Http10RequestHead")
        expected_line = parse_line(request_line_wire)
        expected_headers = parse_block(block_wire)
        if type(result.request_line) is not line_type:
            raise RuntimeError("request line has a non-exact value type")
        if type(result.headers) is not tuple or any(
            type(header) is not field_type for header in result.headers
        ):
            raise RuntimeError("headers have the wrong exact tuple/member types")
        if result.request_line != expected_line or result.headers != expected_headers:
            raise RuntimeError(
                f"composed result differs from component slices: {wire!r}"
            )
        if not isinstance(result.headers, tuple):
            raise RuntimeError("result does not preserve the header tuple")
        checks += 1

    invalid = (
        b"GET /\r\n",  # HWEB00 Simple-Request is outside this profile.
        b"GET / HTTP/1.0\r\n",
        b"GET / HTTP/1.0\n\r\n",
        b"PUT / HTTP/1.0\r\n\r\n",
        b"GET /?q HTTP/1.0\r\n\r\n",
        b"GET / http/1.0\r\n\r\n",
        b"GET / HTTP/1.0\r\nX:one\r\n",
        b"GET / HTTP/1.0\r\nX:one\r\n\r\nbody",
        b"GET / HTTP/1.0\r\n\r\n\r\n",
        b"GET / HTTP/1.0\r\nX:one\r\n bad\r\n\r\n",
        b"GET / HTTP/1.0\r\n\r\nX:z\r\n",
    )
    for wire in invalid:
        try:
            parse_head(wire)
        except ValueError:
            checks += 1
        else:
            raise RuntimeError(f"invalid request head accepted: {wire!r}")

    canonical = b"GET / HTTP/1.0\r\n\r\n"
    for cut in range(len(canonical)):
        try:
            parse_head(canonical[:cut])
        except ValueError:
            checks += 1
        else:
            raise RuntimeError(f"accepted request-head prefix length {cut}")
    for octet in range(256):
        try:
            parse_head(canonical + bytes((octet,)))
        except ValueError:
            checks += 1
        else:
            raise RuntimeError(f"accepted request-head suffix 0x{octet:02x}")

    class BytesSubclass(bytes):
        pass

    for wrong_type in (
        "GET / HTTP/1.0\r\n\r\n",
        bytearray(canonical),
        BytesSubclass(canonical),
    ):
        try:
            parse_head(wrong_type)
        except TypeError:
            checks += 1
        else:
            raise RuntimeError(f"accepted non-exact bytes type {type(wrong_type)}")

    valid_line = line_type("GET", "/")
    valid_field = field_type(b"X", b"1")
    if head_type(valid_line, ()) != parse_head(canonical):
        raise RuntimeError("direct valid result construction differs")
    if head_type(valid_line, (valid_field,)).headers != (valid_field,):
        raise RuntimeError("direct valid field tuple was not preserved")
    checks += 2
    for args, error_type in (
        (("not-line", ()), TypeError),
        ((valid_line, []), TypeError),
        ((valid_line, ("not-field",)), TypeError),
        ((line_type("PUT", "/"), ()), ValueError),
        ((line_type("GET", "/bad?query"), ()), ValueError),
        ((line_type(7, "/"), ()), TypeError),
    ):
        try:
            head_type(*args)
        except error_type:
            checks += 1
        else:
            raise RuntimeError(f"constructor accepted invalid values {args!r}")

    # HWEB08 and HWEB30 remain independently usable on the exact two slices.
    if parse_line(cases[2][1]).method != "POST" or len(parse_block(cases[2][2])) != 3:
        raise RuntimeError("component API smoke check diverged")
    checks += 1
    return checks


def run() -> None:
    fixed = (
        ("exact empty-header head", ("STATUS", "BLOCK", "EOF"), None, "SAT"),
        ("missing request-line atom", ("BLOCK", "EOF"), None, "UNSAT"),
        ("missing block atom", ("STATUS", "EOF"), None, "UNSAT"),
        ("reversed components", ("BLOCK", "STATUS", "EOF"), None, "UNSAT"),
        ("two request-line atoms", ("STATUS", "STATUS", "BLOCK", "EOF"), None, "UNSAT"),
        (
            "second-line mutant",
            ("STATUS", "STATUS", "BLOCK", "EOF"),
            "allow-second-status",
            "SAT",
        ),
        ("suffix after block", ("STATUS", "BLOCK", "SUFFIX", "EOF"), None, "UNSAT"),
        (
            "suffix-accepting mutant",
            ("STATUS", "BLOCK", "SUFFIX", "EOF"),
            "allow-suffix",
            "SAT",
        ),
        ("malformed request-line atom", ("BAD_STATUS", "BLOCK", "EOF"), None, "UNSAT"),
        (
            "malformed-line mutant",
            ("BAD_STATUS", "BLOCK", "EOF"),
            "allow-malformed-status",
            "SAT",
        ),
        ("malformed block atom", ("STATUS", "BAD_BLOCK", "EOF"), None, "UNSAT"),
        (
            "malformed-block mutant",
            ("STATUS", "BAD_BLOCK", "EOF"),
            "allow-malformed-block",
            "SAT",
        ),
    )
    for label, trace, mutant, expected in fixed:
        actual = composition_model._solve(
            composition_model._model(trace=trace, mutant=mutant)
        )
        composition_model._check(label, actual, expected)

    symbolic = (
        ("required request and block", 3, (), (), None, "SAT"),
        ("missing request line", 2, (), ("STATUS",), None, "UNSAT"),
        ("missing-line mutant", 2, (), ("STATUS",), "allow-missing-status", "SAT"),
        ("missing block", 2, (), ("BLOCK",), None, "UNSAT"),
        ("missing-block mutant", 2, (), ("BLOCK",), "allow-missing-block", "SAT"),
        ("bad line event", 3, ("BAD_STATUS",), (), None, "UNSAT"),
        ("bad-line mutant", 3, ("BAD_STATUS",), (), "allow-malformed-status", "SAT"),
        ("bad block event", 3, ("BAD_BLOCK",), (), None, "UNSAT"),
        ("bad-block mutant", 3, ("BAD_BLOCK",), (), "allow-malformed-block", "SAT"),
    )
    for label, slots, require, forbid, mutant, expected in symbolic:
        actual = composition_model._solve(
            composition_model._model(
                slots=slots, require=require, forbid=forbid, mutant=mutant
            )
        )
        composition_model._check(label, actual, expected)

    checks = _public_api_replay()
    print(
        f"Pinned HWEB40/HWEB08/HWEB30 public API replay passed {checks} checks, "
        "including aliases, constructors, first-CRLF slicing, truncations, "
        "and suffixes."
    )
    print(
        "Reused HWEB31 structure model passed 12 fixed traces and 9 symbolic "
        "queries with missing-part, malformed-part, duplicate-line, and "
        "suffix controls."
    )
    print(
        "Scope: the structural STATUS event represents a validated HWEB08 "
        "request line; component byte grammars are checked by pinned APIs and "
        "are not re-modeled here."
    )


if __name__ == "__main__":
    run()

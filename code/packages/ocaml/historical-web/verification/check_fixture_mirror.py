"""Require the checked-in test mirror to match the portable canonical JSON."""

from pathlib import Path

TOKEN = b"historical_web_vectors"


def expected_module(source: bytes) -> bytes:
    if b"|" + TOKEN + b"}" in source:
        raise ValueError("fixture contains the raw-string delimiter")
    return b"let json =\n  {" + TOKEN + b"|" + source + b"|" + TOKEN + b"}\n"


def is_current(actual: bytes, canonical: bytes) -> bool:
    return actual == expected_module(canonical)


def main() -> int:
    source = Path("../../../specs/fixtures/historical-web-v1/vectors.json").read_bytes()
    actual = Path("test/fixture_data.ml").read_bytes()
    if not is_current(actual, source):
        raise SystemExit("embedded historical-web fixture mirror is stale")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

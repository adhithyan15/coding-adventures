from __future__ import annotations

import tracemalloc
from collections.abc import Callable

from coding_adventures_test_bootstrap import (
    Suite,
    parametrize,
    raises,
    register_namespace,
    run_main,
)

from forme_plugin_runner.wire import FrameDecoder, ProtocolError, decode_wire_value, encode_frame


def test_wire_values_round_trip_bytes_and_reserved_objects() -> None:
    value = {"bytes": bytes([0, 255]), "reserved": {"$forme": "bytes", "base64": "plain"}}
    frame = encode_frame({"jsonrpc": "2.0", "id": 1, "result": value}, 4096)
    decoder = FrameDecoder(4096, 512)
    assert decoder.push(frame[:7]) == []
    assert decoder.push(frame[7:]) == [{"jsonrpc": "2.0", "id": 1, "result": value}]


MALFORMED_FRAMES = [
    b"X: 1\r\n\r\n{}",
    b"Content-Length: 01\r\n\r\n{}",
    b"Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
    b"Content-Length: 4\r\n\r\nnull",
]


def check_decoder_rejects_malformed_frames(payload: bytes) -> None:
    with raises(ProtocolError):
        FrameDecoder(128, 64).push(payload)


def test_wire_rejects_invalid_envelopes_and_bounds() -> None:
    with raises(ProtocolError, match="canonical"):
        decode_wire_value({"$forme": "bytes", "base64": "!"})
    with raises(ProtocolError, match="escaped-object"):
        decode_wire_value({"$forme": "escaped-object", "entries": [["x", 1], ["x", 2]]})
    with raises(ProtocolError, match="bound"):
        encode_frame({"value": bytes(4096)}, 4096)


def _peak_bytes(call: Callable[[], object]) -> int:
    """The most memory Python held at once while ``call`` ran."""
    tracemalloc.start()
    try:
        call()
        return tracemalloc.get_traced_memory()[1]
    finally:
        tracemalloc.stop()


def test_wire_preflights_large_values_before_json_or_base64_allocation() -> None:
    """An over-bound value is refused without being serialized first.

    The inputs are 8 MB and already allocated.  JSON would copy the string and
    base64 would expand the bytes to about 11 MB, so a peak under 1 MB shows
    that neither encoder ran.
    """
    size = 8 * 1024 * 1024
    text = {"value": "x" * size}
    blob = {"value": bytes(size)}

    def refused(message: dict[str, object]) -> None:
        with raises(ProtocolError, match="bound"):
            encode_frame(message, 64)

    assert _peak_bytes(lambda: refused(text)) < 1024 * 1024
    assert _peak_bytes(lambda: refused(blob)) < 1024 * 1024
    # Negative control: when the encoders do run, the probe sees them.
    assert _peak_bytes(lambda: encode_frame(blob, 2 * size)) > size


def test_wire_serializes_one_bounded_private_snapshot() -> None:
    class ChangingMapping(dict[str, object]):
        calls = 0

        def items(self) -> object:
            self.calls += 1
            if self.calls == 1:
                return {"x": 1}.items()
            return {"x": "x" * 1_000_000}.items()

    changing = ChangingMapping()
    frame = encode_frame({"value": changing}, 128)
    assert changing.calls == 1
    assert b'"value":{"x":1}' in frame


def register_tests(suite: Suite) -> None:
    """Register all wire tests into ``suite``."""
    register_namespace(suite, "wire", globals())
    parametrize(
        suite,
        "wire/test_decoder_rejects_malformed_frames",
        MALFORMED_FRAMES,
        check_decoder_rejects_malformed_frames,
    )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))

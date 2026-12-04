#!/usr/bin/env python3
"""Independent standard-library reference for the BVM01 v1 wire corpus.

This implementation deliberately owns CRC, ULEB, and COBS logic rather than
asking a Rust codec to generate its own expected bytes. Run ``--write`` when
authoring the reviewed fixture and ``--check`` from package builds.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import sys


HERE = Path(__file__).resolve().parent
VECTORS = HERE / "frames.tsv"
HEADER = "# bvm-protocol-corpus-v1\nid\toperation\tinput_hex\texpected\n"


def encode_uleb128(value: int) -> bytes:
    if not 0 <= value <= 0xFFFF_FFFF:
        raise ValueError("ULEB128 input is outside u32")
    result = bytearray()
    while value >= 0x80:
        result.append((value & 0x7F) | 0x80)
        value >>= 7
    result.append(value)
    return bytes(result)


def crc16_ccitt_false(data: bytes) -> int:
    """Return CRC-16/CCITT-FALSE (poly 0x1021, init 0xffff, no xorout)."""
    crc = 0xFFFF
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021) & 0xFFFF if crc & 0x8000 else (crc << 1) & 0xFFFF
    return crc


def cobs_encode(data: bytes) -> bytes:
    output = bytearray([0])
    read_index = 0
    write_index = 1
    code_index = 0
    code = 1

    while read_index < len(data):
        if data[read_index] == 0:
            output[code_index] = code
            code_index = write_index
            write_index += 1
            output.append(0)
            code = 1
            read_index += 1
        else:
            output.append(data[read_index])
            write_index += 1
            code += 1
            read_index += 1
            if code == 0xFF:
                output[code_index] = code
                if read_index == len(data):
                    return bytes(output)
                code_index = write_index
                write_index += 1
                output.append(0)
                code = 1
    output[code_index] = code
    return bytes(output[:write_index])


def frame_raw(
    *,
    version: int = 1,
    flags: int = 0,
    message_type: int,
    request_id: int = 1,
    payload: bytes = b"",
    length_encoding: bytes | None = None,
    declared_length: int | None = None,
) -> bytes:
    length = len(payload) if declared_length is None else declared_length
    header = (
        bytes((version, flags, message_type))
        + request_id.to_bytes(2, "little")
        + (encode_uleb128(length) if length_encoding is None else length_encoding)
    )
    body = header + payload
    return body + crc16_ccitt_false(body).to_bytes(2, "little")


def wire_frame(raw: bytes) -> bytes:
    return cobs_encode(raw) + b"\x00"


def hex_bytes(data: bytes) -> str:
    return data.hex() if data else "-"


def record(case_id: str, operation: str, input_bytes: bytes, expected: str) -> str:
    return f"{case_id}\t{operation}\t{hex_bytes(input_bytes)}\t{expected}\n"


def payload_vector(
    case_id: str,
    operation: str,
    payload: bytes,
    error: str | None = None,
    semantic: str | None = None,
) -> str:
    if error is not None:
        expected = f"error={error}"
    else:
        if semantic is None:
            raise ValueError(f"{case_id} has no independent semantic expectation")
        output_operation = "error_payload" if operation == "error" else operation
        expected = f"{output_operation}={semantic}"
    return record(case_id, operation, payload, expected)


def u16(value: int) -> bytes:
    return value.to_bytes(2, "little")


def u32(value: int) -> bytes:
    return value.to_bytes(4, "little")


def byte_array(data: bytes) -> bytes:
    return encode_uleb128(len(data)) + data


def text_field(data: str) -> bytes:
    return byte_array(data.encode("utf-8"))


def accepted_frame(
    case_id: str,
    *,
    message_type: int,
    flags: int,
    request_id: int,
    payload: bytes,
    operation: str = "frame",
    semantic: str = "",
) -> str:
    wire = wire_frame(
        frame_raw(
            message_type=message_type,
            flags=flags,
            request_id=request_id,
            payload=payload,
        )
    )
    fields = f"v1,{flags},{message_type},{request_id},{hex_bytes(payload)}"
    if semantic:
        fields += f",{semantic}"
    return record(case_id, operation, wire, f"{operation}={fields}")


def invalid_frame(case_id: str, wire: bytes, category: str) -> str:
    return record(case_id, "frame", wire, f"error={category}")


def raw_frame(
    case_id: str,
    raw: bytes,
    category: str | None = None,
    canonical: bytes | None = None,
) -> str:
    if category is not None:
        return record(case_id, "raw", raw, f"error={category}")
    expected = "raw=" + raw_frame_fields(raw)
    if canonical is not None:
        expected += f";canonical={hex_bytes(canonical)}"
    return record(case_id, "raw", raw, expected)


def raw_frame_fields(raw: bytes) -> str:
    if len(raw) < 8:
        raise ValueError("valid raw frame is shorter than the protocol minimum")
    payload_length, width = decode_uleb128(raw[5:-2])
    if width + 5 + payload_length + 2 != len(raw):
        raise ValueError("valid raw frame has inconsistent payload length")
    return f"v{raw[0]},{raw[1]},{raw[2]},{int.from_bytes(raw[3:5], 'little')},{hex_bytes(raw[5 + width:-2])}"


def decode_uleb128(data: bytes) -> tuple[int, int]:
    value = 0
    for index, byte in enumerate(data):
        if index == 4 and byte > 0x0F:
            raise ValueError("ULEB128 exceeds u32")
        value |= (byte & 0x7F) << (7 * index)
        if byte < 0x80:
            return value, index + 1
    raise ValueError("truncated ULEB128")


def corpus_text() -> str:
    lines = [HEADER]
    check_bytes = b"123456789"
    check_crc = crc16_ccitt_false(check_bytes)
    if check_crc != 0x29B1:
        raise AssertionError("independent CRC implementation missed its standard check vector")
    lines.append(record("CRC16_CHECK_123456789", "crc16", check_bytes, f"crc16={check_crc:04x}"))

    hello_name = b"bvm"
    hello_nonce = 0x1234ABCD
    hello_payload = b"\x01\x01" + encode_uleb128(len(hello_name)) + hello_name + hello_nonce.to_bytes(4, "little")
    hello_wire = wire_frame(
        frame_raw(flags=1, message_type=0x01, request_id=0x1234, payload=hello_payload)
    )
    hello_raw = frame_raw(flags=1, message_type=0x01, request_id=0x1234, payload=hello_payload)
    lines.append(raw_frame("HELLO_RAW", hello_raw))
    lines.append(
        record(
            "HELLO_V1",
            "hello",
            hello_wire,
            "hello=v1,1,1,4660,"
            + hello_payload.hex()
            + f",1,1,{hello_name.hex()},{hello_nonce}",
        )
    )

    nonminimal_raw = frame_raw(
        message_type=0x80,
        request_id=13,
        payload=b"",
        length_encoding=b"\x80\x00",
    )
    canonical_raw = frame_raw(message_type=0x80, request_id=13, payload=b"")
    lines.append(raw_frame("ULEB_NONMINIMAL_ZERO_COMPAT", nonminimal_raw, canonical=canonical_raw))

    unicode_name = "board-µ".encode("utf-8")
    unicode_nonce = 0x01020304
    unicode_payload = (
        b"\x01\x01"
        + encode_uleb128(len(unicode_name))
        + unicode_name
        + unicode_nonce.to_bytes(4, "little")
    )
    lines.append(
        record(
            "HELLO_UTF8_NAME",
            "hello",
            wire_frame(frame_raw(flags=1, message_type=0x01, request_id=5, payload=unicode_payload)),
            "hello=v1,1,1,5,"
            + unicode_payload.hex()
            + f",1,1,{unicode_name.hex()},{unicode_nonce}",
        )
    )

    ping_nonce = 0x0A0B0C0D
    ping_payload = ping_nonce.to_bytes(4, "little")
    ping_wire = wire_frame(frame_raw(flags=1, message_type=0x14, request_id=9, payload=ping_payload))
    ping_raw = frame_raw(flags=1, message_type=0x14, request_id=9, payload=ping_payload)
    lines.append(raw_frame("PING_RAW", ping_raw))
    lines.append(
        record(
            "PING_V1",
            "ping",
            ping_wire,
            f"ping=v1,1,20,9,{ping_payload.hex()},{ping_nonce}",
        )
    )

    lines.append(
        accepted_frame(
            "VENDOR_MESSAGE_TYPE_80",
            message_type=0x80,
            flags=0,
            request_id=7,
            payload=b"vendor-frame",
        )
    )

    # Payload lengths straddle every ULEB width transition required by this
    # first corpus slice. Repeated nonzero bytes keep COBS behavior predictable.
    for length in (0, 127, 128, 16_383, 16_384):
        payload = bytes((0xA5,)) * length
        lines.append(
            accepted_frame(
                f"FRAME_PAYLOAD_LENGTH_{length}",
                message_type=0x80,
                flags=0,
                request_id=length & 0xFFFF,
                payload=payload,
            )
        )

    # Every strict wire prefix is a separate case so all delimiter/truncation
    # boundaries remain visible to each future language consumer.
    for case_id, valid_wire in (("HELLO", hello_wire), ("PING", ping_wire)):
        for prefix_length in range(len(valid_wire)):
            prefix = valid_wire[:prefix_length]
            category = "input_too_short" if not prefix else "missing_terminator"
            lines.append(
                invalid_frame(
                    f"TRUNCATE_{case_id}_{prefix_length:02d}",
                    prefix,
                    category,
                )
            )

    # Exercise the raw decoder independently of COBS and the wire terminator.
    for case_id, valid_raw in (("HELLO", hello_raw), ("PING", ping_raw)):
        for prefix_length in range(len(valid_raw)):
            prefix = valid_raw[:prefix_length]
            category = "input_too_short" if len(prefix) < 8 else "bad_crc"
            lines.append(raw_frame(f"RAW_TRUNCATE_{case_id}_{prefix_length:02d}", prefix, category))

    # The frame decoder validates CRC before reading header fields.
    good_raw = frame_raw(flags=0, message_type=0x14, request_id=10, payload=ping_payload)
    corrupt_crc = good_raw[:-1] + bytes((good_raw[-1] ^ 1,))
    lines.append(invalid_frame("BAD_CRC", wire_frame(corrupt_crc), "bad_crc"))

    lines.append(invalid_frame("EMPTY_WIRE", b"", "input_too_short"))
    lines.append(invalid_frame("MISSING_TERMINATOR", ping_wire[:-1], "missing_terminator"))
    lines.append(invalid_frame("COBS_ZERO_CODE", b"\x00\x00", "invalid_cobs"))
    lines.append(invalid_frame("COBS_TRUNCATED_BLOCK", b"\x03\xAA\x00", "invalid_cobs"))
    embedded_zero_raw = frame_raw(message_type=0, request_id=1, payload=b"")
    expected_crc = crc16_ccitt_false(embedded_zero_raw[:-2])
    if embedded_zero_raw[-2:] != expected_crc.to_bytes(2, "little"):
        raise AssertionError("embedded-zero case must carry a valid raw-frame CRC")
    # The legacy tolerant decoder copied this zero as raw flags, then added
    # the next block's implicit zero as message_type, yielding a valid frame.
    embedded_zero_block = b"\x03" + embedded_zero_raw[:2] + cobs_encode(embedded_zero_raw[3:])
    lines.append(invalid_frame("COBS_ZERO_IN_DATA", embedded_zero_block + b"\x00", "invalid_cobs"))
    lines.append(invalid_frame("COBS_RAW_FRAME_TOO_SHORT", wire_frame(b"\x01"), "input_too_short"))

    lines.append(
        invalid_frame(
            "UNSUPPORTED_VERSION_2",
            wire_frame(frame_raw(version=2, message_type=0x14, payload=ping_payload)),
            "unsupported_version:2",
        )
    )
    lines.append(
        invalid_frame(
            "RESERVED_FLAGS_08",
            wire_frame(frame_raw(flags=0x08, message_type=0x14, payload=ping_payload)),
            "reserved_flags:8",
        )
    )

    header = bytes((1, 0, 0x14)) + (11).to_bytes(2, "little")
    truncated_uleb_body = header + b"\x80"
    lines.append(
        invalid_frame(
            "ULEB_TRUNCATED",
            wire_frame(truncated_uleb_body + crc16_ccitt_false(truncated_uleb_body).to_bytes(2, "little")),
            "truncated_uleb",
        )
    )
    overflow_uleb = b"\xff\xff\xff\xff\x10"
    overflow_uleb_body = header + overflow_uleb
    lines.append(
        invalid_frame(
            "ULEB_OVERFLOW",
            wire_frame(overflow_uleb_body + crc16_ccitt_false(overflow_uleb_body).to_bytes(2, "little")),
            "uleb_overflow",
        )
    )

    mismatch_body = header + b"\x01"  # Declares one payload byte, carries none.
    lines.append(
        invalid_frame(
            "PAYLOAD_LENGTH_MISMATCH",
            wire_frame(mismatch_body + crc16_ccitt_false(mismatch_body).to_bytes(2, "little")),
            "payload_length_mismatch",
        )
    )

    invalid_name_payload = b"\x01\x01\x01\xff" + (12).to_bytes(4, "little")
    lines.append(
        record(
            "HELLO_INVALID_UTF8",
            "hello",
            wire_frame(frame_raw(message_type=0x01, payload=invalid_name_payload)),
            "error=invalid_utf8",
        )
    )
    short_hello_payload = b"\x01\x01\x03a"
    lines.append(
        record(
            "HELLO_TRUNCATED_PAYLOAD",
            "hello",
            wire_frame(frame_raw(message_type=0x01, payload=short_hello_payload)),
            "error=input_too_short",
        )
    )

    # Remaining public BVM01 payload decoders. Inputs and expected bytes come
    # from this Python serializer, not the Rust consumer under test.
    hello_ack = b"\x01" + text_field("luna-board") + text_field("bvm-runtime") + u32(0x1234ABCD) + u32(0x01020304) + u16(1024)
    lines.extend((
        payload_vector("HELLO_ACK_V1", "hello_ack", hello_ack, semantic="1,6c756e612d626f617264,62766d2d72756e74696d65,305441741,16909060,1024"),
        payload_vector("HELLO_ACK_TRUNCATED", "hello_ack", hello_ack[:-1], "input_too_short"),
        payload_vector("HELLO_ACK_INVALID_UTF8", "hello_ack", b"\x01\x01\xff", "invalid_utf8"),
        payload_vector("HELLO_ACK_TRAILING", "hello_ack", hello_ack + b"\x00", "trailing_bytes"),
    ))

    capability = u16(0x7001) + b"\x01" + u16(0x0003) + text_field("program.ram_exec")
    lines.extend((
        payload_vector("CAPABILITY_V1", "capability", capability, semantic="28673,1,3,70726f6772616d2e72616d5f65786563"),
        payload_vector("CAPABILITY_TRUNCATED", "capability", capability[:-1], "input_too_short"),
        payload_vector("CAPABILITY_INVALID_UTF8", "capability", u16(0x7001) + b"\x01" + u16(3) + b"\x01\xff", "invalid_utf8"),
        payload_vector("CAPABILITY_TRAILING", "capability", capability + b"\x00", "trailing_bytes"),
    ))

    caps_header = text_field("board-x") + text_field("runtime-y") + u32(0x10000) + b"\x20\x10\x01\x00"
    lines.extend((
        payload_vector("CAPS_HEADER_V1", "caps_header", caps_header, semantic="626f6172642d78,72756e74696d652d79,65536,32,16,1,0"),
        payload_vector("CAPS_HEADER_TRUNCATED", "caps_header", caps_header[:-1], "truncated_uleb"),
        payload_vector("CAPS_HEADER_INVALID_BOOL", "caps_header", caps_header[:-2] + b"\x02\x00", "invalid_bool:2"),
        payload_vector("CAPS_HEADER_INVALID_UTF8", "caps_header", b"\x01\xff", "invalid_utf8"),
    ))

    program_begin = u16(7) + b"\x01" + u32(4096) + u32(0xDEADBEEF)
    lines.extend((
        payload_vector("PROGRAM_BEGIN_V1", "program_begin", program_begin, semantic="7,1,4096,3735928559"),
        payload_vector("PROGRAM_BEGIN_TRUNCATED", "program_begin", program_begin[:-1], "input_too_short"),
        payload_vector("PROGRAM_BEGIN_UNSUPPORTED_FORMAT", "program_begin", u16(7) + b"\x02" + u32(4096) + u32(0), "unsupported_value:2"),
        payload_vector("PROGRAM_BEGIN_TRAILING", "program_begin", program_begin + b"\x00", "trailing_bytes"),
    ))

    program_chunk = u16(7) + u32(128) + byte_array(b"\x00\x01\x02\xFE")
    lines.extend((
        payload_vector("PROGRAM_CHUNK_V1", "program_chunk", program_chunk, semantic="7,128,000102fe"),
        payload_vector("PROGRAM_CHUNK_TRUNCATED", "program_chunk", program_chunk[:-1], "input_too_short"),
        payload_vector("PROGRAM_CHUNK_TRUNCATED_LENGTH", "program_chunk", u16(7) + u32(128) + b"\x80", "truncated_uleb"),
        payload_vector("PROGRAM_CHUNK_TRAILING", "program_chunk", program_chunk + b"\x00", "trailing_bytes"),
    ))

    program_end = u16(7)
    lines.extend((
        payload_vector("PROGRAM_END_V1", "program_end", program_end, semantic="7"),
        payload_vector("PROGRAM_END_TRUNCATED", "program_end", b"\x07", "input_too_short"),
        payload_vector("PROGRAM_END_TRAILING", "program_end", program_end + b"\x00", "trailing_bytes"),
    ))

    run_request = u16(7) + b"\x05" + u32(1000) + u32(250)
    lines.extend((
        payload_vector("RUN_REQUEST_V1", "run_request", run_request, semantic="7,5,1000,250"),
        payload_vector("RUN_REQUEST_TRUNCATED", "run_request", run_request[:-1], "input_too_short"),
        payload_vector("RUN_REQUEST_RESERVED_FLAGS", "run_request", u16(7) + b"\x08" + u32(1000) + u32(250), "reserved_flags:8"),
        payload_vector("RUN_REQUEST_TRAILING", "run_request", run_request + b"\x00", "trailing_bytes"),
    ))

    run_report_header = u16(7) + b"\x03" + u32(995) + u32(249) + b"\x02\x01\x00"
    lines.extend((
        payload_vector("RUN_REPORT_HEADER_V1", "run_report_header", run_report_header, semantic="7,3,995,249,2,1,0"),
        payload_vector("RUN_REPORT_HEADER_TRUNCATED", "run_report_header", run_report_header[:-1], "truncated_uleb"),
        payload_vector("RUN_REPORT_HEADER_UNSUPPORTED_STATUS", "run_report_header", u16(7) + b"\x05" + u32(0) + u32(0) + b"\x00\x00\x00", "unsupported_value:5"),
    ))

    store_program = u16(7) + b"\x02\x02"
    lines.extend((
        payload_vector("STORE_PROGRAM_V1", "store_program", store_program, semantic="7,2,2"),
        payload_vector("STORE_PROGRAM_TRUNCATED", "store_program", store_program[:-1], "input_too_short"),
        payload_vector("STORE_PROGRAM_INVALID_POLICY", "store_program", u16(7) + b"\x02\x03", "unsupported_value:3"),
        payload_vector("STORE_PROGRAM_TRAILING", "store_program", store_program + b"\x00", "trailing_bytes"),
    ))

    error_payload = u16(4) + u16(12) + u16(7) + u32(0xFFFF_FFFF) + text_field("bad opcode")
    lines.extend((
        payload_vector("ERROR_PAYLOAD_V1", "error", error_payload, semantic="4,12,7,4294967295,626164206f70636f6465"),
        payload_vector("ERROR_PAYLOAD_TRUNCATED", "error", error_payload[:-1], "input_too_short"),
        payload_vector("ERROR_PAYLOAD_INVALID_UTF8", "error", u16(4) + u16(12) + u16(7) + u32(1) + b"\x01\xff", "invalid_utf8"),
        payload_vector("ERROR_PAYLOAD_TRAILING", "error", error_payload + b"\x00", "trailing_bytes"),
    ))

    pong_payload = u32(0xA1B2C3D4)
    lines.extend((
        payload_vector("PONG_V1", "pong", pong_payload, semantic="2712847316"),
        payload_vector("PONG_TRUNCATED", "pong", pong_payload[:-1], "input_too_short"),
        payload_vector("PONG_TRAILING", "pong", pong_payload + b"\x00", "trailing_bytes"),
    ))

    values = (
        ("UNIT", b"\x00", "unit"),
        ("BOOL_FALSE", b"\x01\x00", "bool,0"),
        ("BOOL_TRUE", b"\x01\x01", "bool,1"),
        ("U8", b"\x02\xff", "u8,255"),
        ("U16", b"\x03\x34\x12", "u16,4660"),
        ("U32", b"\x04\x78\x56\x34\x12", "u32,305419896"),
        ("I16", b"\x05\x00\x80", "i16,-32768"),
        ("HANDLE", b"\x06\x34\x12", "handle,4660"),
        ("BYTES", b"\x07" + byte_array(b"\x00\xff"), "bytes,00ff"),
        ("STRING", b"\x08" + text_field("µ"), "string,c2b5"),
    )
    for suffix, value_bytes, semantic in values:
        lines.append(payload_vector(f"VALUE_{suffix}", "value", value_bytes, semantic=semantic))
    lines.extend((
        payload_vector("VALUE_UNSUPPORTED_TAG", "value", b"\x09", "unsupported_value:9"),
        payload_vector("VALUE_INVALID_BOOL", "value", b"\x01\x02", "invalid_bool:2"),
        payload_vector("VALUE_TRUNCATED", "value", b"\x04\x01", "input_too_short"),
        payload_vector("VALUE_TRUNCATED_BYTES", "value", b"\x07\x02\x01", "input_too_short"),
        payload_vector("VALUE_INVALID_UTF8", "value", b"\x08\x01\xff", "invalid_utf8"),
        payload_vector("VALUE_TRAILING", "value", b"\x00\x00", "trailing_bytes"),
    ))

    lines.append(
        record(
            "PING_TRUNCATED_PAYLOAD",
            "ping",
            wire_frame(frame_raw(message_type=0x14, payload=b"\x01\x02\x03")),
            "error=input_too_short",
        )
    )
    lines.append(
        record(
            "PING_TRAILING_PAYLOAD_BYTE",
            "ping",
            wire_frame(frame_raw(message_type=0x14, payload=ping_payload + b"\x00")),
            "error=trailing_bytes",
        )
    )
    return "".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true", help="write the independently generated fixture")
    mode.add_argument("--check", action="store_true", help="fail unless the committed fixture is current")
    args = parser.parse_args()
    expected = corpus_text()

    if args.write:
        VECTORS.write_text(expected, encoding="utf-8", newline="\n")
        return 0

    try:
        actual = VECTORS.read_text(encoding="utf-8")
    except OSError as error:
        print(f"cannot read {VECTORS}: {error}", file=sys.stderr)
        return 1
    if actual != expected:
        print(f"{VECTORS} differs from the independent reference; run --write after review", file=sys.stderr)
        return 1
    print("BVM01 protocol corpus matches independent Python reference")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

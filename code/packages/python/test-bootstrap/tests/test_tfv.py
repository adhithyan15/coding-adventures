"""Tests for TFV line format parser and serializer."""

import pytest

from coding_adventures_test_bootstrap.tfv import (
    HEADER,
    MAX_DEPTH,
    MAX_INPUT_BYTES,
    MAX_INT_DIGITS,
    TFV_NULL,
    TfvBool,
    TfvBytes,
    TfvError,
    TfvF64,
    TfvInt,
    TfvList,
    TfvMap,
    TFVRecord,
    TfvRecord,
    TfvText,
    canonical_f64_bits,
    encode_tfv_file,
    encode_tfv_record,
    encode_tfv_value,
    format_record,
    format_tfv,
    format_value,
    parse_tfv,
    parse_tfv_file,
    parse_tfv_value,
    to_tfv_value,
    values_equal,
)


def test_format_value_primitives() -> None:
    assert format_value(None) == "N"
    assert format_value(True) == "T"
    assert format_value(False) == "F"
    assert format_value(0) == "I0"
    assert format_value(42) == "I42"
    assert format_value(-10) == "I-10"
    assert format_value(b"abc") == "X616263"
    assert format_value("hello") == "S68656c6c6f"

    # Float IEEE-754 hex
    f_str = format_value(1.0)
    assert f_str.startswith("D")
    assert len(f_str) == 17  # 'D' + 16 hex chars

    # List & Map
    assert format_value([]) == "L0"
    assert format_value([1, True]) == "L2 I1 T"
    assert format_value({}) == "M0"
    assert format_value({"a": 1}) == "M1 S61 I1"


def test_format_value_errors() -> None:
    with pytest.raises(TypeError):
        format_value(object())

    with pytest.raises(ValueError, match="MAX_INT_DIGITS"):
        huge_int = int("9" * (MAX_INT_DIGITS + 10))
        format_value(huge_int)

    with pytest.raises(ValueError, match="MAX_DEPTH"):
        nested: list[object] = []
        curr = nested
        for _ in range(MAX_DEPTH + 5):
            new_list: list[object] = []
            curr.append(new_list)
            curr = new_list
        format_value(nested)


def test_format_and_parse_tfv_roundtrip() -> None:
    records = [
        TFVRecord(
            record_id="pkg/test-1",
            fields={
                "op": "equal",
                "val": 123,
                "flag": True,
                "raw": b"\x01\x02",
                "ratio": 3.1415,
                "none": None,
                "list": [1, 2, 3],
                "dict": {"k": "v"},
            },
        ),
        TFVRecord(
            record_id="pkg/test-2",
            fields={"empty_l": [], "empty_m": {}},
        ),
    ]

    tfv_text = format_tfv(records)
    parsed = parse_tfv(tfv_text)

    assert len(parsed) == 2
    assert parsed[0].record_id == "pkg/test-1"
    assert parsed[0].fields["op"] == "equal"
    assert parsed[0].fields["val"] == 123
    assert parsed[0].fields["flag"] is True
    assert parsed[0].fields["raw"] == b"\x01\x02"
    assert abs(parsed[0].fields["ratio"] - 3.1415) < 1e-6
    assert parsed[0].fields["none"] is None
    assert parsed[0].fields["list"] == [1, 2, 3]
    assert parsed[0].fields["dict"] == {"k": "v"}

    assert parsed[1].record_id == "pkg/test-2"
    assert parsed[1].fields["empty_l"] == []
    assert parsed[1].fields["empty_m"] == {}


def test_parse_tfv_errors() -> None:
    assert parse_tfv("") == []
    assert parse_tfv("   \n  ") == []

    with pytest.raises(ValueError, match="Invalid TFV header"):
        parse_tfv("tfv 2\nsomething")

    with pytest.raises(ValueError, match="Malformed TFV record"):
        parse_tfv(f"{HEADER}\nonly_one_token")

    with pytest.raises(ValueError, match="Expected R<count>"):
        parse_tfv(f"{HEADER}\nrec_id NOT_R")

    with pytest.raises(ValueError, match="Expected K<name>"):
        parse_tfv(f"{HEADER}\nrec_id R1 NOT_K I1")

    with pytest.raises(ValueError, match="Unexpected end of tokens"):
        parse_tfv(f"{HEADER}\nrec_id R1 Kfield")

    with pytest.raises(ValueError, match="Unknown TFV tag"):
        parse_tfv(f"{HEADER}\nrec_id R1 Kfield Zbadtag")

    with pytest.raises(ValueError, match="canonical integer"):
        parse_tfv(f"{HEADER}\nrec_id R1 Kfield I042")

    with pytest.raises(ValueError, match="Float must have exactly 16 hex"):
        parse_tfv(f"{HEADER}\nrec_id R1 Kfield D1234")


def test_format_record() -> None:
    rec = TFVRecord("test/rec", {"x": 5})
    assert format_record(rec) == "test/rec R1 Kx I5"


def test_format_record_rejections() -> None:
    with pytest.raises(ValueError, match="Invalid record_id"):
        format_record(TFVRecord("", {"x": 1}))
    with pytest.raises(ValueError, match="Invalid record_id"):
        format_record(TFVRecord("rec with space", {"x": 1}))
    with pytest.raises(ValueError, match="Invalid record_id"):
        format_record(TFVRecord("rec\nnewline", {"x": 1}))
    with pytest.raises(ValueError, match="Invalid field key"):
        format_record(TFVRecord("rec", {"": 1}))
    with pytest.raises(ValueError, match="Invalid field key"):
        format_record(TFVRecord("rec", {"key with space": 1}))
    with pytest.raises(ValueError, match="Invalid field key"):
        format_record(TFVRecord("rec", {"key\nnewline": 1}))


def test_parse_tfv_cwe400_and_canonical_strictness() -> None:
    # MAX_INPUT_BYTES
    huge_input = HEADER + "\n" + "x" * (MAX_INPUT_BYTES + 10)
    with pytest.raises(ValueError, match="exceeds MAX_INPUT_BYTES"):
        parse_tfv(huge_input)

    # N, T, F must not have body
    with pytest.raises(ValueError, match="Unexpected body for tag N"):
        parse_tfv(f"{HEADER}\nrec R1 Kk Nextra")
    with pytest.raises(ValueError, match="Unexpected body for tag T"):
        parse_tfv(f"{HEADER}\nrec R1 Kk Ttrue")
    with pytest.raises(ValueError, match="Unexpected body for tag F"):
        parse_tfv(f"{HEADER}\nrec R1 Kk Ffalse")

    # Canonical integers
    with pytest.raises(ValueError, match="Empty integer body"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I")
    with pytest.raises(ValueError, match="Invalid canonical integer: -0"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I-0")
    with pytest.raises(ValueError, match="Invalid canonical integer"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I+1")
    with pytest.raises(ValueError, match="Invalid canonical integer"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I1_000")
    with pytest.raises(ValueError, match="Leading zero"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I-01")
    with pytest.raises(ValueError, match="Leading zero"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I01")
    with pytest.raises(ValueError, match="exceeds MAX_INT_DIGITS"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I" + "9" * (MAX_INT_DIGITS + 5))
    with pytest.raises(ValueError, match="exceeds MAX_INT_DIGITS"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I-" + "9" * (MAX_INT_DIGITS + 5))
    with pytest.raises(ValueError):
        parse_tfv(f"{HEADER}\nrec R1 Kk I-")
    with pytest.raises(ValueError):
        parse_tfv(f"{HEADER}\nrec R1 Kk I-abc")
    with pytest.raises(ValueError):
        parse_tfv(f"{HEADER}\nrec R1 Kk Iabc")

    # Canonical L and M count
    with pytest.raises(ValueError, match="Invalid non-negative integer for L count"):
        parse_tfv(f"{HEADER}\nrec R1 Kk L-1")
    with pytest.raises(ValueError, match="Leading zero in L count"):
        parse_tfv(f"{HEADER}\nrec R1 Kk L01 I1")
    with pytest.raises(ValueError, match="Invalid non-negative integer for M count"):
        parse_tfv(f"{HEADER}\nrec R1 Kk M-1")

    # Canonical R field count
    with pytest.raises(
        ValueError, match="Invalid non-negative integer for R field count"
    ):
        parse_tfv(f"{HEADER}\nrec R-1 Kk I1")
    with pytest.raises(ValueError, match="Leading zero in R field count"):
        parse_tfv(f"{HEADER}\nrec R01 Kk I1")

    # Trailing tokens
    with pytest.raises(ValueError, match="Trailing tokens"):
        parse_tfv(f"{HEADER}\nrec R0 extra_token")
    with pytest.raises(ValueError, match="Trailing tokens"):
        parse_tfv(f"{HEADER}\nrec R1 Kk I1 extra_token")

    # Empty field key
    with pytest.raises(ValueError, match="Invalid field key"):
        parse_tfv(f"{HEADER}\nrec R1 K I1")


def test_hex_bodies_must_be_even_length_lowercase() -> None:
    """TF01: uppercase, odd-length and space-separated hex are all rejected."""
    for bad in (
        "tfv 1\nr R1 Kdata XFF\n",
        "tfv 1\nr R1 Kdata Xf\n",
        "tfv 1\nr R1 Kdata S4G\n",
        "tfv 1\nr R1 Kdata DBFF0000000000000\n",
    ):
        with pytest.raises(ValueError):
            parse_tfv(bad)
    assert parse_tfv("tfv 1\nr R1 Kdata Xff\n")[0].fields["data"] == b"\xff"
    assert parse_tfv("tfv 1\nr R1 Kdata X\n")[0].fields["data"] == b""


def test_strict_tf01_parse_and_roundtrip_rules() -> None:
    # Header-only (with and without trailing newline) is accepted with 0 records
    assert parse_tfv_file("tfv 1") == []
    assert parse_tfv_file("tfv 1\n") == []

    # Comments (even with \r inside comment) and blank lines are skipped
    doc = (
        "tfv 1\n"
        "# a comment with \r inside is allowed\n"
        "\n"
        "rec/1 R4 Ka N Kb D8000000000000000 Kc M1 L1 I1 S6f6b Kd X00ff\n"
    )
    records = parse_tfv_file(doc)
    assert len(records) == 1
    assert records[0].id == "rec/1"
    assert records[0].field("a") == TFV_NULL
    assert records[0].field("b") == TfvF64(0x8000_0000_0000_0000)
    assert records[0].field("missing") is None
    assert records[0].fields_dict()["d"] == TfvBytes(b"\x00\xff")
    assert (
        encode_tfv_file(records)
        == "tfv 1\nrec/1 R4 Ka N Kb D8000000000000000 Kc M1 L1 I1 S6f6b Kd X00ff\n"
    )


def test_strict_tf01_rejections_tf01_section_8_1() -> None:
    rejected = [
        "",
        "\n",
        "\ufefftfv 1\n",
        "tfv 1\r\n",
        "tfv 1\nr R0\r\n",
        "tfv 1\n r R0\n",
        "tfv 1\nr R0 \n",
        "tfv 1\nr  R0\n",
        "tfv 1\nr\tR0\n",
        "tfv 1\nr\u00a0R0\n",
        "tfv 1\n# ok\nr R0\nr R0\n",
        "tfv 1\nr R1 Ka I\u0662\n",  # Arabic-Indic digit
        "tfv 1\nr R1 Ka I-0\n",
        "tfv 1\nr R1 Ka I01\n",
        "tfv 1\nr R1 Ka I-01\n",
        "tfv 1\nr R01 Ka I1\n",
        "tfv 1\nr R1 Ka L01 I1\n",
        "tfv 1\nr R1 Ka D7ff800000000000\n",
        "tfv 1\nr R1 Ka XFF\n",
        "tfv 1\nr R1 Ka Seda080\n",  # UTF-8 surrogate
        "tfv 1\nr R1 Ka Sc080\n",  # UTF-8 overlong
        "tfv 1\nr R1 Ka M2 D7ff8000000000000 N D7ff0000000000001 T\n",  # dup NaN key
        "tfv 1\nr R1 Ka " + "L1 " * 65 + "N\n",  # depth 65
        "tfv 1\nr R1 Ka I" + "9" * 1001 + "\n",
        "tfv 1\nr R1 Ka L" + "9" * 25 + "\n",
    ]
    for doc in rejected:
        with pytest.raises(TfvError):
            parse_tfv_file(doc)

    # Depth 64 (outermost container = depth 1) is accepted
    depth64 = "tfv 1\nr R1 Ka " + "L1 " * 64 + "N\n"
    parsed64 = parse_tfv_file(depth64)
    assert encode_tfv_file(parsed64) == depth64

    # Huge input size
    with pytest.raises(TfvError, match="MAX_INPUT_BYTES"):
        parse_tfv_file("tfv 1\n" + "a" * (MAX_INPUT_BYTES + 1))


def test_tfv_value_constructors_conversion_and_equivalence() -> None:
    assert canonical_f64_bits(0x7FF0_0000_0000_0001) == 0x7FF8_0000_0000_0000
    assert canonical_f64_bits(0x8000_0000_0000_0000) == 0x8000_0000_0000_0000

    assert parse_tfv_value("L2 T F") == TfvList([TfvBool(True), TfvBool(False)])
    for bad_val in ("", "N extra", "N\n", " N"):
        with pytest.raises(TfvError):
            parse_tfv_value(bad_val)

    native = {
        "n": None,
        "b": True,
        "i": 42,
        "f": -0.0,
        "raw": b"\xab",
        "lst": [1, 2],
    }
    tv = to_tfv_value(native)
    assert isinstance(tv, TfvMap)
    assert to_tfv_value(tv) is tv
    assert values_equal(tv, to_tfv_value(native))
    assert encode_tfv_value(TfvMap([])) == "M0"
    assert encode_tfv_value(TfvList([])) == "L0"

    with pytest.raises(TfvError, match="deep-equal keys"):
        TfvMap(
            [
                (TfvF64(0x7FF8_0000_0000_0000), TfvInt(1)),
                (TfvF64(0x7FF0_0000_0000_0001), TfvInt(2)),
            ]
        )
    with pytest.raises(TypeError):
        TfvBool(1)  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        TfvInt(True)
    with pytest.raises(ValueError):
        TfvInt(int("9" * 1001))
    with pytest.raises(TypeError):
        TfvF64(True)
    with pytest.raises(ValueError):
        TfvF64(1 << 64)
    with pytest.raises(TypeError):
        TfvF64.from_float(1)  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        TfvBytes("abc")  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        TfvText(b"abc")  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        to_tfv_value(object())
    with pytest.raises(TfvError):
        encode_tfv_record("bad id", ())
    with pytest.raises(TfvError):
        encode_tfv_record("ok", (("BadField", TFV_NULL),))
    with pytest.raises(TfvError):
        encode_tfv_record("ok", (("a", TFV_NULL), ("a", TFV_NULL)))
    with pytest.raises(TfvError):
        encode_tfv_file([TfvRecord("dup", ()), TfvRecord("dup", ())])

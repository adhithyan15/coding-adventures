"""Owned synthetic checks for canonical artifact transport."""

from __future__ import annotations

import dis
import hashlib
import json
import math
import sys
from copy import deepcopy
from dataclasses import replace

import pytest
from sensor_gap_baseline import FeatureScaler
from sensor_gap_task import ModelFeatures, SensorRow

from sensor_gap_comparison import (
    ArtifactBaselineLock,
    ArtifactDatasetProvenance,
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    ArtifactExportResult,
    ArtifactExportState,
    CandidateAttempt,
    CheckpointSlot,
    ScoreSummary,
    UciCandidateAttempt,
    UciScoreRecord,
    export_artifact,
    replay_artifact,
)
from sensor_gap_comparison.artifact import (
    MAX_ARTIFACT_BYTES,
    ValidatedArtifactEnvelope,
    ValidatedCheckpoint,
    encode_artifact,
    read_artifact,
    read_validated_artifact,
    validate_checkpoint_triplet,
)

_OWNED_CHECKPOINT_DIGESTS = (
    "9dbc8b5a6d7a60331ac9d03114d0d20aa7a4e8a277a4b8846af0a308bbe735a0",
    "51ad6079ced3a9e4baf7f31b2e1443dfaa2389304b326aa29a5a63a7ad3c9c75",
    "457d612e951020898daddcfafbd7917c2fbba843147547d66e5b534fa0b23324",
)


def _owned_document(payload: str = "synthetic fixture") -> dict:
    """Use only caller-owned data; no public corpus enters this contract test."""
    return {
        "kind": "sensor-gap-artifact-test-v1",
        "fixture": {"source": "owned-synthetic", "payload": payload},
    }


def _owned_checkpoint_document(step: int) -> dict:
    """Construct a tiny, invented DenseNetwork tanh4 checkpoint document."""
    return {
        "format": "coding-adventures-dense",
        "version": 1,
        "step": step,
        "layers": [
            {
                "activation": "tanh",
                "weights": [[0.0, 0.0, 0.0, 0.0] for _ in range(8)],
                "biases": [0.0, 0.0, 0.0, 0.0],
            },
            {
                "activation": "linear",
                "weights": [[0.0] for _ in range(4)],
                "biases": [0.0],
            },
        ],
    }


def _owned_checkpoint_triplet() -> tuple[list[dict], tuple[str, str, str]]:
    slots = [
        {
            "checkpoint": _owned_checkpoint_document(step),
            "sha256": digest,
            "step": step,
        }
        for step, digest in zip((0, 128, 256), _OWNED_CHECKPOINT_DIGESTS, strict=True)
    ]
    return slots, _OWNED_CHECKPOINT_DIGESTS


def _independent_checkpoint_digest(document: dict) -> str:
    """A test-only stdlib canonical oracle, independent of the artifact API."""
    canonical = json.dumps(
        document,
        ensure_ascii=False,
        allow_nan=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    return hashlib.sha256(canonical).hexdigest()


def _accepted_wire_triplet() -> tuple[list[dict], tuple[str, str, str]]:
    slots, expected = _owned_checkpoint_triplet()
    envelope_bytes = encode_artifact({"checkpoints": slots})
    envelope = read_artifact(
        envelope_bytes, expected_sha256=hashlib.sha256(envelope_bytes).hexdigest()
    )
    return envelope["checkpoints"], expected


def _owned_envelope() -> dict:
    """Build a small fully owned example with no source observation values."""
    checkpoints, _ = _owned_checkpoint_triplet()
    series_id = "owned-synthetic-development-0"
    anchor_temperatures = [20.0, 21.0, 22.0, 19.5, 23.0, 24.0, 25.0, 26.0, 27.0]
    anchor_humidities = [30.0, 31.0, 32.0, 33.0, 34.0, 35.0, 36.0, 37.0, 38.0]
    neighbors = [
        20.0,
        21.0,
        22.0,
        23.0,
        24.0,
        25.0,
        26.0,
        30.0,
        31.0,
        32.0,
        33.0,
        34.0,
        35.0,
        36.0,
    ]
    return {
        "artifact_version": 1,
        "source": {
            "comparison_identity": "uci-374/indoor-v1/real-synthetic-mixed-v1",
            "preprocessing_identity": (
                "sensor-gap-baseline/features-v1/population-v1/residual-v1"
            ),
            "source_sha256": "0" * 64,
            "wheel_sha256": "1" * 64,
        },
        "dataset": {
            "dataset_id": 374,
            "member_name": "energydata_complete.csv",
            "member_bytes": 11_979_363,
            "member_sha256": (
                "2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d"
            ),
            "archive_sha256": (
                "2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a"
            ),
            "citation": "Candanedo (2017), UCI DOI 10.24432/C5VC8G",
            "article_doi": "10.1016/j.enbuild.2017.01.083",
            "source_uri": "https://archive.ics.uci.edu/dataset/374/appliances+energy+prediction",
            "license_uri": "https://creativecommons.org/licenses/by/4.0/",
            "timezone": "UNKNOWN",
            "modifications": [
                "Canonical CSV member bytes verified before parsing.",
                "Loaded source rows [0, 8640) in original order without rounding.",
                "Excluded outdoor T6 and RH_6 from indoor sensor rows.",
                "Excluded weather, appliance and lights columns from task features.",
                "Source timestamps are naive text; timezone is unknown.",
            ],
        },
        "split": {
            "training": "train",
            "selection": "validation",
            "development": "development",
        },
        "generator": {
            "identity": "sensor-gap-task/synthetic-v1/panel-v1",
            "version": 1,
        },
        "masked_channels": ["T4", "RH_4"],
        "feature_order": [
            "preceding_T4",
            "elapsed_steps",
            "median_temperature_change",
            "median_humidity_change",
            "T5_change",
            "T3_change",
            "RH_5_change",
            "temperature_change_mad",
        ],
        "feature_units": [
            "degC",
            "steps",
            "degC",
            "percent",
            "degC",
            "degC",
            "percent",
            "degC",
        ],
        "scaler": {"means": [0.0] * 8, "scales": [1.0] * 8},
        "residual": {
            "formula": "T4 - preceding_T4",
            "anchor": "preceding_T4",
            "unit": "degC",
        },
        "specimen": {
            "family": "tanh4",
            "arm": "synthetic",
            "seed": 7,
            "widths": [8, 4, 1],
            "activations": ["tanh", "linear"],
        },
        "comparison": {
            "specimen_mae_c": 0.25,
            "family_mean_mae_c": 0.3,
            "strongest_simple_baseline": {
                "family": "neighbor-change",
                "mae_c": 0.4,
            },
        },
        "evaluation": {
            "identity": "owned-synthetic-development-v1",
            "split": "development",
        },
        "development_example": {
            "series_id": series_id,
            "gap_start_step": 48,
            "gap_steps": 3,
            "masked_channels": ["T4", "RH_4"],
            "anchor": {
                "series_id": series_id,
                "step": 47,
                "temperatures_c": anchor_temperatures,
                "humidities_percent": anchor_humidities,
            },
            "features": [
                {
                    "neighbors": neighbors,
                    "preceding_t4_c": 19.5,
                    "elapsed_steps": index + 1,
                }
                for index in range(3)
            ],
        },
        "checkpoints": checkpoints,
    }


def _owned_envelope_wire(document: dict) -> tuple[bytes, str]:
    encoded = encode_artifact(document)
    return encoded, hashlib.sha256(encoded).hexdigest()


def test_encoding_is_canonical_and_readback_uses_independent_digest():
    document = _owned_document()
    encoded = encode_artifact(document)
    digest = hashlib.sha256(encoded).hexdigest()

    assert encoded == encode_artifact(document)
    expected = json.dumps(document, sort_keys=True, separators=(",", ":")).encode()
    assert encoded == expected
    assert read_artifact(encoded, expected_sha256=digest) == document


@pytest.mark.skipif(sys.implementation.name != "cpython", reason="uses opcode tracing")
def test_public_encoder_reuses_fixed_escape_table():
    from sensor_gap_comparison.artifact import _CappedWriter

    values = [
        '"',
        "\\",
        "\b",
        "\f",
        "\n",
        "\r",
        "\t",
        "\x00",
        "\x01",
        "\x1b",
        "\x1f",
        "café漢🙂",
        "v",
    ]
    document = {"k": values}
    expected = json.dumps(
        document,
        ensure_ascii=False,
        allow_nan=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    string_code = _CappedWriter._string.__code__
    key_map_offsets = {
        instruction.offset
        for instruction in dis.get_instructions(string_code)
        if instruction.opname == "BUILD_CONST_KEY_MAP"
    }
    key_map_builds = []
    string_calls = 0

    def trace(frame, event, _arg):
        nonlocal string_calls
        if frame.f_code is not string_code:
            return trace
        if event == "call":
            string_calls += 1
            frame.f_trace_lines = False
            frame.f_trace_opcodes = True
        elif event == "opcode" and frame.f_lasti in key_map_offsets:
            key_map_builds.append(frame.f_lasti)
        return trace

    current_frame = sys._getframe()
    previous_opcodes = current_frame.f_trace_opcodes
    previous_trace = sys.gettrace()
    current_frame.f_trace_opcodes = True
    try:
        sys.settrace(trace)
        encoded = encode_artifact(document)
    finally:
        sys.settrace(previous_trace)
        current_frame.f_trace_opcodes = previous_opcodes

    assert encoded == expected
    assert string_calls == len(values) + 1
    assert key_map_builds == []
    assert read_artifact(
        encoded, expected_sha256=hashlib.sha256(expected).hexdigest()
    ) == document



def test_canonical_emission_matches_json_for_escapes_unicode_and_numbers():
    document = {
        "α": 'quote " slash \\ controls \b\f\n\r\t\x01 braces {} []',
        "numbers": [True, None, -0.0, 1e20, 1e-8, -123456, 1.25],
    }
    encoded = encode_artifact(document)
    expected = json.dumps(
        document,
        ensure_ascii=False,
        allow_nan=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    assert encoded == expected
    assert (
        read_artifact(encoded, expected_sha256=hashlib.sha256(encoded).hexdigest())
        == document
    )


def test_public_encode_emits_finite_float_tokens_without_json_dispatch():
    values = [
        0.0, -0.0, 0.1, 1e-7, 1e20, float.fromhex("0x1p-1074"),
        sys.float_info.min, -sys.float_info.max,
    ]
    document = {"floats": values, "other": [False, True, 0]}
    expected = (
        b'{"floats":[0.0,-0.0,0.1,1e-07,1e+20,5e-324,'
        b'2.2250738585072014e-308,-1.7976931348623157e+308],"other":[false,true,0]}'
    )
    dumps_code = json.dumps.__code__
    dispatches = 0

    def observe(frame, event, _arg):
        nonlocal dispatches
        if event == "call" and frame.f_code is dumps_code:
            dispatches += 1

    previous = sys.getprofile()
    sys.setprofile(observe)
    try:
        encoded = encode_artifact(document)
    finally:
        sys.setprofile(previous)

    assert encoded == expected
    digest = hashlib.sha256(expected).hexdigest()
    restored = read_artifact(encoded, expected_sha256=digest)
    assert [value.hex() for value in restored["floats"]] == [
        value.hex() for value in values
    ]
    assert tuple(type(value) for value in restored["other"]) == (bool, bool, int)
    assert dispatches == 0


def test_finite_float_token_counts_toward_aggregate_wire_limit():
    fixed_wire = b'{"fill":"","float":-0.0}'
    fill = "x" * (MAX_ARTIFACT_BYTES - len(fixed_wire))
    expected = b'{"fill":"' + fill.encode() + b'","float":-0.0}'
    assert len(expected) == MAX_ARTIFACT_BYTES
    assert encode_artifact({"fill": fill, "float": -0.0}) == expected
    with pytest.raises(ValueError, match="artifact exceeds the 32 KiB byte limit"):
        encode_artifact({"fill": fill + "x", "float": -0.0})


def test_float_writer_keeps_nonfinite_and_subclass_refusals():
    class FloatSubclass(float):
        pass

    for value in (math.nan, math.inf, -math.inf):
        with pytest.raises(ValueError, match="artifact numbers must be finite"):
            encode_artifact({"value": value})
    with pytest.raises(ValueError, match="non-JSON"):
        encode_artifact({"value": FloatSubclass(1.0)})


def _observe_artifact_utf8_checks(operation, *args, **kwargs):
    from sensor_gap_comparison.artifact import _bounded_utf8_size

    code = _bounded_utf8_size.__code__
    counted = []
    ordinal_visits = 0

    def observe(frame, event, argument):
        nonlocal ordinal_visits
        if frame.f_code is code:
            if event == "call":
                counted.append(frame.f_locals["value"])
            elif event == "c_call" and argument is ord:
                ordinal_visits += 1

    saved = sys.getprofile()
    sys.setprofile(observe)
    try:
        output = operation(*args, **kwargs)
    finally:
        sys.setprofile(saved)
    return output, counted, ordinal_visits


@pytest.mark.parametrize("operation", ["encode", "read"])
def test_ascii_codec_does_not_walk_string_codepoints(operation):
    # Include the whole ASCII range so control escapes still count on the wire.
    document = {"owned-\x00-key": "".join(map(chr, range(128))), "empty": ""}
    canonical = json.dumps(
        document, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode("utf-8")
    if operation == "encode":
        output, counted, ordinal_visits = _observe_artifact_utf8_checks(
            encode_artifact, document
        )
        assert output == canonical
    else:
        output, counted, ordinal_visits = _observe_artifact_utf8_checks(
            read_artifact,
            canonical,
            expected_sha256=hashlib.sha256(canonical).hexdigest(),
        )
        assert output == document
    assert set(counted) == {*document, *document.values()}
    assert ordinal_visits == 0


@pytest.mark.parametrize("mixed", [False, True], ids=["ascii", "escapes-and-unicode"])
def test_scanner_does_not_encode_each_ascii_character(mixed):
    # Exercise the scanner through public readback with an independent wire.
    plain = "ab cd !#[]:;/{}~\x7f" * 128
    payload = plain
    if mixed:
        payload = f'{plain}"{plain}\\{plain}\x00{plain}🌱{plain}\n{plain}'
    document = {"fixture " + plain: payload, "empty": ""}
    data = json.dumps(
        document, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode("utf-8")

    encodes = 0

    def observe(frame, event, argument):
        nonlocal encodes
        if (
            event == "c_call"
            and frame.f_code.co_qualname == "_JsonScanner._string"
            and frame.f_globals["__name__"] == "sensor_gap_comparison.artifact"
            and argument.__name__ == "encode"
        ):
            encodes += 1

    previous = sys.getprofile()
    sys.setprofile(observe)
    try:
        result = read_artifact(data, expected_sha256=hashlib.sha256(data).hexdigest())
    finally:
        sys.setprofile(previous)

    assert result == document
    # Four escapes need at most two encodes each and one code point is non-ASCII.
    assert encodes <= (9 if mixed else 0)


@pytest.mark.parametrize(
    ("tail", "message"),
    [
        (rb'\q"}', "artifact JSON escape is invalid"),
        (rb'\u12xz"}', "artifact JSON Unicode escape is invalid"),
        (b"\\", "artifact JSON string escape is truncated"),
        (b'\x1f\\q"}', "artifact JSON string contains a control character"),
        (b"", "artifact JSON string is unterminated"),
        (rb'\u007f"}', "artifact bytes are not canonical"),
        (rb'\ud800"}', "artifact strings must be valid Unicode"),
    ],
)
def test_scanner_keeps_string_refusals_after_ascii_run(tail, message):
    data = b'{"fixture":"' + b"owned ascii {} [] " * 128 + tail
    with pytest.raises(ValueError) as caught:
        read_artifact(data, expected_sha256=hashlib.sha256(data).hexdigest())
    assert str(caught.value) == message


def test_writer_emits_long_unescaped_ascii_in_bounded_chunks():
    from sensor_gap_comparison.artifact import _CappedWriter

    key = "owned key \x7f" * 111
    value = "owned value []{}:;/" * 173
    document = {key: value}
    canonical = json.dumps(
        document, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode("utf-8")
    append_code = _CappedWriter._append.__code__
    string_code = _CappedWriter._string.__code__
    observed_lengths = []

    def observe(frame, event, argument):
        if (
            event == "call"
            and frame.f_code is append_code
            and frame.f_back is not None
            and frame.f_back.f_code is string_code
        ):
            observed_lengths.append(len(frame.f_locals["token"]))

    saved = sys.getprofile()
    sys.setprofile(observe)
    try:
        encoded = encode_artifact(document)
    finally:
        sys.setprofile(saved)

    assert encoded == canonical
    assert max(observed_lengths) <= 1024
    # The payloads use at most two and four chunks. Four more appends emit
    # their opening and closing quotes.
    assert len(observed_lengths) <= 10


def test_writer_plain_ascii_counts_quotes_and_object_syntax_at_wire_limit():
    payload = "x" * (MAX_ARTIFACT_BYTES - len(b'{"k":""}'))
    expected = json.dumps({"k": payload}, separators=(",", ":")).encode()
    assert len(expected) == MAX_ARTIFACT_BYTES
    assert encode_artifact({"k": payload}) == expected
    with pytest.raises(ValueError, match="artifact exceeds the 32 KiB byte limit"):
        encode_artifact({"k": payload + "x"})


def test_encoding_checks_each_string_token_once():
    # A multibyte token still needs the bounded UTF-8 walk before it is written.
    document = {"α": "🌱"}
    encoded, counted, ordinal_visits = _observe_artifact_utf8_checks(
        encode_artifact, document
    )
    assert encoded == '{"α":"🌱"}'.encode()
    assert ordinal_visits > 0
    assert counted == ["α", "🌱"]


def test_string_byte_bounds_keep_escape_expansion_and_surrogate_precedence():
    # With the 8-byte wrapper and one escaped NUL, the body fits exactly.
    payload = "x" * (MAX_ARTIFACT_BYTES - len(rb'{"k":"\u0000"}')) + "\x00"
    exact = encode_artifact({"k": payload})
    assert len(exact) == MAX_ARTIFACT_BYTES
    assert exact == json.dumps({"k": payload}, separators=(",", ":")).encode()
    with pytest.raises(ValueError, match="artifact exceeds the 32 KiB byte limit"):
        encode_artifact({"k": payload + "x"})
    with pytest.raises(ValueError, match="artifact string exceeds the byte limit"):
        encode_artifact({"k": "x" * (MAX_ARTIFACT_BYTES + 1)})

    with pytest.raises(ValueError, match="valid Unicode"):
        encode_artifact({"k": "x" * MAX_ARTIFACT_BYTES + "\ud800"})
    with pytest.raises(ValueError, match="artifact string exceeds the byte limit"):
        encode_artifact({"k": "x" * (MAX_ARTIFACT_BYTES + 1) + "\ud800"})


def test_readback_rejects_digest_mismatch_and_noncanonical_bytes():
    encoded = encode_artifact(_owned_document())
    with pytest.raises(ValueError, match="digest"):
        read_artifact(encoded, expected_sha256="0" * 64)

    noncanonical = json.dumps(_owned_document(), indent=2).encode()
    with pytest.raises(ValueError, match="canonical"):
        read_artifact(
            noncanonical, expected_sha256=hashlib.sha256(noncanonical).hexdigest()
        )


def test_readback_rejects_duplicate_json_fields_even_when_rehashed():
    duplicated = b'{"fixture":{},"fixture":{},"kind":"sensor-gap-artifact-test-v1"}'
    with pytest.raises(ValueError, match="duplicate"):
        read_artifact(
            duplicated, expected_sha256=hashlib.sha256(duplicated).hexdigest()
        )


def test_exact_size_is_accepted_and_one_byte_over_is_rejected():
    fixed = {"kind": "sensor-gap-artifact-test-v1", "fixture": {"payload": ""}}
    payload_size = MAX_ARTIFACT_BYTES - len(encode_artifact(fixed))
    exact_document = {
        "kind": fixed["kind"],
        "fixture": {"payload": "x" * payload_size},
    }
    exact = encode_artifact(exact_document)
    assert len(exact) == MAX_ARTIFACT_BYTES
    assert (
        read_artifact(exact, expected_sha256=hashlib.sha256(exact).hexdigest())
        == exact_document
    )
    with pytest.raises(ValueError, match="32 KiB"):
        encode_artifact(
            {"kind": fixed["kind"], "fixture": {"payload": "x" * (payload_size + 1)}}
        )

    one_over = exact + b" "
    with pytest.raises(ValueError, match="32 KiB"):
        read_artifact(one_over, expected_sha256=hashlib.sha256(one_over).hexdigest())


def test_encoding_rejects_nonfinite_non_json_and_oversized_collections():
    with pytest.raises(ValueError, match="finite"):
        encode_artifact({"value": float("nan")})
    with pytest.raises(ValueError, match="non-JSON"):
        encode_artifact({"value": {1, 2}})
    with pytest.raises(ValueError, match="item limit"):
        encode_artifact({"values": [0] * 513})
    with pytest.raises(ValueError, match="item limit"):
        encode_artifact({index: "x" for index in range(513)})
    with pytest.raises(ValueError, match="keys"):
        encode_artifact({1: "x"})
    with pytest.raises(ValueError, match="strings"):
        encode_artifact({"value": chr(0xD800)})
    with pytest.raises(ValueError, match="byte limit"):
        encode_artifact({"value": "x" * (MAX_ARTIFACT_BYTES + 1)})


def test_readback_rejects_invalid_type_digest_and_non_object_root():
    with pytest.raises(TypeError, match="immutable bytes"):
        read_artifact(bytearray(b"{}"), expected_sha256="0" * 64)
    with pytest.raises(ValueError, match="SHA-256"):
        read_artifact(b"{}", expected_sha256="not-a-digest")
    with pytest.raises(ValueError, match="SHA-256"):
        read_artifact(b"{}", expected_sha256="z" * 64)
    with pytest.raises(ValueError, match="SHA-256"):
        read_artifact(b"{}", expected_sha256=None)
    non_object = b"[]"
    with pytest.raises(ValueError, match="root"):
        read_artifact(
            non_object, expected_sha256=hashlib.sha256(non_object).hexdigest()
        )
    nonfinite = b'{"value":NaN}'
    with pytest.raises(ValueError, match="nonfinite"):
        read_artifact(nonfinite, expected_sha256=hashlib.sha256(nonfinite).hexdigest())


def test_readback_checks_valid_leaf_types_and_rejects_truncation():
    document = {"leaves": [None, False, 0, 2.5, "text"]}
    encoded = encode_artifact(document)
    digest = hashlib.sha256(encoded).hexdigest()
    assert read_artifact(encoded, expected_sha256=digest) == document
    truncated = encoded[:-1]
    with pytest.raises(ValueError, match="JSON"):
        read_artifact(truncated, expected_sha256=hashlib.sha256(truncated).hexdigest())


def test_readback_rejects_invalid_utf8_and_excessive_nesting():
    invalid_utf8 = b"\xff"
    with pytest.raises(ValueError, match="JSON"):
        read_artifact(
            invalid_utf8, expected_sha256=hashlib.sha256(invalid_utf8).hexdigest()
        )

    deeply_nested = ('{"v":' * 17 + "0" + "}" * 17).encode()
    with pytest.raises(ValueError, match="depth"):
        read_artifact(
            deeply_nested,
            expected_sha256=hashlib.sha256(deeply_nested).hexdigest(),
        )

    exact_depth = {"leaf": 0}
    for _ in range(15):
        exact_depth = {"nested": exact_depth}
    exact_bytes = encode_artifact(exact_depth)
    assert (
        read_artifact(
            exact_bytes, expected_sha256=hashlib.sha256(exact_bytes).hexdigest()
        )
        == exact_depth
    )

    too_deep = {"nested": exact_depth}
    with pytest.raises(ValueError, match="depth"):
        encode_artifact(too_deep)


def test_structural_scan_counts_containers_and_ignores_quoted_delimiters():
    string_document = {"payload": '"{}[],:\\ not structure ' + ("{" * 80)}
    encoded = encode_artifact(string_document)
    assert (
        read_artifact(encoded, expected_sha256=hashlib.sha256(encoded).hexdigest())
        == string_document
    )

    exact_items = {"items": [0] * 512}
    exact_bytes = encode_artifact(exact_items)
    assert (
        read_artifact(
            exact_bytes, expected_sha256=hashlib.sha256(exact_bytes).hexdigest()
        )
        == exact_items
    )

    too_many_array_items = b"[" + b",".join([b"0"] * 513) + b"]"
    with pytest.raises(ValueError, match="array exceeds the item limit"):
        read_artifact(
            too_many_array_items,
            expected_sha256=hashlib.sha256(too_many_array_items).hexdigest(),
        )

    too_many_object_items = (
        b"{" + b",".join(f'"k{index}":0'.encode() for index in range(513)) + b"}"
    )
    with pytest.raises(ValueError, match="object exceeds the item limit"):
        read_artifact(
            too_many_object_items,
            expected_sha256=hashlib.sha256(too_many_object_items).hexdigest(),
        )


def test_structural_scan_rejects_long_number_tokens_before_readback():
    long_number = b'{"value":' + b"1" * 129 + b"}"
    with pytest.raises(ValueError, match="number token"):
        read_artifact(
            long_number, expected_sha256=hashlib.sha256(long_number).hexdigest()
        )

    with pytest.raises(ValueError, match="number limit"):
        encode_artifact({"value": 10**130})

    exact_number = encode_artifact({"value": 10**127})
    assert read_artifact(
        exact_number, expected_sha256=hashlib.sha256(exact_number).hexdigest()
    ) == {"value": 10**127}
    with pytest.raises(ValueError, match="number limit"):
        encode_artifact({"value": 10**128})


def test_structural_scan_rejects_malformed_strings_literals_and_trailing_text():
    malformed_documents = (
        b'{"x":"\\q"}',
        b'{"x":"\\u12xz"}',
        b'{"x":"\\',
        b'{"x":"raw\nline"}',
        b'{"x":"unterminated}',
        b'{"x":',
        b'{"x":tru}',
        b'{"x":?}',
        b'{"x":1} trailing',
    )
    for data in malformed_documents:
        with pytest.raises(ValueError):
            read_artifact(data, expected_sha256=hashlib.sha256(data).hexdigest())
    with pytest.raises(ValueError, match="root"):
        encode_artifact([])


def test_parsed_float_overflow_and_escaped_surrogate_are_rejected():
    overflow = b'{"value":1e999}'
    with pytest.raises(ValueError, match="finite"):
        read_artifact(overflow, expected_sha256=hashlib.sha256(overflow).hexdigest())

    surrogate = b'{"value":"\\ud800"}'
    with pytest.raises(ValueError, match="Unicode"):
        read_artifact(surrogate, expected_sha256=hashlib.sha256(surrogate).hexdigest())


def test_tanh4_checkpoint_triplet_accepts_owned_docs_and_literal_digests():
    checkpoints, expected = _accepted_wire_triplet()
    validated = validate_checkpoint_triplet(checkpoints, expected_sha256s=expected)

    assert len(validated) == 3
    assert all(type(item) is ValidatedCheckpoint for item in validated)
    assert tuple(item.step for item in validated) == (0, 128, 256)
    assert tuple(item.sha256 for item in validated) == _OWNED_CHECKPOINT_DIGESTS
    assert tuple(item.document_json for item in validated) == tuple(
        json.dumps(
            _owned_checkpoint_document(step),
            ensure_ascii=False,
            allow_nan=False,
            sort_keys=True,
            separators=(",", ":"),
        ).encode("utf-8")
        for step in (0, 128, 256)
    )


def test_tanh4_triplet_rejects_wrong_order_and_independent_digest():
    checkpoints, expected = _accepted_wire_triplet()
    reordered = [checkpoints[1], checkpoints[0], checkpoints[2]]
    with pytest.raises(ValueError, match="step"):
        validate_checkpoint_triplet(reordered, expected_sha256s=expected)

    wrong_expected = ("0" * 64, expected[1], expected[2])
    with pytest.raises(ValueError, match="digest"):
        validate_checkpoint_triplet(checkpoints, expected_sha256s=wrong_expected)

    wrong_slot_digest = deepcopy(checkpoints)
    wrong_slot_digest[0]["sha256"] = "0" * 64
    with pytest.raises(ValueError, match="digest"):
        validate_checkpoint_triplet(wrong_slot_digest, expected_sha256s=expected)

    with pytest.raises(ValueError, match="exactly three"):
        validate_checkpoint_triplet(checkpoints[:2], expected_sha256s=expected)
    with pytest.raises(ValueError, match="three-tuple"):
        validate_checkpoint_triplet(checkpoints, expected_sha256s=list(expected))


def test_tanh4_triplet_rejects_wrong_slot_mapping_shape_before_field_compare():
    checkpoints, expected = _accepted_wire_triplet()
    wrong_count = deepcopy(checkpoints)
    wrong_count[0]["padding"] = None
    with pytest.raises(ValueError, match="slot fields"):
        validate_checkpoint_triplet(wrong_count, expected_sha256s=expected)

    non_string_key = deepcopy(checkpoints)
    non_string_key[0][1] = non_string_key[0].pop("step")
    with pytest.raises(ValueError, match="slot fields"):
        validate_checkpoint_triplet(non_string_key, expected_sha256s=expected)


def test_tanh4_triplet_rejects_rehashed_wrong_shape_and_extra_field():
    checkpoints, expected = _accepted_wire_triplet()
    malformed = deepcopy(checkpoints)
    malformed_document = malformed[0]["checkpoint"]
    malformed_document["layers"][0]["weights"].pop()
    malformed_digest = _independent_checkpoint_digest(malformed_document)
    malformed[0]["sha256"] = malformed_digest
    rehashed_expected = (malformed_digest, expected[1], expected[2])
    with pytest.raises(ValueError, match="shape"):
        validate_checkpoint_triplet(malformed, expected_sha256s=rehashed_expected)

    extra = deepcopy(checkpoints)
    extra[1]["checkpoint"]["unexpected"] = "retained"
    extra_digest = _independent_checkpoint_digest(extra[1]["checkpoint"])
    extra[1]["sha256"] = extra_digest
    rehashed_expected = (expected[0], extra_digest, expected[2])
    with pytest.raises(ValueError, match="fields"):
        validate_checkpoint_triplet(extra, expected_sha256s=rehashed_expected)

    changed_activation = deepcopy(checkpoints)
    changed_activation[2]["checkpoint"]["layers"][1]["activation"] = "tanh"
    activation_digest = _independent_checkpoint_digest(
        changed_activation[2]["checkpoint"]
    )
    changed_activation[2]["sha256"] = activation_digest
    rehashed_expected = (expected[0], expected[1], activation_digest)
    with pytest.raises(ValueError, match="activation"):
        validate_checkpoint_triplet(
            changed_activation, expected_sha256s=rehashed_expected
        )


def test_tanh4_triplet_checks_numeric_types_and_step_types():
    checkpoints, expected = _accepted_wire_triplet()
    invalid_numeric = deepcopy(checkpoints)
    invalid_numeric[0]["checkpoint"]["layers"][0]["weights"][0][0] = False
    with pytest.raises(ValueError, match="numeric"):
        validate_checkpoint_triplet(invalid_numeric, expected_sha256s=expected)

    invalid_step = deepcopy(checkpoints)
    invalid_step[0]["checkpoint"]["step"] = True
    with pytest.raises(ValueError, match="step"):
        validate_checkpoint_triplet(invalid_step, expected_sha256s=expected)


def test_read_validated_artifact_accepts_owned_envelope_after_outer_digest():
    encoded, digest = _owned_envelope_wire(_owned_envelope())
    validated = read_validated_artifact(encoded, expected_sha256=digest)

    assert type(validated) is ValidatedArtifactEnvelope
    assert validated.document_json == encoded
    assert validated.sha256 == digest
    assert tuple(record.step for record in validated.checkpoints) == (0, 128, 256)


@pytest.mark.parametrize(
    ("specimen_mae", "family_mean_mae"),
    [
        pytest.param(3.0, 0.5, id="ordinary"),
        pytest.param(
            sys.float_info.max,
            math.nextafter(float.fromhex("0x1.5555555555555p+1022"), 0.0),
            id="one-ulp-below-largest-specimen-bound",
        ),
    ],
)
def test_read_validated_artifact_rejects_impossible_family_mean(
    specimen_mae, family_mean_mae
):
    document = _owned_envelope()
    comparison = document["comparison"]
    comparison["specimen_mae_c"] = specimen_mae
    comparison["family_mean_mae_c"] = family_mean_mae
    encoded, digest = _owned_envelope_wire(document)

    assert read_artifact(encoded, expected_sha256=digest) == document
    with pytest.raises(ValueError, match="family mean MAE is below the specimen"):
        read_validated_artifact(encoded, expected_sha256=digest)


@pytest.mark.parametrize(
    ("specimen_mae", "family_mean_mae"),
    [
        pytest.param(0.0, 0.0, id="zero"),
        pytest.param(math.ulp(0.0), 0.0, id="rounds-to-zero"),
        pytest.param(1.0, float.fromhex("0x1.5555555555555p-2"), id="rounded-third"),
        pytest.param(
            sys.float_info.max,
            float.fromhex("0x1.5555555555555p+1022"),
            id="rounded-third-of-largest-specimen",
        ),
    ],
)
def test_read_validated_artifact_accepts_rounded_minimum_family_mean(
    specimen_mae, family_mean_mae
):
    document = _owned_envelope()
    comparison = document["comparison"]
    comparison["specimen_mae_c"] = specimen_mae
    comparison["family_mean_mae_c"] = family_mean_mae
    encoded, digest = _owned_envelope_wire(document)

    validated = read_validated_artifact(encoded, expected_sha256=digest)

    assert validated.document_json == encoded
    assert validated.sha256 == digest


def test_read_validated_artifact_rejects_outer_digest_and_schema_drift():
    encoded, _ = _owned_envelope_wire(_owned_envelope())
    with pytest.raises(ValueError, match="digest"):
        read_validated_artifact(encoded, expected_sha256="0" * 64)

    wrong_order = _owned_envelope()
    wrong_order["feature_order"][0] = "elapsed_steps"
    encoded, digest = _owned_envelope_wire(wrong_order)
    with pytest.raises(ValueError, match="feature order"):
        read_validated_artifact(encoded, expected_sha256=digest)

    invalid_scale = _owned_envelope()
    invalid_scale["scaler"]["scales"][0] = 0.0
    encoded, digest = _owned_envelope_wire(invalid_scale)
    with pytest.raises(ValueError, match="scale"):
        read_validated_artifact(encoded, expected_sha256=digest)

    labeled_example = _owned_envelope()
    labeled_example["development_example"]["targets"] = [19.0, 19.1, 19.2]
    encoded, digest = _owned_envelope_wire(labeled_example)
    with pytest.raises(ValueError, match="fields"):
        read_validated_artifact(encoded, expected_sha256=digest)


@pytest.mark.parametrize(
    ("path", "value", "message"),
    [
        (("artifact_version",), True, "version"),
        (("source", "comparison_identity"), "other", "source identities"),
        (("source", "source_sha256"), "A" * 64, "lowercase SHA-256"),
        (("dataset", "dataset_id"), True, "dataset ID"),
        (("dataset", "member_bytes"), 1, "member size"),
        (("dataset", "citation"), "other", "dataset citation"),
        (("dataset", "archive_sha256"), "0" * 64, "archive or member"),
        (("dataset", "modifications", 0), "changed", "modifications"),
        (("split", "selection"), "test", "split roles"),
        (("generator", "version"), True, "generator identity"),
        (("masked_channels", 0), "T3", "mask order"),
        (("feature_units", 0), "steps", "feature units"),
        (("residual", "unit"), "percent", "residual definition"),
        (("specimen", "seed"), True, "specimen identity"),
        (("specimen", "arm"), "unknown", "specimen identity"),
        (("comparison", "specimen_mae_c"), -0.1, "below its allowed range"),
        (("comparison", "strongest_simple_baseline", "family"), 3, "baseline family"),
        (("evaluation", "split"), "test", "evaluation identity"),
        (("development_example", "series_id"), "owned-synthetic-bad id", "series ID"),
        (("development_example", "gap_start_step"), 35, "gap start"),
        (("development_example", "gap_steps"), True, "three steps"),
        (("development_example", "anchor", "series_id"), "other", "series IDs"),
        (("development_example", "anchor", "step"), 48, "anchor step"),
        (("development_example", "anchor", "temperatures_c", 3), None, "T4"),
        (
            ("development_example", "features", 0, "preceding_t4_c"),
            20.0,
            "preceding T4",
        ),
        (
            ("development_example", "features", 0, "elapsed_steps"),
            3,
            "elapsed distance",
        ),
    ],
)
def test_read_validated_artifact_rejects_owned_schema_mutations(path, value, message):
    document = _owned_envelope()
    target = document
    for component in path[:-1]:
        target = target[component]
    target[path[-1]] = value
    encoded, digest = _owned_envelope_wire(document)

    with pytest.raises(ValueError, match=message):
        read_validated_artifact(encoded, expected_sha256=digest)


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        ("wrong_layers", "exactly two layers"),
        ("wrong_row", "weight shape"),
        ("overflow_number", "finite"),
        ("nonfinite_number", "finite"),
        ("invalid_slot_digest", "lowercase SHA-256"),
    ],
)
def test_read_validated_artifact_rejects_invalid_checkpoint_records(mutation, message):
    document = _owned_envelope()
    checkpoint = document["checkpoints"][0]
    if mutation == "wrong_layers":
        checkpoint["checkpoint"]["layers"].pop()
    elif mutation == "wrong_row":
        checkpoint["checkpoint"]["layers"][0]["weights"][0].pop()
    elif mutation == "invalid_slot_digest":
        checkpoint["sha256"] = "A" * 64
    elif mutation in ("overflow_number", "nonfinite_number"):
        value = 10**400 if mutation == "overflow_number" else float("inf")
        checkpoint["checkpoint"]["layers"][0]["biases"][0] = value
        with pytest.raises(ValueError, match=message):
            validate_checkpoint_triplet(
                document["checkpoints"], expected_sha256s=_OWNED_CHECKPOINT_DIGESTS
            )
        return
    encoded, digest = _owned_envelope_wire(document)

    with pytest.raises(ValueError, match=message):
        read_validated_artifact(encoded, expected_sha256=digest)


def _owned_export_state(
    *,
    failed: tuple[tuple[str, int], ...] = (),
    seed_maes_by_arm: dict[str, tuple[float, float, float]] | None = None,
) -> ArtifactExportState:
    """Build typed run records and a separate owned, label-free dev input."""
    arms = ("real", "synthetic", "mixed")
    seeds = (7, 17, 27)
    per_arm_scores = {
        "real": (0.9, 0.6, 0.75),
        "synthetic": (0.2, 1.1, 1.1),
        "mixed": (0.9, 0.6, 0.75),
    }
    if seed_maes_by_arm is not None:
        per_arm_scores.update(seed_maes_by_arm)
    attempts = []
    scores = []
    for arm in arms:
        for seed_index, seed in enumerate(seeds):
            if (arm, seed) in failed:
                attempt = CandidateAttempt(
                    "tanh4", seed, "failed", 0, 0, 0, 0, 328, (), None, (0, 128, 256)
                )
            else:
                slots = []
                for step in (0, 128, 256):
                    document = _owned_checkpoint_document(step)
                    if arm == "mixed" and seed == 7:
                        document["layers"][0]["weights"][0][0] = 0.2
                        document["layers"][0]["weights"][1][0] = 0.1
                        document["layers"][1]["weights"][0][0] = 2.0
                        document["layers"][1]["biases"][0] = 0.1
                    document_json = json.dumps(
                        document,
                        ensure_ascii=False,
                        allow_nan=False,
                        sort_keys=True,
                        separators=(",", ":"),
                    ).encode("utf-8")
                    digest = _independent_checkpoint_digest(document)
                    slots.append(
                        CheckpointSlot(
                            step, document_json, digest, "pass", len(document_json)
                        )
                    )
                attempt = CandidateAttempt(
                    "tanh4",
                    seed,
                    "success",
                    256,
                    256,
                    1,
                    1,
                    328,
                    tuple(slots),
                    None,
                    (),
                )
                scores.append(
                    UciScoreRecord(
                        "validation",
                        "tanh4",
                        arm,
                        seed,
                        ScoreSummary(153, per_arm_scores[arm][seed_index], 1.25),
                        ((3, 1.0), (12, 1.1), (36, 1.2)),
                        ((0, 1.0), (1, 1.1), (2, 1.2)),
                        (1.0, 1.2),
                    )
                )
            attempts.append(UciCandidateAttempt(arm, attempt))

    series_id = "owned-synthetic-development-0"
    anchor = SensorRow(
        series_id,
        47,
        (20.0, 21.0, 22.0, 19.5, 23.0, 24.0, 25.0, 26.0, 27.0),
        (30.0, 31.0, 32.0, 33.0, 34.0, 35.0, 36.0, 37.0, 38.0),
    )
    neighbors = (
        20.0,
        21.0,
        22.0,
        23.0,
        24.0,
        25.0,
        26.0,
        30.0,
        31.0,
        32.0,
        33.0,
        34.0,
        35.0,
        36.0,
    )
    development = ArtifactDevelopmentExample(
        series_id,
        48,
        anchor,
        tuple(ModelFeatures(neighbors, 19.5, step) for step in (1, 2, 3)),
    )
    dataset = ArtifactDatasetProvenance(
        374,
        "energydata_complete.csv",
        11_979_363,
        "2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d",
        "2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a",
        "Candanedo (2017), UCI DOI 10.24432/C5VC8G",
        "10.1016/j.enbuild.2017.01.083",
        "https://archive.ics.uci.edu/dataset/374/appliances+energy+prediction",
        "https://creativecommons.org/licenses/by/4.0/",
        "UNKNOWN",
        (
            "Canonical CSV member bytes verified before parsing.",
            "Loaded source rows [0, 8640) in original order without rounding.",
            "Excluded outdoor T6 and RH_6 from indoor sensor rows.",
            "Excluded weather, appliance and lights columns from task features.",
            "Source timestamps are naive text; timezone is unknown.",
        ),
    )
    return ArtifactExportState(
        tuple(attempts),
        tuple(scores),
        tuple((arm, FeatureScaler((0.0,) * 8, (1.0,) * 8)) for arm in arms),
        ArtifactBaselineLock("neighbor-change", 0.5),
        development,
        ArtifactExportMetadata("a" * 64, "b" * 64, dataset),
    )


def test_export_artifact_selects_by_family_and_preserves_losing_seed_separately():
    state = _owned_export_state()
    result = export_artifact(state)
    repeated = export_artifact(state)

    assert type(result) is ArtifactExportResult
    assert result.status == "exported"
    assert result.selected_arm == "mixed"
    assert result.specimen_mae_c == 0.9
    assert result.family_mean_mae_c == 0.75
    assert result.artifact is not None
    assert repeated.artifact is not None
    assert result.artifact.document_json == repeated.artifact.document_json
    assert result.artifact.sha256 == repeated.artifact.sha256
    document = read_artifact(
        result.artifact.document_json, expected_sha256=result.artifact.sha256
    )
    assert document["specimen"]["arm"] == "mixed"
    assert document["comparison"] == {
        "specimen_mae_c": 0.9,
        "family_mean_mae_c": 0.75,
        "strongest_simple_baseline": {
            "family": "neighbor-change",
            "mae_c": 0.5,
        },
    }
    assert document["source"]["source_sha256"] == "a" * 64
    assert document["source"]["wheel_sha256"] == "b" * 64
    assert tuple(
        record.document_json for record in result.artifact.checkpoints
    ) == tuple(slot.document_json for slot in state.attempts[6].attempt.checkpoints)
    assert tuple(record.sha256 for record in result.artifact.checkpoints) == tuple(
        slot.sha256 for slot in state.attempts[6].attempt.checkpoints
    )


def test_export_artifact_keeps_ordinary_winner_when_losing_arm_sum_overflows():
    ordinary = export_artifact(_owned_export_state())
    state = _owned_export_state(
        seed_maes_by_arm={"synthetic": (sys.float_info.max,) * 3}
    )

    result = export_artifact(state)

    assert result.status == "exported"
    assert result.selected_arm == "mixed"
    assert result == ordinary


def test_export_artifact_selects_using_exact_means_when_all_arm_sums_overflow():
    maximum = sys.float_info.max
    half_maximum = maximum / 2
    state = _owned_export_state(
        seed_maes_by_arm={
            "real": (maximum, half_maximum, 0.0),
            "synthetic": (maximum,) * 3,
            "mixed": (float.fromhex("0x1p+1023"),) * 3,
        }
    )

    result = export_artifact(state)

    # The real arm's exact mean is half the maximum. The mixed arm's mean
    # is one float higher, so rounding each term before summing can tie them.
    assert result.status == "exported"
    assert result.selected_arm == "real"
    assert result.specimen_mae_c == maximum
    assert result.family_mean_mae_c == half_maximum
    assert result.artifact is not None
    document = read_artifact(
        result.artifact.document_json, expected_sha256=result.artifact.sha256
    )
    assert document["specimen"]["arm"] == "real"
    assert document["comparison"]["specimen_mae_c"] == maximum
    assert document["comparison"]["family_mean_mae_c"] == half_maximum


def test_export_artifact_returns_benchmark_only_when_no_arm_qualifies():
    state = _owned_export_state(
        failed=tuple(
            (arm, seed)
            for arm in ("real", "synthetic", "mixed")
            for seed in (7, 17, 27)
        )
    )

    result = export_artifact(state)

    assert result == ArtifactExportResult("benchmark-only", None, None, None, None)


def test_export_artifact_excludes_a_family_with_one_failed_fixed_seed():
    state = _owned_export_state(failed=(("mixed", 27),))

    result = export_artifact(state)

    assert result.status == "exported"
    assert result.selected_arm == "real"
    assert result.specimen_mae_c == 0.9
    assert result.family_mean_mae_c == 0.75


def test_export_artifact_rejects_test_role_scores_and_checkpoint_drift():
    state = _owned_export_state()
    record = state.validation_scores[0]
    test_role_score = UciScoreRecord(
        "test",
        record.family,
        record.arm,
        record.seed,
        record.summary,
        record.horizon_p95,
        record.block_mae,
        record.block_mae_range,
    )
    with pytest.raises(ValueError, match="validation records"):
        export_artifact(
            ArtifactExportState(
                state.attempts,
                (test_role_score, *state.validation_scores[1:]),
                state.arm_scalers,
                state.baseline_lock,
                state.development_example,
                state.metadata,
            )
        )

    selected = state.attempts[6]
    attempt = selected.attempt
    first = attempt.checkpoints[0]
    drifted_slots = (
        CheckpointSlot(
            first.step,
            first.document_json,
            first.sha256,
            "drift",
            first.canonical_json_bytes,
        ),
        *attempt.checkpoints[1:],
    )
    drifted_attempt = CandidateAttempt(
        attempt.candidate_name,
        attempt.seed,
        attempt.status,
        attempt.completed_updates,
        attempt.attempted_updates,
        attempt.matrix_macs_lower,
        attempt.matrix_macs_upper,
        attempt.parameter_payload_bytes,
        drifted_slots,
        attempt.failed_checkpoint_step,
        attempt.unreached_checkpoint_steps,
    )
    attempts = (
        *state.attempts[:6],
        UciCandidateAttempt("mixed", drifted_attempt),
        *state.attempts[7:],
    )
    with pytest.raises(ValueError, match="parity"):
        export_artifact(
            ArtifactExportState(
                attempts,
                state.validation_scores,
                state.arm_scalers,
                state.baseline_lock,
                state.development_example,
                state.metadata,
            )
        )


def test_export_artifact_rejects_malformed_typed_inputs_and_score_sets():
    state = _owned_export_state()
    with pytest.raises(TypeError, match="ArtifactExportState"):
        export_artifact(object())
    with pytest.raises(ValueError, match="attempt matrix"):
        export_artifact(replace(state, attempts=list(state.attempts)))
    with pytest.raises(ValueError, match="unique"):
        export_artifact(
            replace(state, attempts=(*state.attempts[:8], state.attempts[0]))
        )
    with pytest.raises(ValueError, match="immutable tuple"):
        export_artifact(replace(state, validation_scores=list(state.validation_scores)))
    with pytest.raises(ValueError, match="unique"):
        export_artifact(
            replace(
                state,
                validation_scores=(
                    *state.validation_scores[:-1],
                    state.validation_scores[0],
                ),
            )
        )
    with pytest.raises(ValueError, match="successful attempt"):
        export_artifact(replace(state, validation_scores=state.validation_scores[:-1]))
    with pytest.raises(ValueError, match="one frozen scaler"):
        export_artifact(replace(state, arm_scalers=state.arm_scalers[:2]))
    with pytest.raises(ValueError, match="canonical"):
        export_artifact(replace(state, arm_scalers=tuple(reversed(state.arm_scalers))))
    with pytest.raises(ValueError, match="baseline family"):
        export_artifact(replace(state, baseline_lock=ArtifactBaselineLock("test", 0.5)))


def test_export_artifact_checks_failed_attempt_score_and_selected_checkpoint_shape():
    state = _owned_export_state()
    failed_first = replace(state.attempts[0].attempt, status="failed")
    attempts = (UciCandidateAttempt("real", failed_first), *state.attempts[1:])
    with pytest.raises(ValueError, match="failed attempts"):
        export_artifact(replace(state, attempts=attempts))

    selected = state.attempts[6]
    short_attempt = replace(
        selected.attempt, checkpoints=selected.attempt.checkpoints[:2]
    )
    attempts = (
        *state.attempts[:6],
        UciCandidateAttempt("mixed", short_attempt),
        *state.attempts[7:],
    )
    with pytest.raises(ValueError, match="checkpoint triplet"):
        export_artifact(replace(state, attempts=attempts))

    with pytest.raises(TypeError, match="ArtifactDevelopmentExample"):
        export_artifact(replace(state, development_example=object()))


def test_replay_artifact_matches_hand_calculation_and_checks_outer_digest():
    exported = export_artifact(_owned_export_state())
    assert exported.artifact is not None
    replayed = replay_artifact(
        exported.artifact.document_json, expected_sha256=exported.artifact.sha256
    )

    expected_residuals = tuple(
        2.0 * math.tanh(0.2 * 19.5 + 0.1 * elapsed) + 0.1 for elapsed in (1, 2, 3)
    )
    expected_temperatures = tuple(19.5 + value for value in expected_residuals)
    assert replayed.keys == tuple(
        ("owned-synthetic-development-0", 48, offset) for offset in range(3)
    )
    assert replayed.residuals_c == pytest.approx(expected_residuals, abs=1e-12)
    assert replayed.temperatures_c == pytest.approx(expected_temperatures, abs=1e-12)
    with pytest.raises(ValueError, match="digest"):
        replay_artifact(exported.artifact.document_json, expected_sha256="0" * 64)


def test_replay_artifact_parses_outer_envelope_once():
    data, digest = _owned_envelope_wire(_owned_envelope())
    outer_reads = 0
    read_artifact_code = read_artifact.__code__

    def profile(frame, event, arg):
        nonlocal outer_reads
        if (
            event == "call"
            and frame.f_code is read_artifact_code
            and frame.f_locals.get("data") is data
        ):
            outer_reads += 1

    previous_profile = sys.getprofile()
    try:
        sys.setprofile(profile)
        replayed = replay_artifact(data, expected_sha256=digest)
    finally:
        sys.setprofile(previous_profile)

    assert replayed.keys == tuple(
        ("owned-synthetic-development-0", 48, offset) for offset in range(3)
    )
    assert replayed.residuals_c == (0.0, 0.0, 0.0)
    assert replayed.temperatures_c == (19.5, 19.5, 19.5)
    assert outer_reads == 1


def test_replay_artifact_reuses_validated_step_256_document():
    document = _owned_envelope()
    for step, bias in ((128, -0.25), (256, 0.5)):
        slot = document["checkpoints"][step // 128]
        checkpoint = slot["checkpoint"]
        checkpoint["layers"][1]["biases"][0] = bias
        slot["sha256"] = _independent_checkpoint_digest(checkpoint)
    data, digest = _owned_envelope_wire(document)
    reads = []
    read_artifact_code = read_artifact.__code__

    def profile(frame, event, arg):
        if event == "call" and frame.f_code is read_artifact_code:
            reads.append(frame.f_locals.get("data") is data)

    previous_profile = sys.getprofile()
    try:
        sys.setprofile(profile)
        replayed = replay_artifact(data, expected_sha256=digest)
    finally:
        sys.setprofile(previous_profile)

    assert replayed.keys == tuple(
        ("owned-synthetic-development-0", 48, offset) for offset in range(3)
    )
    assert replayed.residuals_c == (0.5, 0.5, 0.5)
    assert replayed.temperatures_c == (20.0, 20.0, 20.0)
    assert reads == [True]


@pytest.mark.parametrize("slot_index", (0, 1, 2))
def test_replay_artifact_checks_every_checkpoint_digest(slot_index):
    document = _owned_envelope()
    document["checkpoints"][slot_index]["sha256"] = "0" * 64
    data, digest = _owned_envelope_wire(document)

    with pytest.raises(ValueError, match="checkpoint digest"):
        replay_artifact(data, expected_sha256=digest)


@pytest.mark.parametrize("slot_index", (0, 1, 2))
def test_replay_artifact_checks_every_checkpoint_semantics(slot_index):
    document = _owned_envelope()
    slot = document["checkpoints"][slot_index]
    checkpoint = slot["checkpoint"]
    checkpoint["layers"][0]["activation"] = "relu"
    slot["sha256"] = _independent_checkpoint_digest(checkpoint)
    data, digest = _owned_envelope_wire(document)

    with pytest.raises(ValueError, match="checkpoint layer shape or activation"):
        replay_artifact(data, expected_sha256=digest)


@pytest.mark.parametrize(
    "value", [0, -9, 1.25, 10**127 + 9, -(10**126 + 7)],
    ids=["zero", "signed", "decimal", "positive-limit", "negative-limit"],
)
def test_public_read_bounds_python_work_per_numeric_lexeme(value):
    data = json.dumps({"owned": value}, separators=(",", ":")).encode()
    digest = hashlib.sha256(data).hexdigest()
    steps: list[int] = []

    def observe_number(_frame, event, _arg):
        if event == "line":
            steps[-1] += 1
        return observe_number

    def observe(frame, event, _arg):
        if event == "call" and frame.f_code.co_qualname == "_JsonScanner._number":
            steps.append(0)
            return observe_number
        return None

    previous = sys.gettrace()
    sys.settrace(observe)
    try:
        document = read_artifact(data, expected_sha256=digest)
    finally:
        sys.settrace(previous)

    assert document == {"owned": value}
    assert len(steps) == 1
    assert steps[0] <= 12


@pytest.mark.parametrize(
    ("token", "error"),
    [
        (b"0" * 129, "number token exceeds"),
        (b"1" * 129 + b"z", "number token exceeds"),
        (b"1e+", "not valid bounded JSON"),
        (b"--1", "not valid bounded JSON"),
        (b"1.00", "not canonical"),
        ("\u0661".encode(), "JSON structure is invalid"),
        ("1\u0661".encode(), "JSON structure is invalid"),
    ],
)
def test_public_numeric_lexeme_refusal_order(token, error):
    data = b'{"owned":' + token + b"}"
    with pytest.raises(ValueError, match=error):
        read_artifact(data, expected_sha256=hashlib.sha256(data).hexdigest())

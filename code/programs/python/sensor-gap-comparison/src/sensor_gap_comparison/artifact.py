"""Canonical, bounded checkpoint artifact wire operations."""

from __future__ import annotations

import hashlib
import hmac
import json
import math
from dataclasses import dataclass
from typing import Any, Literal

MAX_ARTIFACT_BYTES = 32 * 1024
MAX_NESTING_DEPTH = 16
MAX_COLLECTION_ITEMS = 512
MAX_NUMBER_TOKEN_BYTES = 128


@dataclass(frozen=True, slots=True)
class ValidatedCheckpoint:
    """One validated standalone checkpoint document and its step identity."""

    step: Literal[0, 128, 256]
    sha256: str
    document_json: bytes


@dataclass(frozen=True, slots=True)
class ValidatedArtifactEnvelope:
    """Trusted canonical envelope bytes and its checked checkpoint records."""

    document_json: bytes
    sha256: str
    checkpoints: tuple[ValidatedCheckpoint, ValidatedCheckpoint, ValidatedCheckpoint]


def read_validated_artifact(
    data: bytes, *, expected_sha256: str
) -> ValidatedArtifactEnvelope:
    """Read one fully validated artifact after checking its outer identity."""
    raise NotImplementedError


def validate_checkpoint_triplet(
    checkpoints: object,
    *,
    expected_sha256s: tuple[str, str, str],
) -> tuple[ValidatedCheckpoint, ValidatedCheckpoint, ValidatedCheckpoint]:
    """Validate three accepted-wire slots without restoring or running a model."""
    expected_steps = (0, 128, 256)
    if type(checkpoints) is not list or len(checkpoints) != len(expected_steps):
        raise ValueError("checkpoint triplet must contain exactly three slots")
    if type(expected_sha256s) is not tuple or len(expected_sha256s) != len(
        expected_steps
    ):
        raise ValueError("expected checkpoint digests must be an ordered three-tuple")

    records = []
    for slot, expected_step, expected_digest in zip(
        checkpoints, expected_steps, expected_sha256s, strict=True
    ):
        _require_exact_fields(slot, {"checkpoint", "sha256", "step"}, "slot")
        slot_step = slot["step"]
        if type(slot_step) is not int or slot_step != expected_step:
            raise ValueError("checkpoint slots must be ordered at steps 0, 128, 256")

        slot_digest = _checked_digest(slot["sha256"], "slot checkpoint digest")
        trusted_digest = _checked_digest(
            expected_digest, "independent expected checkpoint digest"
        )
        document = slot["checkpoint"]
        _require_exact_fields(
            document, {"format", "version", "step", "layers"}, "checkpoint"
        )
        if (
            type(document["format"]) is not str
            or document["format"] != "coding-adventures-dense"
            or type(document["version"]) is not int
            or document["version"] != 1
            or type(document["step"]) is not int
            or document["step"] != expected_step
        ):
            raise ValueError("checkpoint format, version, or step is invalid")

        layers = document["layers"]
        if type(layers) is not list or len(layers) != 2:
            raise ValueError("tanh4 checkpoint must contain exactly two layers")
        for layer, activation, input_width, output_width in zip(
            layers, ("tanh", "linear"), (8, 4), (4, 1), strict=True
        ):
            _require_exact_fields(layer, {"activation", "biases", "weights"}, "layer")
            weights = layer["weights"]
            biases = layer["biases"]
            if (
                type(layer["activation"]) is not str
                or layer["activation"] != activation
                or type(weights) is not list
                or len(weights) != input_width
                or type(biases) is not list
                or len(biases) != output_width
            ):
                message = "tanh4 checkpoint layer shape or activation is invalid"
                raise ValueError(message)
            for row in weights:
                if type(row) is not list or len(row) != output_width:
                    raise ValueError("tanh4 checkpoint weight shape is invalid")
                for value in row:
                    _require_finite_checkpoint_number(value)
            for value in biases:
                _require_finite_checkpoint_number(value)

        document_json = encode_artifact(document)
        observed_digest = hashlib.sha256(document_json).hexdigest()
        if not hmac.compare_digest(
            observed_digest, slot_digest
        ) or not hmac.compare_digest(observed_digest, trusted_digest):
            raise ValueError(
                "checkpoint digest does not match its independent expectation"
            )
        records.append(
            ValidatedCheckpoint(expected_step, observed_digest, document_json)
        )
    return (records[0], records[1], records[2])


def _require_exact_fields(value: object, fields: set[str], name: str) -> None:
    if type(value) is not dict or len(value) != len(fields):
        raise ValueError(f"{name} fields must be exact")
    if any(type(key) is not str for key in value):
        raise ValueError(f"{name} fields must be exact")
    if set(value) != fields:
        raise ValueError(f"{name} fields must be exact")


def _checked_digest(value: object, name: str) -> str:
    if (
        type(value) is not str
        or len(value) != 64
        or any(character not in "0123456789abcdef" for character in value)
    ):
        raise ValueError(f"{name} must be lowercase SHA-256 hex")
    return value


def _require_finite_checkpoint_number(value: object) -> None:
    if type(value) not in (int, float):
        raise ValueError("checkpoint weights and biases must be numeric")
    try:
        finite = math.isfinite(float(value))
    except OverflowError as error:
        raise ValueError("checkpoint weights and biases must be finite") from error
    if not finite:
        raise ValueError("checkpoint weights and biases must be finite")


def _bounded_utf8_size(value: str) -> int:
    """Count UTF-8 bytes without allocating an unbounded encoded copy."""
    size = 0
    for character in value:
        codepoint = ord(character)
        if 0xD800 <= codepoint <= 0xDFFF:
            raise ValueError("artifact strings must be valid Unicode")
        size += (
            1
            if codepoint <= 0x7F
            else 2
            if codepoint <= 0x7FF
            else 3
            if codepoint <= 0xFFFF
            else 4
        )
        if size > MAX_ARTIFACT_BYTES:
            raise ValueError("artifact string exceeds the byte limit")
    return size


def _check_parsed_values(value: object) -> None:
    """Check parser results that JSON lexical scanning cannot classify by type."""
    if type(value) is float:
        if not math.isfinite(value):
            raise ValueError("artifact numbers must be finite")
        return
    if type(value) is str:
        _bounded_utf8_size(value)
        return
    if type(value) is list:
        for item in value:
            _check_parsed_values(item)
        return
    if type(value) is dict:
        for key, item in value.items():
            _bounded_utf8_size(key)
            _check_parsed_values(item)


def _integer_token(value: int) -> str:
    """Bound integer conversion before materializing a decimal token."""
    if value.bit_length() > 426:
        raise ValueError("artifact integer token exceeds the number limit")
    token = str(value)
    if len(token) > MAX_NUMBER_TOKEN_BYTES:
        raise ValueError("artifact integer token exceeds the number limit")
    return token


class _JsonScanner:
    """Check JSON structure and lexical bounds before json.loads allocates it."""

    def __init__(self, text: str) -> None:
        self.text = text
        self.position = 0

    def _skip_space(self) -> None:
        while self.position < len(self.text) and self.text[self.position] in " \t\r\n":
            self.position += 1

    def _take(self, expected: str) -> None:
        if self.position >= len(self.text) or self.text[self.position] != expected:
            raise ValueError("artifact JSON structure is invalid")
        self.position += 1

    def _string(self) -> None:
        self._take('"')
        raw_size = 0
        while self.position < len(self.text):
            character = self.text[self.position]
            if character == '"':
                self.position += 1
                return
            raw_size += len(character.encode("utf-8"))
            if raw_size > MAX_ARTIFACT_BYTES:
                raise ValueError("artifact string exceeds the byte limit")
            if ord(character) < 0x20:
                raise ValueError("artifact JSON string contains a control character")
            if character == "\\":
                self.position += 1
                if self.position >= len(self.text):
                    raise ValueError("artifact JSON string escape is truncated")
                escape = self.text[self.position]
                raw_size += len(escape.encode("utf-8"))
                if escape == "u":
                    digits = self.text[self.position + 1 : self.position + 5]
                    if len(digits) != 4 or any(
                        digit not in "0123456789abcdefABCDEF" for digit in digits
                    ):
                        raise ValueError("artifact JSON Unicode escape is invalid")
                    raw_size += len(digits)
                    if raw_size > MAX_ARTIFACT_BYTES:
                        raise ValueError("artifact string exceeds the byte limit")
                    self.position += 5
                    continue
                if escape not in '"\\/bfnrt':
                    raise ValueError("artifact JSON escape is invalid")
            self.position += 1
        raise ValueError("artifact JSON string is unterminated")

    def _number(self) -> None:
        start = self.position
        while self.position < len(self.text) and self.text[self.position] in (
            "0123456789-+.eE"
        ):
            self.position += 1
            if self.position - start > MAX_NUMBER_TOKEN_BYTES:
                raise ValueError("artifact number token exceeds the number limit")

    def _array(self, depth: int) -> None:
        self._take("[")
        self._skip_space()
        if self.position < len(self.text) and self.text[self.position] == "]":
            self.position += 1
            return
        count = 0
        while True:
            count += 1
            if count > MAX_COLLECTION_ITEMS:
                raise ValueError("artifact array exceeds the item limit")
            self._value(depth + 1)
            self._skip_space()
            if self.position < len(self.text) and self.text[self.position] == "]":
                self.position += 1
                return
            self._take(",")
            self._skip_space()

    def _object(self, depth: int) -> None:
        self._take("{")
        self._skip_space()
        if self.position < len(self.text) and self.text[self.position] == "}":
            self.position += 1
            return
        count = 0
        while True:
            count += 1
            if count > MAX_COLLECTION_ITEMS:
                raise ValueError("artifact object exceeds the item limit")
            self._string()
            self._skip_space()
            self._take(":")
            self._value(depth + 1)
            self._skip_space()
            if self.position < len(self.text) and self.text[self.position] == "}":
                self.position += 1
                return
            self._take(",")
            self._skip_space()

    def _value(self, depth: int) -> None:
        if depth > MAX_NESTING_DEPTH:
            raise ValueError("artifact nesting exceeds the depth limit")
        self._skip_space()
        if self.position >= len(self.text):
            raise ValueError("artifact JSON value is missing")
        current = self.text[self.position]
        if current == '"':
            self._string()
        elif current == "[":
            self._array(depth)
        elif current == "{":
            self._object(depth)
        elif current == "-" or current.isdigit():
            self._number()
        elif current in "tfn":
            literal = {"t": "true", "f": "false", "n": "null"}[current]
            if not self.text.startswith(literal, self.position):
                raise ValueError("artifact JSON literal is invalid")
            self.position += len(literal)
        elif current in "NI":
            raise ValueError("artifact contains a nonfinite JSON number")
        else:
            raise ValueError("artifact JSON value is invalid")

    def scan(self) -> None:
        """Accept one bounded JSON value and no trailing non-whitespace bytes."""
        self._value(0)
        self._skip_space()
        if self.position != len(self.text):
            raise ValueError("artifact JSON has trailing content")


class _CappedWriter:
    """Emit canonical JSON while refusing the first byte beyond the cap."""

    def __init__(self) -> None:
        self.output = bytearray()

    def _append(self, token: str) -> None:
        encoded = token.encode("utf-8")
        if len(self.output) + len(encoded) > MAX_ARTIFACT_BYTES:
            raise ValueError("artifact exceeds the 32 KiB byte limit")
        self.output.extend(encoded)

    def _string(self, value: str) -> None:
        _bounded_utf8_size(value)
        self._append('"')
        escapes = {
            '"': '\\"',
            "\\": "\\\\",
            "\b": "\\b",
            "\f": "\\f",
            "\n": "\\n",
            "\r": "\\r",
            "\t": "\\t",
        }
        for character in value:
            escaped = escapes.get(character)
            if escaped is not None:
                self._append(escaped)
            elif ord(character) < 0x20:
                self._append(f"\\u{ord(character):04x}")
            else:
                self._append(character)
        self._append('"')

    def _value(self, value: object, depth: int) -> None:
        if depth > MAX_NESTING_DEPTH:
            raise ValueError("artifact nesting exceeds the depth limit")
        if value is None:
            self._append("null")
        elif type(value) is bool:
            self._append("true" if value else "false")
        elif type(value) is int:
            self._append(_integer_token(value))
        elif type(value) is float:
            if not math.isfinite(value):
                raise ValueError("artifact numbers must be finite")
            self._append(json.dumps(value, allow_nan=False, separators=(",", ":")))
        elif type(value) is str:
            _bounded_utf8_size(value)
            self._string(value)
        elif type(value) is list:
            if len(value) > MAX_COLLECTION_ITEMS:
                raise ValueError("artifact array exceeds the item limit")
            self._append("[")
            for index, item in enumerate(value):
                if index:
                    self._append(",")
                self._value(item, depth + 1)
            self._append("]")
        elif type(value) is dict:
            if len(value) > MAX_COLLECTION_ITEMS:
                raise ValueError("artifact object exceeds the item limit")
            if any(type(key) is not str for key in value):
                raise ValueError("artifact object keys must be strings")
            self._append("{")
            for index, key in enumerate(sorted(value)):
                if index:
                    self._append(",")
                self._string(key)
                self._append(":")
                self._value(value[key], depth + 1)
            self._append("}")
        else:
            raise ValueError("artifact contains a non-JSON value")

    def encode(self, document: dict[str, Any]) -> bytes:
        self._value(document, 0)
        return bytes(self.output)


def _pairs_without_duplicates(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("artifact contains a duplicate JSON field")
        result[key] = value
    return result


def _canonical_bytes(document: dict[str, Any]) -> bytes:
    return _CappedWriter().encode(document)


def encode_artifact(document: dict[str, Any]) -> bytes:
    """Encode a bounded JSON object as sorted, compact UTF-8 bytes.

    The function is the wire-format slice only: semantic checkpoint fields
    are validated by the completed artifact contract in a later layer.
    """
    if type(document) is not dict:
        raise ValueError("artifact root must be an object")
    return _canonical_bytes(document)


def read_artifact(data: bytes, *, expected_sha256: str) -> dict[str, Any]:
    """Read exact canonical bytes after bounds and independent digest checks."""
    if type(data) is not bytes:
        raise TypeError("artifact input must be immutable bytes")
    if len(data) > MAX_ARTIFACT_BYTES:
        raise ValueError("artifact exceeds the 32 KiB byte limit")
    if type(expected_sha256) is not str or len(expected_sha256) != 64:
        raise ValueError("expected artifact digest must be a SHA-256 hex string")
    try:
        bytes.fromhex(expected_sha256)
    except ValueError as error:
        message = "expected artifact digest must be a SHA-256 hex string"
        raise ValueError(message) from error
    observed = hashlib.sha256(data).hexdigest()
    if not hmac.compare_digest(observed, expected_sha256.lower()):
        raise ValueError("artifact digest does not match the independent expectation")
    try:
        text = data.decode("utf-8")
        _JsonScanner(text).scan()
        document = json.loads(
            text,
            object_pairs_hook=_pairs_without_duplicates,
        )
    except (UnicodeError, json.JSONDecodeError, RecursionError) as error:
        raise ValueError("artifact is not valid bounded JSON") from error
    if type(document) is not dict:
        raise ValueError("artifact root must be an object")
    _check_parsed_values(document)
    if _canonical_bytes(document) != data:
        raise ValueError("artifact bytes are not canonical")
    return document

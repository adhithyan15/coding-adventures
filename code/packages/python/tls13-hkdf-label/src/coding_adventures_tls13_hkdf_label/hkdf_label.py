"""Encode RFC 9846 HkdfLabel framing, without performing key derivation."""

from dataclasses import dataclass
from enum import StrEnum


class HkdfLabelErrorCode(StrEnum):
    """Stable categories for invalid framing inputs and output buffers."""

    INVALID_OUTPUT_LENGTH = "invalid_output_length"
    INVALID_LABEL = "invalid_label"
    EMPTY_LABEL = "empty_label"
    LABEL_TOO_LONG = "label_too_long"
    INVALID_CONTEXT = "invalid_context"
    CONTEXT_TOO_LONG = "context_too_long"
    INVALID_OUTPUT_BUFFER = "invalid_output_buffer"
    OUTPUT_TOO_SMALL = "output_too_small"


class HkdfLabelError(ValueError):
    """An invalid value or buffer, with a stable machine-readable code."""

    def __init__(self, code: HkdfLabelErrorCode, message: str) -> None:
        super().__init__(message)
        self.code = code


@dataclass(frozen=True, slots=True, init=False)
class HkdfLabel:
    """Validated immutable fields for the RFC 9846 wire structure."""

    output_length: int
    label: bytes
    context: bytes

    def __init__(self, output_length: int, label: bytes, context: bytes) -> None:
        """Validate fields in the documented order before storing any state."""
        if type(output_length) is not int or not 0 <= output_length <= 0xFFFF:
            raise HkdfLabelError(
                HkdfLabelErrorCode.INVALID_OUTPUT_LENGTH,
                "output_length must be an exact int in 0..65535",
            )
        if type(label) is not bytes:
            raise HkdfLabelError(
                HkdfLabelErrorCode.INVALID_LABEL, "label must have exact type bytes"
            )
        if not label:
            raise HkdfLabelError(
                HkdfLabelErrorCode.EMPTY_LABEL, "label must contain at least one byte"
            )
        if len(label) > 249:
            raise HkdfLabelError(
                HkdfLabelErrorCode.LABEL_TOO_LONG,
                "label must contain at most 249 bytes",
            )
        if type(context) is not bytes:
            raise HkdfLabelError(
                HkdfLabelErrorCode.INVALID_CONTEXT,
                "context must have exact type bytes",
            )
        if len(context) > 255:
            raise HkdfLabelError(
                HkdfLabelErrorCode.CONTEXT_TOO_LONG,
                "context must contain at most 255 bytes",
            )
        object.__setattr__(self, "output_length", output_length)
        object.__setattr__(self, "label", label)
        object.__setattr__(self, "context", context)

    @classmethod
    def create(cls, output_length: int, label: bytes, context: bytes) -> "HkdfLabel":
        """Construct a validated value; equivalent to calling the class."""
        return cls(output_length, label, context)

    @property
    def encoded_len(self) -> int:
        """Return the exact number of bytes required by this value."""
        return 10 + len(self.label) + len(self.context)

    def encode_into(self, output: memoryview) -> int:
        """Write the encoded prefix, preserving every byte after that prefix."""
        if not isinstance(output, memoryview):
            raise HkdfLabelError(
                HkdfLabelErrorCode.INVALID_OUTPUT_BUFFER,
                "output must be a live unsigned-byte memoryview",
            )
        try:
            valid = (
                output.ndim == 1
                and output.format == "B"
                and output.c_contiguous
                and not output.readonly
            )
            size = output.nbytes
        except ValueError as exc:
            raise HkdfLabelError(
                HkdfLabelErrorCode.INVALID_OUTPUT_BUFFER,
                "output memoryview has been released",
            ) from exc
        if not valid:
            raise HkdfLabelError(
                HkdfLabelErrorCode.INVALID_OUTPUT_BUFFER,
                "output must be writable, contiguous, one-dimensional format B",
            )
        if size < self.encoded_len:
            raise HkdfLabelError(
                HkdfLabelErrorCode.OUTPUT_TOO_SMALL,
                f"output needs {self.encoded_len} bytes, received {size}",
            )
        label = b"tls13 " + self.label
        encoded = (
            self.output_length.to_bytes(2, "big")
            + bytes((len(label),))
            + label
            + bytes((len(self.context),))
            + self.context
        )
        output[: len(encoded)] = encoded
        return len(encoded)

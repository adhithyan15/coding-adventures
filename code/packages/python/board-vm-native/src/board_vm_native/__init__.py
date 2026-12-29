"""Python sugar over Rust-owned Board VM protocol frames."""

from __future__ import annotations

import os
import pathlib
import select
import socket
import subprocess
import sys
import time
from collections.abc import Iterable
from dataclasses import dataclass
from typing import Any, Self
from urllib.parse import urlparse

from . import board_vm_native as _native
from . import workloads
from .errors import BoardError, ProtocolError, TransportError
from .program import Program
from .serial_link import NativeSerialLink, SerialTransport, SerialTransportError
from .sim_link import (
    SimChannel,
    SimDeviceError,
    SimEvents,
    SimTransport,
    SimTransportError,
    is_sim_endpoint,
)

DEFAULT_RUST_WORKSPACE = pathlib.Path(__file__).resolve().parents[4] / "rust"
DEFAULT_HOST_NAME = "python-board-vm"
DEFAULT_HOST_NONCE = 0xB0A2D001
DEFAULT_PROGRAM_ID = 1
DEFAULT_INSTRUCTION_BUDGET = 12
DEFAULT_TIMEOUT_MS = 1_000
DEFAULT_MAX_FRAME_PAYLOAD = 4_096
MAX_PROTOCOL_FRAME_PAYLOAD = 65_535
DEFAULT_PICO_RUNTIME_PORT_WAIT_MS = 5_000
DEFAULT_PICO_RUNTIME_PORT_POLL_MS = 250
BOOT_POLICIES = {
    "store_only": 0,
    "store-only": 0,
    "run_at_boot": 1,
    "run-at-boot": 1,
    "run_if_no_host": 2,
    "run-if-no-host": 2,
}
RUN_FLAG_RESET_VM_BEFORE_RUN = 0x01
RUN_FLAG_KEEP_HANDLES_AFTER_RUN = 0x02
RUN_FLAG_BACKGROUND_RUN = 0x04
DEFAULT_RUN_FLAGS = RUN_FLAG_RESET_VM_BEFORE_RUN | RUN_FLAG_BACKGROUND_RUN
RUN_FLAGS = {
    "reset_vm_before_run": RUN_FLAG_RESET_VM_BEFORE_RUN,
    "reset-vm-before-run": RUN_FLAG_RESET_VM_BEFORE_RUN,
    "keep_handles_after_run": RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
    "keep-handles-after-run": RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
    "background_run": RUN_FLAG_BACKGROUND_RUN,
    "background-run": RUN_FLAG_BACKGROUND_RUN,
}
GPIO_READ_MODES = {
    "input": 0,
    "input_pullup": 2,
    "pullup": 2,
    "input_pulldown": 3,
    "pulldown": 3,
}
GPIO_MODES = {
    **GPIO_READ_MODES,
    "output": 1,
}


# The message that answers each step.  A STORE_PROGRAM reply has no body, so it
# is told apart by its message type and not by what its payload decodes to.
_REPLY_TYPES = {
    "hello": "hello_ack",
    "capabilities": "caps_report",
    "program_begin": "program_begin",
    "program_chunk": "program_chunk",
    "program_end": "program_end",
    "run": "run_report",
    "stop": "run_report",
    "store_program": "store_program",
    "reset_vm": "reset_vm",
}
# A board that cannot read a request's id answers its error with this one.
_UNDECODABLE_REQUEST_ID = 0


def _require_done(result: ProtocolResult, request_id: int) -> None:
    """Raise unless ``result`` says the board did what was asked.

    ```text
      no reply                      ProtocolError
      not marked as a response      ProtocolError
      another request's reply       ProtocolError
      an error reply                BoardError
      another kind of message       ProtocolError
      a run report, "faulted"       BoardError
      anything else                 done
    ```
    """
    reply = result.decoded_response
    if reply is None:
        raise ProtocolError(f"Board VM board sent no reply to {result.command}")
    # Before anything else: a looped-back line hands us our own request, whose
    # id matches, and whose message type is the reply's too for the program
    # steps and STORE_PROGRAM.  Only the flag tells them apart.
    if not reply.get("response"):
        raise ProtocolError(
            f"what came back for {result.command} is not marked as a response; "
            "is the line echoing?"
        )
    refused = bool(reply.get("error")) or result.kind == "error"
    answered = reply.get("request_id")
    if answered != request_id and not (refused and answered == _UNDECODABLE_REQUEST_ID):
        raise ProtocolError(
            f"Board VM reply to {result.command} is for request {answered}, not {request_id}"
        )
    if refused:
        raise BoardError(result)
    if reply.get("message_type") != _REPLY_TYPES[result.command]:
        raise ProtocolError(
            f"Board VM board answered {result.command} with a {reply.get('message_type')} message"
        )
    if result.kind == "run_report" and result.payload.get("status") == "faulted":
        raise BoardError(result)


class FrameLimitConfigurationError(ValueError):
    """Raised when a host-local BVM frame payload limit is invalid."""


class FrameTooLargeError(TransportError):
    """Raised when a received or outgoing frame exceeds the configured bound."""


class UnsupportedTimeoutError(TransportError):
    """Raised when a stream cannot provide the requested bounded-read behavior."""


def _validate_max_frame_payload(value: Any) -> int:
    if (
        type(value) is bool
        or not issubclass(type(value), int)
    ):
        raise FrameLimitConfigurationError(
            f"max_frame_payload must be an integer from 1 to {MAX_PROTOCOL_FRAME_PAYLOAD}"
        )
    normalized = int.__int__(value)
    if not 1 <= normalized <= MAX_PROTOCOL_FRAME_PAYLOAD:
        raise FrameLimitConfigurationError(
            f"max_frame_payload must be an integer from 1 to {MAX_PROTOCOL_FRAME_PAYLOAD}"
        )
    return normalized


def _wire_frame_limit(payload_limit: int) -> int:
    payload_limit = _validate_max_frame_payload(payload_limit)
    raw_max = 5 + 5 + payload_limit + 2
    return raw_max + (raw_max + 253) // 254 + 1


def _try_wire_payload_length(wire: bytes | bytearray) -> int | None:
    """Return a payload length from a minimally parsed COBS envelope, if valid."""
    if not wire or wire[-1] != 0:
        return None
    encoded = wire[:-1]
    raw = bytearray()
    cursor = 0
    while cursor < len(encoded):
        code = encoded[cursor]
        if code == 0:
            return None
        end = cursor + code
        if end > len(encoded):
            return None
        raw.extend(encoded[cursor + 1 : end])
        cursor = end
        if code != 0xFF and cursor < len(encoded):
            raw.append(0)

    if len(raw) < 8:
        return None
    length = 0
    shift = 0
    cursor = 5
    for _ in range(5):
        if cursor >= len(raw) - 2:
            return None
        byte = raw[cursor]
        cursor += 1
        chunk = byte & 0x7F
        if shift == 28 and chunk > 0x0F:
            return None
        length |= chunk << shift
        if byte & 0x80 == 0:
            return length
        shift += 7
    return None


def _outgoing_payload_length(wire: bytes) -> int:
    payload_length = _try_wire_payload_length(wire)
    if payload_length is None:
        raise ValueError("Rust-built Board VM request has an invalid wire envelope")
    return payload_length


def _snapshot_bounded_response(wire: Any, wire_limit: int) -> bytes:
    """Bound actual immutable bytes storage before normalizing away overrides."""
    if not issubclass(type(wire), bytes):
        raise TypeError("Board VM transport responses must be bytes")
    if bytes.__len__(wire) > wire_limit:
        raise FrameTooLargeError("Board VM response exceeded the configured wire-frame limit")
    return bytes.__getitem__(wire, slice(None))


@dataclass(frozen=True)
class Capability:
    raw: dict[str, Any]

    @property
    def id(self) -> int:
        return int(self.raw["id"])

    @property
    def version(self) -> int:
        return int(self.raw["version"])

    @property
    def flags(self) -> int:
        return int(self.raw["flags"])

    @property
    def name(self) -> str:
        return str(self.raw["name"])

    @property
    def bytecode_callable(self) -> bool:
        return bool(self.raw.get("bytecode_callable", self.flags & 0x0001 != 0))

    @property
    def protocol_feature(self) -> bool:
        return bool(self.raw.get("protocol_feature", self.flags & 0x0002 != 0))

    @property
    def board_metadata(self) -> bool:
        return bool(self.raw.get("board_metadata", self.flags & 0x0004 != 0))

    @property
    def flag_names(self) -> list[str]:
        names = self.raw.get("flag_names")
        if names is not None:
            return [str(name) for name in names]
        result = []
        if self.bytecode_callable:
            result.append("bytecode_callable")
        if self.protocol_feature:
            result.append("protocol_feature")
        if self.board_metadata:
            result.append("board_metadata")
        return result


@dataclass(frozen=True)
class BoardDescriptor:
    raw: dict[str, Any]

    @property
    def board_id(self) -> str:
        return str(self.raw["board_id"])

    @property
    def runtime_id(self) -> str:
        return str(self.raw["runtime_id"])

    @property
    def max_program_bytes(self) -> int:
        return int(self.raw["max_program_bytes"])

    @property
    def max_stack_values(self) -> int:
        return int(self.raw["max_stack_values"])

    @property
    def max_handles(self) -> int:
        return int(self.raw["max_handles"])

    @property
    def supports_store_program(self) -> bool:
        return bool(self.raw["supports_store_program"])

    @property
    def capabilities(self) -> list[Capability]:
        return [Capability(item) for item in self.raw.get("capabilities", [])]

    def supports(self, name_or_id: str | int) -> bool:
        return self.capability(name_or_id) is not None

    def capability(self, name_or_id: str | int) -> Capability | None:
        for capability in self.capabilities:
            if isinstance(name_or_id, int) and capability.id == name_or_id:
                return capability
            if not isinstance(name_or_id, int) and capability.name == str(name_or_id):
                return capability
        return None

    @property
    def capability_names(self) -> list[str]:
        return [capability.name for capability in self.capabilities]


@dataclass(frozen=True)
class BoardTarget:
    raw: dict[str, Any]

    @property
    def board_id(self) -> str:
        return str(self.raw["board_id"])

    @property
    def display_name(self) -> str:
        return str(self.raw["display_name"])

    @property
    def family(self) -> str:
        return str(self.raw["family"])

    @property
    def runtime_id(self) -> str:
        return str(self.raw["runtime_id"])

    @property
    def mcu(self) -> str:
        return str(self.raw["mcu"])

    @property
    def core(self) -> str:
        return str(self.raw["core"])

    @property
    def rust_target(self) -> str:
        return str(self.raw["rust_target"])

    @property
    def clock_hz(self) -> int:
        return int(self.raw["clock_hz"])

    @property
    def operating_voltage_mv(self) -> int:
        return int(self.raw["operating_voltage_mv"])

    @property
    def onboard_led(self) -> dict[str, Any] | None:
        led = self.raw.get("onboard_led")
        return None if led is None else dict(led)

    @property
    def onboard_led_pin(self) -> int | None:
        led = self.onboard_led
        if led is None:
            return None
        return int(led["pin"])

    @property
    def led_matrix(self) -> dict[str, Any] | None:
        matrix = self.raw.get("led_matrix")
        return None if matrix is None else dict(matrix)

    @property
    def digital_pin_count(self) -> int:
        return int(self.raw["digital_pin_count"])

    @property
    def digital_pins(self) -> list[dict[str, Any]]:
        return [dict(item) for item in self.raw.get("digital_pins", [])]

    @property
    def i2c_buses(self) -> list[dict[str, Any]]:
        return [dict(item) for item in self.raw.get("i2c_buses", [])]

    @property
    def spi_buses(self) -> list[dict[str, Any]]:
        return [dict(item) for item in self.raw.get("spi_buses", [])]

    @property
    def uart_buses(self) -> list[dict[str, Any]]:
        return [dict(item) for item in self.raw.get("uart_buses", [])]

    def digital_pin(self, pin: int) -> dict[str, Any] | None:
        for item in self.digital_pins:
            if int(item["pin"]) == int(pin):
                return item
        return None

    @property
    def wireless(self) -> list[dict[str, Any]]:
        return [dict(item) for item in self.raw.get("wireless", [])]

    @property
    def wireless_transports(self) -> list[str]:
        return [str(item["transport"]) for item in self.wireless]

    @property
    def network_interfaces(self) -> list[dict[str, Any]]:
        return [dict(item) for item in self.raw.get("network_interfaces", [])]

    @property
    def network_protocols(self) -> list[str]:
        protocols: list[str] = []
        for interface in self.network_interfaces:
            for protocol in interface.get("protocols", []):
                name = str(protocol)
                if name not in protocols:
                    protocols.append(name)
        return protocols

    @property
    def connection_options(self) -> list[dict[str, Any]]:
        return [dict(item) for item in self.raw.get("connection_options", [])]

    @property
    def command_transports(self) -> list[str]:
        return [
            str(item["transport"])
            for item in self.connection_options
            if item.get("command_transport")
        ]

    @property
    def ota_transports(self) -> list[str]:
        return [
            str(item["transport"])
            for item in self.connection_options
            if item.get("ota_update")
        ]

    def supports_command_transport(self, transport: str) -> bool:
        return str(transport) in self.command_transports

    def supports_wireless_transport(self, transport: str) -> bool:
        return str(transport) in self.wireless_transports

    @property
    def supports_wifi(self) -> bool:
        return self.supports_wireless_transport("wifi")

    @property
    def supports_bluetooth(self) -> bool:
        return any(
            transport.startswith("bluetooth")
            for transport in self.wireless_transports
        )

    @property
    def supports_tcp_network(self) -> bool:
        return "tcp" in self.network_protocols

    @property
    def supports_udp_network(self) -> bool:
        return "udp" in self.network_protocols

    @property
    def supports_ota_update(self) -> bool:
        return bool(self.ota_transports)

    @property
    def capabilities(self) -> list[str]:
        return [str(capability) for capability in self.raw.get("capabilities", [])]


@dataclass(frozen=True)
class EspUploadOptions:
    raw: dict[str, Any]

    @property
    def board_id(self) -> str:
        return str(self.raw["board_id"])

    @property
    def baud_rate(self) -> int:
        return int(self.raw["baud_rate"])

    @property
    def timeout_ms(self) -> int:
        return int(self.raw["timeout_ms"])

    @property
    def reset_into_bootloader(self) -> bool:
        return bool(self.raw["reset_into_bootloader"])

    @property
    def offset(self) -> int:
        return int(self.raw["offset"])

    @property
    def block_size(self) -> int:
        return int(self.raw["block_size"])

    @property
    def flash_size(self) -> int | None:
        value = self.raw.get("flash_size")
        return None if value is None else int(value)

    @property
    def verify_md5(self) -> bool:
        return bool(self.raw["verify_md5"])

    @property
    def stay_in_bootloader(self) -> bool:
        return bool(self.raw["stay_in_bootloader"])


@dataclass(frozen=True)
class PicoUf2UploadOptions:
    raw: dict[str, Any]

    @property
    def board_id(self) -> str:
        return str(self.raw["board_id"])

    @property
    def command(self) -> str:
        return str(self.raw["command"])

    @property
    def volume_label(self) -> str:
        return str(self.raw["volume_label"])

    @property
    def image_extension(self) -> str:
        return str(self.raw["image_extension"])

    @property
    def auto_detect_mount(self) -> bool:
        return bool(self.raw["auto_detect_mount"])


@dataclass(frozen=True)
class BoardDevice:
    raw: dict[str, Any]

    @property
    def id(self) -> str:
        return str(self.raw["id"])

    @property
    def port(self) -> str:
        return str(self.raw["port"])

    @property
    def transport(self) -> str:
        return str(self.raw["transport"])

    @property
    def display_name(self) -> str:
        return str(self.raw["display_name"])

    @property
    def target(self) -> BoardTarget | None:
        target = self.raw.get("target")
        return None if target is None else BoardTarget(target)

    @property
    def target_confidence(self) -> int:
        return int(self.raw.get("target_confidence", 0))

    @property
    def bootloader(self) -> bool:
        return bool(self.raw.get("bootloader", False))

    @property
    def tags(self) -> list[str]:
        return [str(tag) for tag in self.raw.get("tags", [])]


@dataclass(frozen=True)
class ProtocolResult:
    command: str
    frame: bytes
    response: bytes | None = None
    decoded_response: dict[str, Any] | None = None

    @property
    def kind(self) -> str | None:
        if self.decoded_response is None:
            return None
        return self.decoded_response.get("kind")

    @property
    def payload(self) -> dict[str, Any] | None:
        if self.decoded_response is None:
            return None
        return self.decoded_response.get("payload")

    @property
    def board_descriptor(self) -> BoardDescriptor | None:
        if self.kind != "caps_report" or self.payload is None:
            return None
        return BoardDescriptor(self.payload)


@dataclass(frozen=True)
class SessionResult:
    results: list[ProtocolResult]

    @property
    def frames(self) -> list[bytes]:
        return [result.frame for result in self.results]

    @property
    def responses(self) -> list[bytes | None]:
        return [result.response for result in self.results]

    @property
    def decoded_responses(self) -> list[dict[str, Any] | None]:
        return [result.decoded_response for result in self.results]

    @property
    def board_descriptor(self) -> BoardDescriptor | None:
        for result in self.results:
            descriptor = result.board_descriptor
            if descriptor is not None:
                return descriptor
        return None


class TcpTransport:
    FRAME_DELIMITER = b"\x00"

    def __init__(
        self,
        endpoint: str,
        *,
        timeout_ms: int = DEFAULT_TIMEOUT_MS,
        max_frame_payload: int = DEFAULT_MAX_FRAME_PAYLOAD,
    ):
        self.endpoint = str(endpoint)
        self.timeout_ms = int(timeout_ms)
        self.set_max_frame_payload(max_frame_payload)
        self.host, self.port = _parse_tcp_endpoint(self.endpoint)
        self._socket: socket.socket | None = None
        self._closed_after_failure = False

    def transact(self, frame: bytes, timeout_ms: int | None = None) -> bytes:
        try:
            self.write(frame)
        except OSError:
            self._close_after_failure()
            raise
        return self._read_frame(timeout_ms=self.timeout_ms if timeout_ms is None else int(timeout_ms))

    def write(self, frame: bytes) -> None:
        try:
            stream = self._io()
            stream.settimeout(self.timeout_ms / 1000.0)
            stream.sendall(bytes(frame))
        except OSError as error:
            raise OSError(f"failed to write Board VM frame to {self.endpoint}: {error}") from error

    def set_max_frame_payload(self, value: int) -> None:
        self.max_frame_payload = _validate_max_frame_payload(value)
        self.max_wire_bytes = _wire_frame_limit(self.max_frame_payload)

    def close(self) -> None:
        if self._socket is not None:
            self._socket.close()
            self._socket = None

    def _close_after_failure(self) -> None:
        self._closed_after_failure = True
        try:
            self.close()
        except Exception:  # noqa: BLE001, S110 - preserve the original exchange failure
            pass

    def _io(self) -> socket.socket:
        if self._closed_after_failure:
            raise OSError(
                f"Board VM TCP transport {self.endpoint} is closed after a failed exchange"
            )
        if self._socket is None:
            try:
                self._socket = socket.create_connection(
                    (self.host, self.port),
                    timeout=self.timeout_ms / 1000.0,
                )
                self._socket.settimeout(self.timeout_ms / 1000.0)
                self._socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            except OSError as error:
                raise OSError(f"failed to open Board VM TCP endpoint {self.endpoint}: {error}") from error
        return self._socket

    def _read_frame(self, *, timeout_ms: int) -> bytes:
        stream = self._io()
        deadline = time.monotonic() + max(0, timeout_ms) / 1000.0
        response = bytearray()
        try:
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError("response frame deadline expired")
                stream.settimeout(remaining)
                byte = stream.recv(1)
                if time.monotonic() >= deadline:
                    raise TimeoutError("response frame deadline expired")
                if not byte:
                    raise OSError(f"Board VM TCP endpoint {self.endpoint} closed")
                response.extend(byte)
                if byte == self.FRAME_DELIMITER:
                    return bytes(response)
                if len(response) >= self.max_wire_bytes:
                    raise FrameTooLargeError(
                        f"Board VM TCP response exceeded {self.max_wire_bytes} wire bytes"
                    )
        except TimeoutError as error:
            self._close_after_failure()
            raise TimeoutError(f"timed out waiting for Board VM response on {self.endpoint}") from error
        except FrameTooLargeError:
            self._close_after_failure()
            raise
        except OSError as error:
            self._close_after_failure()
            raise OSError(f"failed to read Board VM response from {self.endpoint}: {error}") from error


class BluetoothTransport:
    FRAME_DELIMITER = b"\x00"

    def __init__(
        self,
        endpoint: str,
        *,
        timeout_ms: int = DEFAULT_TIMEOUT_MS,
        backend: dict[str, Any] | None = None,
        max_frame_payload: int = DEFAULT_MAX_FRAME_PAYLOAD,
    ):
        self.endpoint = str(endpoint)
        self.timeout_ms = int(timeout_ms)
        self.set_max_frame_payload(max_frame_payload)
        self.backend = dict(backend or bluetooth_backend(self.endpoint) or {})
        if not self.backend:
            raise ValueError(f"unsupported Board VM Bluetooth endpoint: {self.endpoint}")
        self.stream_path = self.backend.get("stream_path")
        self.native_transport = bool(self.backend.get("native_transport"))
        self._stream: Any = None
        self._closed_after_failure = False

    @property
    def status(self) -> str:
        return str(self.backend.get("status"))

    def transact(self, frame: bytes, timeout_ms: int | None = None) -> bytes:
        if self.native_transport:
            return bluetooth_transact(self.endpoint, bytes(frame))

        try:
            self.write(frame)
        except OSError:
            self._close_after_failure()
            raise
        return self._read_frame(timeout_ms=self.timeout_ms if timeout_ms is None else int(timeout_ms))

    def set_max_frame_payload(self, value: int) -> None:
        self.max_frame_payload = _validate_max_frame_payload(value)
        self.max_wire_bytes = _wire_frame_limit(self.max_frame_payload)

    def write(self, frame: bytes) -> None:
        if self.native_transport:
            raise OSError("native Board VM Bluetooth transport requires transact(frame, timeout_ms=...)")

        try:
            self._io().write(bytes(frame))
            self._io().flush()
        except OSError as error:
            raise OSError(f"failed to write Board VM frame to {self.endpoint}: {error}") from error

    def close(self) -> None:
        if self._stream is not None:
            self._stream.close()
            self._stream = None

    def _close_after_failure(self) -> None:
        self._closed_after_failure = True
        try:
            self.close()
        except Exception:  # noqa: BLE001, S110 - preserve the original exchange failure
            pass

    def _io(self) -> Any:
        if self._closed_after_failure:
            raise OSError(
                f"Board VM Bluetooth transport {self.endpoint} is closed after a failed exchange"
            )
        if self._stream is None:
            if self.status != "ready" or not self.stream_path:
                message = self.backend.get("message") or "Bluetooth backend is not ready"
                raise OSError(f"failed to open Board VM Bluetooth endpoint {self.endpoint}: {message}")
            try:
                self._stream = open(  # noqa: SIM115 - owned until BluetoothTransport.close()
                    str(self.stream_path), "r+b", buffering=0
                )
            except OSError as error:
                raise OSError(
                    f"failed to open Board VM Bluetooth stream {self.stream_path}: {error}"
                ) from error
        return self._stream

    def _read_frame(self, *, timeout_ms: int) -> bytes:
        stream = self._io()
        try:
            descriptor = stream.fileno()
            original_blocking = os.get_blocking(descriptor)
        except (AttributeError, OSError, ValueError) as error:
            self._close_after_failure()
            raise UnsupportedTimeoutError(
                f"Board VM Bluetooth stream {self.endpoint} cannot provide bounded reads"
            ) from error

        deadline = time.monotonic() + max(0, timeout_ms) / 1000.0
        response = bytearray()
        try:
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError("response frame deadline expired")
                try:
                    readable, _, _ = select.select([descriptor], [], [], remaining)
                except (OSError, ValueError) as error:
                    raise UnsupportedTimeoutError(
                        f"Board VM Bluetooth stream {self.endpoint} cannot wait with a deadline"
                    ) from error
                if not readable:
                    raise TimeoutError("response frame deadline expired")
                changed_blocking = False
                try:
                    if original_blocking:
                        try:
                            os.set_blocking(descriptor, False)
                        except OSError as error:
                            raise UnsupportedTimeoutError(
                                f"Board VM Bluetooth stream {self.endpoint} cannot use nonblocking reads"
                            ) from error
                        changed_blocking = True
                    byte = stream.read(1)
                except BlockingIOError:
                    continue
                finally:
                    if changed_blocking:
                        os.set_blocking(descriptor, original_blocking)
                if time.monotonic() >= deadline:
                    raise TimeoutError("response frame deadline expired")
                if byte is None:
                    continue
                if not byte:
                    raise OSError(f"Board VM Bluetooth endpoint {self.endpoint} closed")
                response.extend(byte)
                if byte == self.FRAME_DELIMITER:
                    return bytes(response)
                if len(response) >= self.max_wire_bytes:
                    raise FrameTooLargeError(
                        f"Board VM Bluetooth response exceeded {self.max_wire_bytes} wire bytes"
                    )
        except TimeoutError as error:
            self._close_after_failure()
            raise TimeoutError(f"timed out waiting for Board VM response on {self.endpoint}") from error
        except FrameTooLargeError:
            self._close_after_failure()
            raise
        except UnsupportedTimeoutError:
            self._close_after_failure()
            raise
        except OSError as error:
            self._close_after_failure()
            raise OSError(f"failed to read Board VM response from {self.endpoint}: {error}") from error


def _validate_raw_module_byte_inputs(code: Any, const_pool: Any) -> None:
    """Validate actual bytes-like runtime types before taking either snapshot."""
    for name, value in (("code", code), ("const_pool", const_pool)):
        if not issubclass(type(value), (bytes, bytearray)):
            raise TypeError(f"{name} must be bytes or bytearray")


def _snapshot_raw_module_bytes(value: bytes | bytearray) -> bytes:
    """Copy built-in byte storage without dispatching subclass conversion hooks."""
    if issubclass(type(value), bytes):
        return bytes.__getitem__(value, slice(None))
    return bytes(bytearray.__getitem__(value, slice(None)))


class Session:
    """A conversation with a board over ``transport.transact``.

    Every call that talks to the board returns only when the board has done
    what was asked.  Otherwise it raises :class:`BoardError` or
    :class:`ProtocolError`, and a call of several steps stops at the first
    one, so a refused upload is never followed by a run.

    To build frames without a board, use :class:`FrameBuilder`.
    """

    def __init__(
        self,
        *,
        next_request_id: int = 1,
        transport: Any = None,
        timeout_ms: int = 1000,
        max_frame_payload: int = DEFAULT_MAX_FRAME_PAYLOAD,
    ):
        self.next_request_id = next_request_id
        self.transport = transport
        # Set by Connection.session: where to ask for the transport each time.
        self._transport_source: Any = None
        self.timeout_ms = timeout_ms
        self.local_max_frame_payload = _validate_max_frame_payload(max_frame_payload)
        self.effective_payload_limit = self.local_max_frame_payload
        self._set_builtin_transport_limit(self.effective_payload_limit)

    def hello(self, host_name: str = DEFAULT_HOST_NAME, host_nonce: int = DEFAULT_HOST_NONCE) -> ProtocolResult:
        frame = self._call_native(_native.hello_wire, host_name, host_nonce)
        return self._dispatch("hello", frame)

    def capabilities(self) -> ProtocolResult:
        frame = self._call_native(_native.caps_query_wire)
        return self._dispatch("capabilities", frame)

    caps = capabilities

    def board_descriptor(self) -> BoardDescriptor | None:
        return self.capabilities().board_descriptor

    def smoke(
        self,
        *,
        host_name: str = DEFAULT_HOST_NAME,
        host_nonce: int = DEFAULT_HOST_NONCE,
        query_caps: bool = True,
    ) -> SessionResult:
        """Send ``HELLO`` and ``CAPS_QUERY``; raise if either is not answered."""
        results = [self.hello(host_name=host_name, host_nonce=host_nonce)]
        if query_caps:
            results.append(self.capabilities())
        return SessionResult(results)

    def blink_module(self, pin: int = 13, high_ms: int = 250, low_ms: int = 250, max_stack: int = 4) -> bytes:
        return _native.blink_module(pin, high_ms, low_ms, max_stack)

    def gpio_read_module(self, *, pin: int, mode: str | int = "input", max_stack: int = 2) -> bytes:
        return _native.gpio_read_module(pin, self._gpio_read_mode(mode), max_stack)

    def gpio_write_module(self, *, pin: int, value: bool, max_stack: int = 3) -> bytes:
        return _native.gpio_write_module(pin, 1 if value else 0, max_stack)

    def gpio_open_module(self, *, pin: int, mode: str | int = "output", max_stack: int = 2) -> bytes:
        return _native.gpio_open_module(pin, self._gpio_mode(mode), max_stack)

    def gpio_handle_read_module(self, max_stack: int = 2) -> bytes:
        return _native.gpio_handle_read_module(max_stack)

    def gpio_handle_write_module(self, *, value: bool, max_stack: int = 3) -> bytes:
        return _native.gpio_handle_write_module(1 if value else 0, max_stack)

    def gpio_handle_close_module(self, max_stack: int = 1) -> bytes:
        return _native.gpio_handle_close_module(max_stack)

    def time_now_module(self, max_stack: int = 1) -> bytes:
        return _native.time_now_module(max_stack)

    def time_sleep_ms_module(self, duration_ms: int, max_stack: int = 1) -> bytes:
        return _native.time_sleep_ms_module(duration_ms, max_stack)

    def raw_module(
        self,
        *,
        code: bytes | bytearray,
        max_stack: int,
        flags: int = 0,
        const_pool: bytes | bytearray = b"",
    ) -> bytes:
        _validate_raw_module_byte_inputs(code, const_pool)
        code_bytes = _snapshot_raw_module_bytes(code)
        const_pool_bytes = _snapshot_raw_module_bytes(const_pool)
        return _native.raw_module(flags, max_stack, code_bytes, const_pool_bytes)

    module = raw_module

    def upload(self, *, program_id: int = DEFAULT_PROGRAM_ID, module_bytes: bytes) -> SessionResult:
        return SessionResult([
            self._dispatch("program_begin", self._call_native(_native.program_begin_wire, program_id, module_bytes)),
            self._dispatch("program_chunk", self._call_native(_native.program_chunk_wire, program_id, 0, module_bytes)),
            self._dispatch("program_end", self._call_native(_native.program_end_wire, program_id)),
        ])

    def store_program(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        slot: int = 0,
        boot_policy: str | int = "run_if_no_host",
    ) -> ProtocolResult:
        frame = self._call_native(
            _native.store_program_wire,
            program_id,
            slot,
            self._boot_policy(boot_policy),
        )
        return self._dispatch("store_program", frame)

    def upload_blink(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        pin: int = 13,
        high_ms: int = 250,
        low_ms: int = 250,
        max_stack: int = 4,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.blink_module(pin=pin, high_ms=high_ms, low_ms=low_ms, max_stack=max_stack),
        )

    def upload_gpio_read(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        pin: int,
        mode: str | int = "input",
        max_stack: int = 2,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.gpio_read_module(pin=pin, mode=mode, max_stack=max_stack),
        )

    def upload_gpio_write(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        pin: int,
        value: bool,
        max_stack: int = 3,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.gpio_write_module(pin=pin, value=value, max_stack=max_stack),
        )

    def upload_gpio_open(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        pin: int,
        mode: str | int = "output",
        max_stack: int = 2,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.gpio_open_module(pin=pin, mode=mode, max_stack=max_stack),
        )

    def upload_gpio_handle_read(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        max_stack: int = 2,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.gpio_handle_read_module(max_stack=max_stack),
        )

    def upload_gpio_handle_write(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        value: bool,
        max_stack: int = 3,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.gpio_handle_write_module(value=value, max_stack=max_stack),
        )

    def upload_gpio_handle_close(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        max_stack: int = 1,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.gpio_handle_close_module(max_stack=max_stack),
        )

    def upload_time_now(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        max_stack: int = 1,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.time_now_module(max_stack=max_stack),
        )

    def upload_time_sleep_ms(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        duration_ms: int,
        max_stack: int = 1,
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.time_sleep_ms_module(duration_ms, max_stack=max_stack),
        )

    def upload_raw_module(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        code: bytes | bytearray,
        max_stack: int,
        flags: int = 0,
        const_pool: bytes | bytearray = b"",
    ) -> SessionResult:
        return self.upload(
            program_id=program_id,
            module_bytes=self.raw_module(
                code=code,
                max_stack=max_stack,
                flags=flags,
                const_pool=const_pool,
            ),
        )

    def run(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        flags: int | None = None,
        reset_vm: bool = True,
        keep_handles: bool = False,
        background: bool = True,
        time_budget_ms: int = 0,
    ) -> ProtocolResult:
        frame = self._call_native(
            _native.run_wire,
            program_id,
            self._run_flags(
                flags=flags,
                reset_vm=reset_vm,
                keep_handles=keep_handles,
                background=background,
            ),
            instruction_budget,
            time_budget_ms,
        )
        return self._dispatch("run", frame)

    def stop(self) -> ProtocolResult:
        frame = self._call_native(_native.stop_wire)
        return self._dispatch("stop", frame)

    def reset_vm(self) -> ProtocolResult:
        """``RESET_VM``: release every runtime resource on the board.

        Raises :class:`BoardError` when the board could not release something.
        The VM is reset all the same, and the message says what was left.
        """
        frame = self._call_native(_native.reset_vm_wire)
        return self._dispatch("reset_vm", frame)

    def blink(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        handshake: bool = False,
        query_caps: bool = False,
        pin: int = 13,
        high_ms: int = 250,
        low_ms: int = 250,
        max_stack: int = 4,
    ) -> SessionResult:
        results: list[ProtocolResult] = []
        if handshake:
            results.append(self.hello())
        if query_caps:
            results.append(self.capabilities())
        results.extend(
            self.upload_blink(
                program_id=program_id,
                pin=pin,
                high_ms=high_ms,
                low_ms=low_ms,
                max_stack=max_stack,
            ).results
        )
        results.append(self.run(program_id=program_id, instruction_budget=instruction_budget))
        return SessionResult(results)

    def gpio_read(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        handshake: bool = False,
        query_caps: bool = False,
        pin: int,
        mode: str | int = "input",
        max_stack: int = 2,
    ) -> SessionResult:
        results: list[ProtocolResult] = []
        if handshake:
            results.append(self.hello())
        if query_caps:
            results.append(self.capabilities())
        results.extend(
            self.upload_gpio_read(
                program_id=program_id,
                pin=pin,
                mode=mode,
                max_stack=max_stack,
            ).results
        )
        results.append(self.run(program_id=program_id, instruction_budget=instruction_budget))
        return SessionResult(results)

    def gpio_write(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        handshake: bool = False,
        query_caps: bool = False,
        pin: int,
        value: bool,
        max_stack: int = 3,
    ) -> SessionResult:
        results: list[ProtocolResult] = []
        if handshake:
            results.append(self.hello())
        if query_caps:
            results.append(self.capabilities())
        results.extend(
            self.upload_gpio_write(
                program_id=program_id,
                pin=pin,
                value=value,
                max_stack=max_stack,
            ).results
        )
        results.append(self.run(program_id=program_id, instruction_budget=instruction_budget))
        return SessionResult(results)

    def gpio_high(self, *, pin: int, **options: Any) -> SessionResult:
        return self.gpio_write(pin=pin, value=True, **options)

    def gpio_low(self, *, pin: int, **options: Any) -> SessionResult:
        return self.gpio_write(pin=pin, value=False, **options)

    def gpio_open(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        handshake: bool = False,
        query_caps: bool = False,
        pin: int,
        mode: str | int = "output",
        max_stack: int = 2,
    ) -> SessionResult:
        results: list[ProtocolResult] = []
        if handshake:
            results.append(self.hello())
        if query_caps:
            results.append(self.capabilities())
        results.extend(
            self.upload_gpio_open(
                program_id=program_id,
                pin=pin,
                mode=mode,
                max_stack=max_stack,
            ).results
        )
        results.append(
            self.run(
                program_id=program_id,
                instruction_budget=instruction_budget,
                keep_handles=True,
                background=False,
            )
        )
        return SessionResult(results)

    def gpio_handle_read(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        max_stack: int = 2,
    ) -> SessionResult:
        results = self.upload_gpio_handle_read(program_id=program_id, max_stack=max_stack).results
        results.append(
            self.run(
                program_id=program_id,
                instruction_budget=instruction_budget,
                reset_vm=False,
                keep_handles=True,
                background=False,
            )
        )
        return SessionResult(results)

    def gpio_handle_write(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        value: bool,
        max_stack: int = 3,
    ) -> SessionResult:
        results = self.upload_gpio_handle_write(
            program_id=program_id,
            value=value,
            max_stack=max_stack,
        ).results
        results.append(
            self.run(
                program_id=program_id,
                instruction_budget=instruction_budget,
                reset_vm=False,
                keep_handles=True,
                background=False,
            )
        )
        return SessionResult(results)

    def gpio_handle_close(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        max_stack: int = 1,
    ) -> SessionResult:
        results = self.upload_gpio_handle_close(program_id=program_id, max_stack=max_stack).results
        results.append(
            self.run(
                program_id=program_id,
                instruction_budget=instruction_budget,
                reset_vm=False,
                background=False,
            )
        )
        return SessionResult(results)

    def time_now(
        self,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        handshake: bool = False,
        query_caps: bool = False,
        max_stack: int = 1,
    ) -> SessionResult:
        results: list[ProtocolResult] = []
        if handshake:
            results.append(self.hello())
        if query_caps:
            results.append(self.capabilities())
        results.extend(self.upload_time_now(program_id=program_id, max_stack=max_stack).results)
        results.append(self.run(program_id=program_id, instruction_budget=instruction_budget))
        return SessionResult(results)

    def time_sleep_ms(
        self,
        duration_ms: int,
        *,
        program_id: int = DEFAULT_PROGRAM_ID,
        instruction_budget: int = DEFAULT_INSTRUCTION_BUDGET,
        handshake: bool = False,
        query_caps: bool = False,
        max_stack: int = 1,
    ) -> SessionResult:
        results: list[ProtocolResult] = []
        if handshake:
            results.append(self.hello())
        if query_caps:
            results.append(self.capabilities())
        results.extend(
            self.upload_time_sleep_ms(
                program_id=program_id,
                duration_ms=duration_ms,
                max_stack=max_stack,
            ).results
        )
        results.append(self.run(program_id=program_id, instruction_budget=instruction_budget))
        return SessionResult(results)

    sleep_ms = time_sleep_ms

    def run_command(self, line: str, **options: Any) -> SessionResult:
        words = line.split()
        if not words:
            return SessionResult([])
        command = words.pop(0)
        if command == "hello":
            self._ensure_no_extra(words, command)
            return SessionResult([self.hello(**options)])
        if command in {"caps", "capabilities"}:
            self._ensure_no_extra(words, command)
            return SessionResult([self.capabilities()])
        if command == "upload-blink":
            self._ensure_no_extra(words, command)
            return self.upload_blink(**options)
        if command in {"upload-gpio-read", "upload-gpio.read"}:
            return self.upload_gpio_read(
                **self._with_gpio_read_options(words, command, options, allow_budget=False)
            )
        if command in {"upload-gpio-write", "upload-gpio.write"}:
            return self.upload_gpio_write(
                **self._with_gpio_write_options(words, command, options, allow_budget=False)
            )
        if command in {"upload-gpio-open", "upload-gpio.open"}:
            return self.upload_gpio_open(
                **self._with_gpio_open_options(words, command, options, allow_budget=False)
            )
        if command in {"upload-gpio-handle-read", "upload-gpio.handle-read"}:
            self._ensure_no_extra(words, command)
            return self.upload_gpio_handle_read(**options)
        if command in {"upload-gpio-handle-write", "upload-gpio.handle-write"}:
            return self.upload_gpio_handle_write(
                **self._with_gpio_handle_write_options(words, command, options, allow_budget=False)
            )
        if command in {"upload-gpio-handle-close", "upload-gpio.handle-close"}:
            self._ensure_no_extra(words, command)
            return self.upload_gpio_handle_close(**options)
        if command in {"upload-time-now", "upload-time.now"}:
            self._ensure_no_extra(words, command)
            return self.upload_time_now(**options)
        if command in {"upload-time-sleep-ms", "upload-time.sleep_ms", "upload-sleep-ms"}:
            return self.upload_time_sleep_ms(
                **self._with_time_sleep_ms_options(words, command, options, allow_budget=False)
            )
        if command in {"store-program", "store.program"}:
            return SessionResult([self.store_program(**self._with_store_program_options(words, command, options))])
        if command == "run":
            return SessionResult([self.run(**self._with_optional_budget(words, command, options))])
        if command == "stop":
            self._ensure_no_extra(words, command)
            return SessionResult([self.stop()])
        if command == "blink":
            return self.blink(**self._with_optional_budget(words, command, options))
        if command in {"gpio-read", "gpio.read"}:
            return self.gpio_read(**self._with_gpio_read_options(words, command, options))
        if command in {"gpio-write", "gpio.write"}:
            return self.gpio_write(**self._with_gpio_write_options(words, command, options))
        if command in {"gpio-high", "gpio.high"}:
            return self.gpio_write(**self._with_gpio_level_options(words, command, options, value=True))
        if command in {"gpio-low", "gpio.low"}:
            return self.gpio_write(**self._with_gpio_level_options(words, command, options, value=False))
        if command in {"gpio-open", "gpio.open"}:
            return self.gpio_open(**self._with_gpio_open_options(words, command, options))
        if command in {"gpio-handle-read", "gpio.handle-read"}:
            return self.gpio_handle_read(**self._with_optional_budget(words, command, options))
        if command in {"gpio-handle-write", "gpio.handle-write"}:
            return self.gpio_handle_write(
                **self._with_gpio_handle_write_options(words, command, options)
            )
        if command in {"gpio-handle-close", "gpio.handle-close"}:
            return self.gpio_handle_close(**self._with_optional_budget(words, command, options))
        if command in {"time-now", "time.now", "now"}:
            return self.time_now(**self._with_optional_budget(words, command, options))
        if command in {"time-sleep-ms", "time.sleep_ms", "sleep-ms"}:
            return self.time_sleep_ms(
                **self._with_time_sleep_ms_options(words, command, options)
            )
        raise ValueError(f"unknown Board VM session command: {command}")

    def decode_response(self, response: bytes) -> dict[str, Any]:
        return _native.decode_response(response)

    def _call_native(self, func: Any, *args: Any) -> bytes:
        result = func(self.next_request_id, *args)
        self.next_request_id = int(result["next_request_id"])
        self._sent_request_id = int(result["request_id"])
        return bytes(result["frame"])

    def _dispatch(self, command: str, frame: bytes) -> ProtocolResult:
        if self._transport_source is not None:
            self.transport = self._transport_source()
        enforce_limit = self._frame_limit_enabled()
        if enforce_limit and _outgoing_payload_length(frame) > self.effective_payload_limit:
            raise FrameTooLargeError(
                f"outgoing Board VM payload exceeds {self.effective_payload_limit} bytes"
            )
        if self.transport is None:
            raise TransportError(
                f"Board VM session has no transport, so {command} was not sent; pass "
                "transport= (for a serial port, SerialTransport), or use FrameBuilder "
                "to build frames"
            )
        # Said by the native call that built ``frame``, just before this.
        request_id = self._sent_request_id
        response = None
        decoded = None
        try:
            if not hasattr(self.transport, "transact"):
                raise TypeError("Board VM transport must expose transact(frame, timeout_ms=...)")
            response = self.transport.transact(frame, timeout_ms=self.timeout_ms)
            if response is not None:
                if enforce_limit:
                    response = _snapshot_bounded_response(
                        response,
                        _wire_frame_limit(self.effective_payload_limit),
                    )
                    payload_length = _try_wire_payload_length(response)
                    if payload_length is not None and payload_length > self.effective_payload_limit:
                        raise FrameTooLargeError(
                            f"Board VM response payload exceeds {self.effective_payload_limit} bytes"
                        )
                decoded = self.decode_response(response)
            result = ProtocolResult(
                command=command, frame=frame, response=response, decoded_response=decoded
            )
            _require_done(result, request_id)
            if enforce_limit and command == "hello":
                advertised = int(decoded["payload"]["max_frame_payload"])
                if advertised == 0:
                    raise RuntimeError("HELLO_ACK max_frame_payload must be nonzero")
                self.effective_payload_limit = min(self.local_max_frame_payload, advertised)
                self._set_builtin_transport_limit(self.effective_payload_limit)
        except BoardError:
            # The link worked: keep it.
            raise
        except Exception:
            self._close_builtin_transport_after_failure()
            raise
        return result

    def _frame_limit_enabled(self) -> bool:
        transport_type = type(self.transport)
        return not (
            issubclass(transport_type, BluetoothTransport) and self.transport.native_transport
        )

    def _set_builtin_transport_limit(self, value: int) -> None:
        transport_type = type(self.transport)
        if issubclass(transport_type, TcpTransport) or (
            issubclass(transport_type, BluetoothTransport) and not self.transport.native_transport
        ):
            self.transport.set_max_frame_payload(value)

    def _close_builtin_transport_after_failure(self) -> None:
        transport_type = type(self.transport)
        if issubclass(transport_type, TcpTransport) or (
            issubclass(transport_type, BluetoothTransport) and not self.transport.native_transport
        ):
            self.transport._close_after_failure()

    @staticmethod
    def _ensure_no_extra(words: Iterable[str], command: str) -> None:
        words = list(words)
        if words:
            raise ValueError(f"{command} got unexpected argument: {words[0]}")

    def _with_optional_budget(self, words: list[str], command: str, options: dict[str, Any]) -> dict[str, Any]:
        merged = dict(options)
        if words:
            merged["instruction_budget"] = int(words.pop(0))
        self._ensure_no_extra(words, command)
        return merged

    @staticmethod
    def _run_flags(
        *,
        flags: int | None,
        reset_vm: bool,
        keep_handles: bool,
        background: bool,
    ) -> int:
        if flags is not None:
            return int(flags)
        value = 0
        if reset_vm:
            value |= RUN_FLAG_RESET_VM_BEFORE_RUN
        if keep_handles:
            value |= RUN_FLAG_KEEP_HANDLES_AFTER_RUN
        if background:
            value |= RUN_FLAG_BACKGROUND_RUN
        return value

    def _with_store_program_options(
        self,
        words: list[str],
        command: str,
        options: dict[str, Any],
    ) -> dict[str, Any]:
        merged = dict(options)
        if words:
            merged["program_id"] = int(words.pop(0))
        if words:
            merged["slot"] = int(words.pop(0))
        if words:
            merged["boot_policy"] = words.pop(0)
        self._ensure_no_extra(words, command)
        return merged

    def _with_gpio_read_options(
        self,
        words: list[str],
        command: str,
        options: dict[str, Any],
        *,
        allow_budget: bool = True,
    ) -> dict[str, Any]:
        merged = dict(options)
        if words:
            merged["pin"] = int(words.pop(0))
        if words:
            mode_or_budget = words.pop(0)
            if allow_budget and mode_or_budget.isdecimal():
                merged["instruction_budget"] = int(mode_or_budget)
            else:
                merged["mode"] = mode_or_budget
        if allow_budget and words:
            merged["instruction_budget"] = int(words.pop(0))
        self._ensure_no_extra(words, command)
        if "pin" not in merged:
            raise ValueError(f"{command} requires pin")
        return merged

    def _with_time_sleep_ms_options(
        self,
        words: list[str],
        command: str,
        options: dict[str, Any],
        *,
        allow_budget: bool = True,
    ) -> dict[str, Any]:
        merged = dict(options)
        if words:
            merged["duration_ms"] = int(words.pop(0))
        if allow_budget and words:
            merged["instruction_budget"] = int(words.pop(0))
        self._ensure_no_extra(words, command)
        if "duration_ms" not in merged:
            raise ValueError(f"{command} requires duration_ms")
        return merged

    @staticmethod
    def _gpio_read_mode(mode: str | int) -> int:
        if isinstance(mode, int):
            return mode
        normalized = str(mode).replace("-", "_")
        if normalized.isdecimal():
            return int(normalized)
        try:
            return GPIO_READ_MODES[normalized]
        except KeyError as exc:
            raise ValueError(f"unsupported GPIO read mode: {mode!r}") from exc

    @staticmethod
    def _gpio_mode(mode: str | int) -> int:
        if isinstance(mode, int):
            return mode
        normalized = str(mode).replace("-", "_")
        if normalized.isdecimal():
            return int(normalized)
        try:
            return GPIO_MODES[normalized]
        except KeyError as exc:
            raise ValueError(f"unsupported GPIO mode: {mode!r}") from exc

    @staticmethod
    def _boot_policy(policy: str | int) -> int:
        if isinstance(policy, int):
            return policy
        normalized = str(policy).replace("-", "_")
        if normalized.isdecimal():
            return int(normalized)
        try:
            return BOOT_POLICIES[normalized]
        except KeyError as exc:
            raise ValueError(f"unsupported boot policy: {policy!r}") from exc

    def _with_gpio_write_options(
        self,
        words: list[str],
        command: str,
        options: dict[str, Any],
        *,
        allow_budget: bool = True,
    ) -> dict[str, Any]:
        merged = dict(options)
        if words:
            merged["pin"] = int(words.pop(0))
        if words:
            merged["value"] = self._gpio_write_value(words.pop(0))
        if allow_budget and words:
            merged["instruction_budget"] = int(words.pop(0))
        self._ensure_no_extra(words, command)
        if "pin" not in merged:
            raise ValueError(f"{command} requires pin")
        if "value" not in merged:
            raise ValueError(f"{command} requires value")
        return merged

    def _with_gpio_open_options(
        self,
        words: list[str],
        command: str,
        options: dict[str, Any],
        *,
        allow_budget: bool = True,
    ) -> dict[str, Any]:
        merged = dict(options)
        if words:
            merged["pin"] = int(words.pop(0))
        if words:
            mode_or_budget = words.pop(0)
            if allow_budget and mode_or_budget.isdecimal():
                merged["instruction_budget"] = int(mode_or_budget)
            else:
                merged["mode"] = mode_or_budget
        if allow_budget and words:
            merged["instruction_budget"] = int(words.pop(0))
        self._ensure_no_extra(words, command)
        if "pin" not in merged:
            raise ValueError(f"{command} requires pin")
        return merged

    def _with_gpio_handle_write_options(
        self,
        words: list[str],
        command: str,
        options: dict[str, Any],
        *,
        allow_budget: bool = True,
    ) -> dict[str, Any]:
        merged = dict(options)
        if words:
            merged["value"] = self._gpio_write_value(words.pop(0))
        if allow_budget and words:
            merged["instruction_budget"] = int(words.pop(0))
        self._ensure_no_extra(words, command)
        if "value" not in merged:
            raise ValueError(f"{command} requires value")
        return merged

    def _with_gpio_level_options(
        self,
        words: list[str],
        command: str,
        options: dict[str, Any],
        *,
        value: bool,
    ) -> dict[str, Any]:
        merged = dict(options)
        if words:
            merged["pin"] = int(words.pop(0))
        if words:
            merged["instruction_budget"] = int(words.pop(0))
        self._ensure_no_extra(words, command)
        if "pin" not in merged:
            raise ValueError(f"{command} requires pin")
        merged["value"] = value
        return merged

    @staticmethod
    def _gpio_write_value(value: str | int | bool) -> bool:
        if isinstance(value, bool):
            return value
        if isinstance(value, int):
            return value != 0
        normalized = str(value).strip().lower().replace("-", "_")
        if normalized in {"1", "true", "high", "on"}:
            return True
        if normalized in {"0", "false", "low", "off"}:
            return False
        raise ValueError(f"unsupported GPIO write value: {value!r}")


class FrameBuilder(Session):
    """The frames a session would send, with no board and no replies.

    Its calls are :class:`Session`'s, so a whole ``blink`` or ``run_command``
    can be turned into frames.  Each result has ``response`` ``None``: nothing
    was sent and nothing was done, and the type says so.

    ```python
    frames = FrameBuilder().blink(pin=13).frames
    ```
    """

    def __init__(
        self, *, next_request_id: int = 1, max_frame_payload: int = DEFAULT_MAX_FRAME_PAYLOAD
    ):
        super().__init__(
            next_request_id=next_request_id, max_frame_payload=max_frame_payload
        )

    def _dispatch(self, command: str, frame: bytes) -> ProtocolResult:
        if _outgoing_payload_length(frame) > self.effective_payload_limit:
            raise FrameTooLargeError(
                f"outgoing Board VM payload exceeds {self.effective_payload_limit} bytes"
            )
        return ProtocolResult(command=command, frame=frame, response=None, decoded_response=None)


class Connection:
    def __init__(
        self,
        *,
        target: BoardTarget,
        port: str | None,
        transport: Any = None,
        endpoint: str | None = None,
        connection_option: dict[str, Any] | None = None,
        runner: Any = None,
        cargo_workspace: str | pathlib.Path | None = None,
        firmware_image: str | pathlib.Path | None = None,
        device_discovery: Any = None,
        pico_uf2_mount: str | pathlib.Path | None = None,
        pico_uf2_roots: Iterable[str | pathlib.Path] | None = None,
        pico_runtime_port: bool = True,
        pico_runtime_port_wait_ms: int = DEFAULT_PICO_RUNTIME_PORT_WAIT_MS,
        pico_runtime_port_poll_ms: int = DEFAULT_PICO_RUNTIME_PORT_POLL_MS,
        timeout_ms: int = DEFAULT_TIMEOUT_MS,
        max_frame_payload: int = DEFAULT_MAX_FRAME_PAYLOAD,
        bluetooth_backend_plan: dict[str, Any] | None = None,
        esp_upload_options: dict[str, Any] | None = None,
        pico_uf2_upload_options: dict[str, Any] | None = None,
        serial_transport: Any = SerialTransport,
    ):
        self.serial_transport = serial_transport
        self.target = target
        self.port = None if port is None else str(port)
        self.transport = transport
        # True only for a transport this connection built, which it must close.
        # One passed in stays the caller's.
        self._owns_transport = False
        self._closed = False
        self.endpoint = None if endpoint is None else str(endpoint)
        self.connection_option = dict(connection_option or select_connection_option(target.board_id))
        self.runner = _default_runner if runner is None else runner
        self.cargo_workspace = pathlib.Path(cargo_workspace or DEFAULT_RUST_WORKSPACE)
        self.firmware_image = None if firmware_image is None else str(firmware_image)
        self.device_discovery = devices if device_discovery is None else device_discovery
        self.pico_uf2_mount = None if pico_uf2_mount is None else str(pico_uf2_mount)
        self.pico_uf2_roots = None if pico_uf2_roots is None else [str(root) for root in pico_uf2_roots]
        self.pico_runtime_port = pico_runtime_port
        self.pico_runtime_port_wait_ms = int(pico_runtime_port_wait_ms)
        self.pico_runtime_port_poll_ms = int(pico_runtime_port_poll_ms)
        self.timeout_ms = int(timeout_ms)
        self.max_frame_payload = _validate_max_frame_payload(max_frame_payload)
        self.bluetooth_backend_plan = None if bluetooth_backend_plan is None else dict(bluetooth_backend_plan)
        self.esp_upload_options = dict(esp_upload_options or {})
        self.pico_uf2_upload_options = dict(pico_uf2_upload_options or {})

    @property
    def board_id(self) -> str:
        return self.target.board_id

    @property
    def family(self) -> str:
        return self.target.family

    @property
    def connection_transport(self) -> str | None:
        transport = self.connection_option.get("transport")
        return None if transport is None else str(transport)

    @property
    def serial_connection(self) -> bool:
        return self.connection_transport in {None, "serial"}

    @property
    def wireless_connection(self) -> bool:
        return not self.serial_connection and self.connection_transport != "sim"

    @property
    def ota_connection(self) -> bool:
        return bool(self.connection_option.get("ota_update"))

    def session(self, **options: Any) -> Session:
        """A session over this connection's transport.

        Unless a ``transport=`` is given, the session asks the connection for it
        at every exchange, so it follows a port that was closed for a flash, and
        stops when the connection is closed.
        """
        follows = "transport" not in options
        if follows:
            options["transport"] = self._active_transport()
        options.setdefault("max_frame_payload", self.max_frame_payload)
        session = Session(**options)
        if follows:
            session._transport_source = self._active_transport
        return session

    @property
    def closed(self) -> bool:
        return self._closed

    def close(self) -> None:
        """Close what this connection opened.  Safe to call twice."""
        self._closed = True
        self._release_owned_transport()

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *_exc: object) -> None:
        self.close()

    def _release_owned_transport(self) -> None:
        """Close and forget a transport this connection built, if it has one."""
        if not self._owns_transport:
            return
        transport, self.transport = self.transport, None
        self._owns_transport = False
        close = getattr(transport, "close", None)
        if close is not None:
            close()

    def _require_open(self) -> None:
        if self._closed:
            raise TransportError("this Board VM connection is closed")

    def smoke(
        self,
        *,
        host_name: str = DEFAULT_HOST_NAME,
        host_nonce: int = DEFAULT_HOST_NONCE,
        query_caps: bool = True,
    ) -> SessionResult:
        """:meth:`Session.smoke` over this connection."""
        return self.session().smoke(
            host_name=host_name,
            host_nonce=host_nonce,
            query_caps=query_caps,
        )

    def flash(self) -> Any:
        self._require_open()
        if self.connection_transport == "sim" or is_sim_endpoint(self.endpoint):
            raise ValueError("a simulated board cannot be flashed")
        if self.firmware_image is None:
            raise ValueError("Board VM flash requires firmware_image")
        if not self.serial_connection and self.family != "raspberry_pi_pico":
            display_name = self.connection_option.get("display_name", self.connection_transport)
            raise ValueError(
                f"{display_name} flashing is known in target metadata, but Python host flashing "
                f"over {self.connection_transport} is not wired yet; choose via='serial'"
            )
        # The upload tool needs the port to itself.
        self._release_owned_transport()
        if self.family == "esp32":
            command = esp_upload_command(
                self.board_id,
                port=self.port,
                image=self.firmware_image,
                **self.esp_upload_options,
            )
            return self._run_board_vm(command)
        if self.family == "raspberry_pi_pico":
            command = pico_uf2_upload_command(
                self.board_id,
                image=self.firmware_image,
                mount=self.pico_uf2_mount,
                roots=self.pico_uf2_roots,
                **self.pico_uf2_upload_options,
            )
            result = self._run_board_vm(command)
            if self.pico_runtime_port:
                self.rediscover_runtime_port()
            return result
        raise ValueError(f"Python flash sugar does not support {self.board_id!r}")

    def _active_transport(self) -> Any:
        self._require_open()
        if self.transport is not None:
            return self.transport
        if is_sim_endpoint(self.endpoint):
            self._owns_transport = True
            self.transport = SimTransport(self.endpoint)
            return self.transport
        if self._tcp_endpoint_connection():
            if self.endpoint is None or not self.endpoint:
                display_name = self.connection_option.get("display_name", self.connection_transport)
                raise ValueError(
                    f"{display_name} requires a Board VM TCP endpoint; "
                    "pass endpoint='tcp://host:port' or choose via='serial'"
                )
            self._owns_transport = True
            self.transport = TcpTransport(
                self.endpoint,
                timeout_ms=self.timeout_ms,
                max_frame_payload=self.max_frame_payload,
            )
            return self.transport
        if self._bluetooth_endpoint_connection():
            if self.endpoint is None or not self.endpoint:
                display_name = self.connection_option.get("display_name", self.connection_transport)
                raise ValueError(
                    f"{display_name} requires a Board VM Bluetooth endpoint; "
                    "pass endpoint=... or choose via='serial'"
                )
            self._owns_transport = True
            self.transport = BluetoothTransport(
                self.endpoint,
                timeout_ms=self.timeout_ms,
                backend=self.bluetooth_backend_plan,
                max_frame_payload=self.max_frame_payload,
            )
            return self.transport
        if self.serial_connection and self.port:
            # Opened by the first exchange, not here, as in the Ruby SDK.
            self._owns_transport = True
            self.transport = self.serial_transport(self.port, timeout_ms=self.timeout_ms)
            return self.transport
        return None

    def _tcp_endpoint_connection(self) -> bool:
        return (
            self.connection_option.get("endpoint_transport") == "tcp_socket"
            or self.connection_option.get("endpoint_scheme") == "tcp"
        )

    def _bluetooth_endpoint_connection(self) -> bool:
        return _connection_uses_bluetooth_endpoint(self.connection_option)

    def rediscover_runtime_port(self) -> BoardDevice:
        # A transport opened on the old path is of no use on the new one.
        self._release_owned_transport()
        deadline = time.monotonic() + (self.pico_runtime_port_wait_ms / 1000)
        last_error: ValueError | None = None
        while True:
            try:
                selected = select_runtime_device(
                    self.board_id,
                    device_candidates=self.device_discovery(),
                )
                self.port = selected.port
                return selected
            except ValueError as error:
                last_error = error

            if self.pico_runtime_port_wait_ms <= 0 or time.monotonic() >= deadline:
                break
            remaining = max(0, deadline - time.monotonic())
            poll_seconds = max(self.pico_runtime_port_poll_ms / 1000, 0.01)
            time.sleep(min(poll_seconds, remaining))

        detail = "" if last_error is None else f"\n{last_error}"
        raise ValueError(
            f"Pico UF2 upload finished, but no runtime serial device was found for {self.board_id!r}.{detail}"
        )

    def _run_board_vm(self, args: list[str]) -> Any:
        command = ["cargo", "run", "-p", "board-vm-cli", "--bin", "board-vm", "--", *args]
        result = self.runner(command, cwd=str(self.cargo_workspace))
        # A tool that failed did nothing to the board.  The default runner
        # raises for that; one passed in may hand the failed result back.
        returncode = getattr(result, "returncode", 0)
        if returncode != 0:
            raise subprocess.CalledProcessError(
                returncode,
                command,
                output=getattr(result, "stdout", None),
                stderr=getattr(result, "stderr", None),
            )
        return result


def _default_runner(command: list[str], *, cwd: str | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(command, cwd=cwd, check=True, capture_output=True, text=True)


def known_targets() -> list[BoardTarget]:
    return [BoardTarget(raw) for raw in _native.known_targets()]


def detect_target(selector: str) -> BoardTarget | None:
    raw = _native.detect_target(str(selector))
    if raw is None:
        return None
    return BoardTarget(raw)


def find_target(board_id: str) -> BoardTarget | None:
    return detect_target(board_id)


def bluetooth_endpoint(endpoint: str) -> dict[str, Any] | None:
    parsed = _native.bluetooth_endpoint(str(endpoint))
    return None if parsed is None else dict(parsed)


def bluetooth_backend(endpoint: str) -> dict[str, Any] | None:
    plan = _native.bluetooth_backend(str(endpoint))
    if plan is None:
        return None
    value = dict(plan)
    value["endpoint"] = dict(value["endpoint"])
    return value


def bluetooth_transact(endpoint: str, frame: bytes | bytearray) -> bytes:
    return bytes(_native.bluetooth_transact(str(endpoint), bytes(frame)))


def bluetooth_devices() -> list[dict[str, Any]]:
    return [dict(device) for device in _native.bluetooth_devices()]


def bluetooth_endpoint_candidates(
    devices: Iterable[dict[str, Any]] | None = None,
) -> list[dict[str, Any]]:
    normalized = []
    source_devices = bluetooth_devices() if devices is None else devices
    for device in source_devices:
        device_id = _bluetooth_device_field(device, "id")
        if device_id is None:
            raise ValueError("Bluetooth discovered device id is required")

        normalized.append(
            {
                "id": str(device_id),
                "name": _optional_str(_bluetooth_device_field(device, "name")),
                "address": _optional_str(_bluetooth_device_field(device, "address")),
                "paired": bool(_bluetooth_device_field(device, "paired")),
                "service_uuids": [
                    str(value)
                    for value in _bluetooth_device_sequence(device, "service_uuids")
                ],
                "characteristic_uuids": [
                    str(value)
                    for value in _bluetooth_device_sequence(device, "characteristic_uuids")
                ],
                "board_vm_rfcomm_channels": [
                    int(value)
                    for value in _bluetooth_device_sequence(
                        device, "board_vm_rfcomm_channels"
                    )
                ],
            }
        )

    candidates = []
    for candidate in _native.bluetooth_endpoint_candidates(normalized):
        value = dict(candidate)
        value["endpoint"] = dict(value["endpoint"])
        candidates.append(value)
    return candidates


def bluetooth_connection_endpoint(
    connection_option: dict[str, Any],
    *,
    devices: Iterable[dict[str, Any]] | None = None,
    pick: bool = False,
    input_func: Any = input,
    output: Any = None,
) -> str:
    option = dict(connection_option)
    matches = _bluetooth_endpoint_matches(option, devices)
    if len(matches) == 1:
        return str(matches[0]["endpoint"]["endpoint"])
    if pick:
        return pick_bluetooth_endpoint(
            option,
            candidates=matches,
            input_func=input_func,
            output=output,
        )

    display_name = option.get("display_name") or option.get("transport") or "Bluetooth"
    if not matches:
        raise ValueError(
            f"{display_name} found no Board VM Bluetooth endpoints; "
            "pair or power on the board, pass endpoint=..., or choose via='serial'"
        )

    raise ValueError(
        f"Multiple Board VM Bluetooth endpoints match {display_name}; pass endpoint=...\n"
        f"{_bluetooth_endpoint_choice_list(matches)}"
    )


def pick_bluetooth_endpoint(
    connection_option: dict[str, Any],
    *,
    devices: Iterable[dict[str, Any]] | None = None,
    candidates: Iterable[dict[str, Any]] | None = None,
    input_func: Any = input,
    output: Any = None,
) -> str:
    option = dict(connection_option)
    matches = list(candidates) if candidates is not None else _bluetooth_endpoint_matches(option, devices)
    if len(matches) == 1:
        return str(matches[0]["endpoint"]["endpoint"])

    display_name = option.get("display_name") or option.get("transport") or "Bluetooth"
    if not matches:
        raise ValueError(
            f"{display_name} found no Board VM Bluetooth endpoints; "
            "pair or power on the board, pass endpoint=..., or choose via='serial'"
        )

    output = sys.stdout if output is None else output
    output.write(_bluetooth_endpoint_choice_list(matches))
    output.write("\n")
    output.write(f"Select Bluetooth endpoint [1-{len(matches)}]: ")
    choice = input_func("")
    try:
        index = int(str(choice).strip())
    except ValueError as error:
        raise ValueError(f"Invalid Board VM Bluetooth endpoint selection: {choice!r}") from error
    if not 1 <= index <= len(matches):
        raise ValueError(f"Invalid Board VM Bluetooth endpoint selection: {choice!r}")
    return str(matches[index - 1]["endpoint"]["endpoint"])


def _bluetooth_device_field(device: Any, key: str) -> Any:
    if isinstance(device, dict):
        return device.get(key)
    return getattr(device, key, None)


def _optional_str(value: Any) -> str | None:
    return None if value is None else str(value)


def _bluetooth_device_sequence(device: Any, key: str) -> list[Any]:
    value = _bluetooth_device_field(device, key)
    if value is None:
        return []
    return list(value)


def _bluetooth_candidate_matches_connection(
    candidate: dict[str, Any],
    connection_option: dict[str, Any],
) -> bool:
    endpoint = candidate.get("endpoint") or {}
    transport = connection_option.get("transport")
    endpoint_transport = connection_option.get("endpoint_transport")
    endpoint_scheme = connection_option.get("endpoint_scheme")
    return (
        (transport is not None and endpoint.get("transport") == transport)
        or (
            endpoint_transport is not None
            and endpoint.get("endpoint_transport") == endpoint_transport
        )
        or (
            endpoint_scheme is not None
            and endpoint.get("endpoint_scheme") == endpoint_scheme
        )
    )


def _bluetooth_endpoint_matches(
    connection_option: dict[str, Any],
    devices: Iterable[dict[str, Any]] | None,
) -> list[dict[str, Any]]:
    return [
        candidate
        for candidate in bluetooth_endpoint_candidates(devices)
        if _bluetooth_candidate_matches_connection(candidate, connection_option)
    ]


def _bluetooth_endpoint_choice_list(candidates: Iterable[dict[str, Any]]) -> str:
    lines = []
    for index, candidate in enumerate(candidates, start=1):
        endpoint = candidate["endpoint"]
        display_name = (
            candidate.get("display_name")
            or candidate.get("device")
            or endpoint["endpoint"]
        )
        lines.append(
            f"{index}. {display_name}{_bluetooth_candidate_pairing_status(candidate)} - {endpoint['endpoint']}"
        )
    return "\n".join(lines)


def _bluetooth_candidate_pairing_status(candidate: dict[str, Any]) -> str:
    if candidate.get("requires_pairing"):
        return " [pairing required]"
    if candidate.get("paired"):
        return " [paired]"
    return ""


def connection_options(selector: str) -> list[dict[str, Any]]:
    target = detect_target(selector)
    if target is None:
        raise ValueError(f"unsupported board: {selector!r}")
    return target.connection_options


def connection_option_list(selector: str) -> str:
    options = connection_options(selector)
    if not options:
        return f"No Board VM connection options found for {selector}."

    lines = []
    for index, option in enumerate(options, start=1):
        badges = []
        if option.get("command_transport"):
            badges.append("commands")
        if option.get("ota_update"):
            badges.append("OTA")
        badge_label = f" [{', '.join(badges)}]" if badges else ""
        lines.append(
            f"{index}. {option['display_name']}{badge_label} - requires {option['requires']}"
        )
    return "\n".join(lines)


def select_connection_option(
    selector: str,
    *,
    transport: str | None = None,
    ota: bool = False,
) -> dict[str, Any]:
    options = connection_options(selector)
    matches = [option for option in options if option.get("command_transport")]
    if ota:
        matches = [option for option in matches if option.get("ota_update")]

    if transport is not None:
        normalized_transport = _normalize_connection_transport(transport)
        selected = next(
            (option for option in options if option["transport"] == normalized_transport),
            None,
        )
        if selected is not None and (not ota or selected.get("ota_update")):
            return dict(selected)
        raise ValueError(
            f"No {normalized_transport} connection option for {selector!r}.\n"
            f"{connection_option_list(selector)}"
        )

    serial = next((option for option in matches if option["transport"] == "serial"), None)
    if serial is not None and not ota:
        return dict(serial)
    if len(matches) == 1:
        return dict(matches[0])

    reason = "No matching connection option" if not matches else "Multiple connection options match"
    raise ValueError(f"{reason} for {selector!r}.\n{connection_option_list(selector)}")


def _normalize_connection_transport(transport: str) -> str:
    normalized = str(transport).strip().lower().replace("-", "_").replace(" ", "_").replace("/", "_")
    aliases = {
        "usb": "serial",
        "usb_serial": "serial",
        "serial_port": "serial",
        "wi_fi": "wifi",
        "wireless": "wifi",
        "ble": "bluetooth_le",
        "bluetooth": "bluetooth_le",
        "bluetooth_low_energy": "bluetooth_le",
    }
    return aliases.get(normalized, normalized)


def pick_connection_option(
    selector: str,
    *,
    input_func: Any = input,
    output: Any = None,
) -> dict[str, Any]:
    options = connection_options(selector)
    if not options:
        raise ValueError(f"No Board VM connection options found for {selector!r}.")

    output = sys.stdout if output is None else output
    output.write(connection_option_list(selector))
    output.write("\n")
    output.write(f"Select connection [1-{len(options)}]: ")
    choice = input_func("")
    try:
        index = int(str(choice).strip())
    except ValueError as error:
        raise ValueError(f"Invalid Board VM connection selection: {choice!r}") from error
    if not 1 <= index <= len(options):
        raise ValueError(f"Invalid Board VM connection selection: {choice!r}")
    return dict(options[index - 1])


def esp_upload_options(
    selector: str = "esp32-devkit-v1",
    **overrides: Any,
) -> EspUploadOptions | None:
    raw = _native.esp_upload_options(str(selector))
    if raw is None:
        return None
    merged = dict(raw)
    merged.update(overrides)
    return EspUploadOptions(merged)


def pico_uf2_upload_options(
    selector: str = "raspberry-pi-pico",
    **overrides: Any,
) -> PicoUf2UploadOptions | None:
    raw = _native.pico_uf2_upload_options(str(selector))
    if raw is None:
        return None
    merged = dict(raw)
    merged.update(overrides)
    return PicoUf2UploadOptions(merged)


def pico_uf2_mounts(roots: Iterable[str] | None = None) -> list[str]:
    if roots is None:
        return [str(mount) for mount in _native.pico_uf2_mounts()]
    return [str(mount) for mount in _native.pico_uf2_mounts([str(root) for root in roots])]


def _pico_uf2_mount_list(mounts: Iterable[str]) -> str:
    return "\n".join(f"{index}. {mount}" for index, mount in enumerate(mounts, start=1))


def pico_uf2_mount(roots: Iterable[str] | None = None) -> str:
    mounts = pico_uf2_mounts(roots)
    if len(mounts) == 1:
        return mounts[0]
    if not mounts:
        raise ValueError(
            "No Pico BOOTSEL UF2 mount found. "
            "Hold BOOTSEL while plugging in the Pico/Pico W."
        )
    raise ValueError(
        "Multiple Pico BOOTSEL UF2 mounts found; choose one.\n"
        f"{_pico_uf2_mount_list(mounts)}"
    )


DeviceReference = BoardDevice | dict[str, Any] | str | int


def select_device(
    selector: str = "auto",
    *,
    device: DeviceReference | None = None,
    device_candidates: Iterable[BoardDevice | dict[str, Any]] | None = None,
) -> BoardDevice:
    candidates = [
        item if isinstance(item, BoardDevice) else BoardDevice(item)
        for item in (devices() if device_candidates is None else device_candidates)
    ]

    if isinstance(device, BoardDevice):
        return device
    if isinstance(device, dict):
        return BoardDevice(device)
    if isinstance(device, int):
        try:
            return candidates[device]
        except IndexError as error:
            raise ValueError(f"No Board VM device at index {device}.") from error
    if device is not None:
        needle = str(device)
        for candidate in candidates:
            if candidate.id == needle or candidate.port == needle:
                return candidate
        raise ValueError(f"No Board VM device named {needle!r}.\n{device_list(candidates)}")

    target = None if selector == "auto" else detect_target(selector)
    if selector != "auto" and target is None:
        raise ValueError(f"unsupported board: {selector!r}")

    if target is None:
        matches = [candidate for candidate in candidates if candidate.target is not None]
    else:
        exact_matches = [
            candidate
            for candidate in candidates
            if candidate.target is not None and candidate.target.board_id == target.board_id
        ]
        matches = exact_matches or [
            candidate for candidate in candidates if candidate.target is None
        ]

    if target is None and not matches and len(candidates) == 1:
        matches = candidates
    if len(matches) == 1:
        return matches[0]

    if not candidates:
        raise ValueError("No Board VM devices found. Plug in a board or pass an explicit device.")

    if not matches and target is None:
        reason = "Multiple Board VM devices found; choose one"
    elif not matches:
        reason = "No matching Board VM device found"
    else:
        reason = "Multiple Board VM devices match"
    raise ValueError(f"{reason}.\n{device_list(candidates)}")


def runtime_devices(
    selector: str = "auto",
    *,
    device_candidates: Iterable[BoardDevice | dict[str, Any]] | None = None,
) -> list[BoardDevice]:
    candidates = [
        item if isinstance(item, BoardDevice) else BoardDevice(item)
        for item in (devices() if device_candidates is None else device_candidates)
        if not (item.bootloader if isinstance(item, BoardDevice) else item.get("bootloader", False))
    ]
    target = None if selector == "auto" else detect_target(selector)
    if selector != "auto" and target is None:
        raise ValueError(f"unsupported board: {selector!r}")

    if target is None:
        matches = [candidate for candidate in candidates if candidate.target is not None]
        if not matches and len(candidates) == 1:
            return candidates
        return matches

    exact_matches = [
        candidate
        for candidate in candidates
        if candidate.target is not None and candidate.target.board_id == target.board_id
    ]
    if exact_matches:
        return exact_matches
    return [candidate for candidate in candidates if candidate.target is None]


def select_runtime_device(
    selector: str = "auto",
    *,
    device_candidates: Iterable[BoardDevice | dict[str, Any]] | None = None,
) -> BoardDevice:
    candidates = [
        item if isinstance(item, BoardDevice) else BoardDevice(item)
        for item in (devices() if device_candidates is None else device_candidates)
    ]
    matches = runtime_devices(selector, device_candidates=candidates)
    if len(matches) == 1:
        return matches[0]

    if not candidates:
        raise ValueError(
            "No Board VM runtime serial devices found. "
            "Plug in a board or pass an explicit port."
        )

    reason = (
        "No matching runtime serial device found"
        if not matches
        else "Multiple runtime serial devices match"
    )
    raise ValueError(f"{reason}.\n{device_list(candidates)}")


def pick_device(
    selector: str = "auto",
    *,
    device_candidates: Iterable[BoardDevice | dict[str, Any]] | None = None,
    input_func: Any = input,
    output: Any = None,
) -> BoardDevice:
    candidates = [
        item if isinstance(item, BoardDevice) else BoardDevice(item)
        for item in (devices() if device_candidates is None else device_candidates)
    ]
    if not candidates:
        raise ValueError("No Board VM devices found. Plug in a board.")

    try:
        return select_device(selector, device_candidates=candidates)
    except ValueError:
        pass

    output = sys.stdout if output is None else output
    output.write(device_list(candidates))
    output.write("\n")
    output.write(f"Select board [1-{len(candidates)}]: ")
    choice = input_func("")
    try:
        index = int(str(choice).strip())
    except ValueError as error:
        raise ValueError(f"Invalid Board VM device selection: {choice!r}") from error
    if not 1 <= index <= len(candidates):
        raise ValueError(f"Invalid Board VM device selection: {choice!r}")

    selected = candidates[index - 1]
    target = None if selector == "auto" else detect_target(selector)
    if target is not None and selected.target is not None and selected.target.board_id != target.board_id:
        raise ValueError(
            f"Selected {selected.port} is {selected.target.board_id}, not {target.board_id}."
        )
    return selected


def esp_upload_command(
    selector: str = "esp32-devkit-v1",
    *,
    port: str | None = None,
    device: DeviceReference | None = None,
    device_candidates: Iterable[BoardDevice | dict[str, Any]] | None = None,
    image: str,
    **overrides: Any,
) -> list[str]:
    options = esp_upload_options(selector, **overrides)
    if options is None:
        raise ValueError(f"ESP upload is not supported for {selector!r}")

    if port is None:
        port = select_device(
            selector,
            device=device,
            device_candidates=device_candidates,
        ).port

    command = [
        "esp-upload",
        "--port",
        str(port),
        "--image",
        str(image),
        "--baud",
        str(options.baud_rate),
        "--timeout-ms",
        str(options.timeout_ms),
        "--offset",
        str(options.offset),
        "--block-size",
        str(options.block_size),
    ]
    if options.flash_size is not None:
        command.extend(["--flash-size", str(options.flash_size)])
    if not options.reset_into_bootloader:
        command.append("--no-reset")
    if not options.verify_md5:
        command.append("--no-verify")
    if options.stay_in_bootloader:
        command.append("--stay-in-bootloader")
    return command


def pico_uf2_upload_command(
    selector: str = "raspberry-pi-pico",
    *,
    image: str,
    mount: str | None = None,
    roots: Iterable[str] | None = None,
    auto_mount: bool = True,
    **overrides: Any,
) -> list[str]:
    options = pico_uf2_upload_options(selector, **overrides)
    if options is None:
        raise ValueError(f"Pico UF2 upload is not supported for {selector!r}")

    selected_mount = mount
    if selected_mount is None and auto_mount:
        selected_mount = pico_uf2_mount(roots)

    command = [
        options.command,
        "--image",
        str(image),
    ]
    if selected_mount is not None:
        command.extend(["--mount", str(selected_mount)])
    return command


def connect(
    selector: str = "auto",
    *,
    port: str | None = None,
    device: DeviceReference | None = None,
    device_candidates: Iterable[BoardDevice | dict[str, Any]] | None = None,
    pick: bool = False,
    via: str | None = None,
    connection_option: dict[str, Any] | None = None,
    pick_connection: bool = False,
    input_func: Any = input,
    output: Any = None,
    flash: bool = False,
    smoke: bool = False,
    transport: Any = None,
    endpoint: str | None = None,
    bluetooth_devices: Iterable[dict[str, Any]] | None = None,
    bluetooth_backend_plan: dict[str, Any] | None = None,
    pick_bluetooth_endpoint: bool = False,
    timeout_ms: int = DEFAULT_TIMEOUT_MS,
    runner: Any = None,
    cargo_workspace: str | pathlib.Path | None = None,
    firmware_image: str | pathlib.Path | None = None,
    esp_image: str | pathlib.Path | None = None,
    device_discovery: Any = None,
    pico_uf2_mount: str | pathlib.Path | None = None,
    pico_uf2_roots: Iterable[str | pathlib.Path] | None = None,
    pico_runtime_port: bool = True,
    pico_runtime_port_wait_ms: int = DEFAULT_PICO_RUNTIME_PORT_WAIT_MS,
    pico_runtime_port_poll_ms: int = DEFAULT_PICO_RUNTIME_PORT_POLL_MS,
    max_frame_payload: int = DEFAULT_MAX_FRAME_PAYLOAD,
    esp_upload_options: dict[str, Any] | None = None,
    pico_uf2_upload_options: dict[str, Any] | None = None,
    serial_transport: Any = SerialTransport,
) -> Connection:
    if is_sim_endpoint(endpoint):
        # Decided before anything looks at the host's devices: a simulated
        # board has no port to discover, pick or open.
        conflicting = {
            "port": port,
            "device": device,
            "via": via,
            "connection_option": connection_option,
            "transport": transport,
            "firmware_image": firmware_image or esp_image,
            "flash": flash or None,
            "pick": pick or None,
            "pick_connection": pick_connection or None,
            "pick_bluetooth_endpoint": pick_bluetooth_endpoint or None,
        }
        given = [name for name, value in conflicting.items() if value is not None]
        if given:
            raise ValueError(f"a sim:// endpoint cannot be combined with {', '.join(given)}")
        return _connect_sim(
            selector,
            endpoint,
            smoke=smoke,
            timeout_ms=timeout_ms,
            max_frame_payload=max_frame_payload,
        )

    selected_device = None
    explicit_target = None if selector == "auto" else detect_target(selector)
    if selector != "auto" and explicit_target is None:
        raise ValueError(f"unsupported board: {selector!r}")

    selected_connection_option = None
    if explicit_target is not None:
        selected_connection_option = _resolve_connection_option(
            explicit_target.board_id,
            via=via,
            connection_option=connection_option,
            pick_connection=pick_connection,
            input_func=input_func,
            output=output,
        )

    needs_device_for_target = explicit_target is None and port is None
    needs_serial_port = _connection_uses_serial_port(selected_connection_option) and not _flash_without_port(
        explicit_target.board_id if explicit_target is not None else selector,
        flash,
    )
    if pick and port is None and device is None and (needs_device_for_target or needs_serial_port):
        selected_device = pick_device(
            selector,
            device_candidates=device_candidates,
            input_func=input_func,
            output=output,
        )
    elif device is not None:
        selected_device = select_device(
            selector,
            device=device,
            device_candidates=device_candidates,
        )
    elif port is None and (needs_device_for_target or needs_serial_port):
        selected_device = select_device(selector, device_candidates=device_candidates)

    selected_port = port or (selected_device.port if selected_device is not None else None)
    target = _connection_target(selector, selected_device, selected_port)
    selected_connection_option = selected_connection_option or _resolve_connection_option(
        target.board_id,
        via=via,
        connection_option=connection_option,
        pick_connection=pick_connection,
        input_func=input_func,
        output=output,
    )
    selected_endpoint = endpoint
    if selected_endpoint is None and _connection_uses_bluetooth_endpoint(
        selected_connection_option
    ):
        selected_endpoint = bluetooth_connection_endpoint(
            selected_connection_option,
            devices=bluetooth_devices,
            pick=pick or pick_bluetooth_endpoint,
            input_func=input_func,
            output=output,
        )
    connection = Connection(
        target=target,
        port=selected_port,
        transport=transport,
        endpoint=selected_endpoint,
        connection_option=selected_connection_option,
        runner=runner,
        cargo_workspace=cargo_workspace,
        firmware_image=firmware_image or esp_image,
        device_discovery=device_discovery,
        pico_uf2_mount=pico_uf2_mount,
        pico_uf2_roots=pico_uf2_roots,
        pico_runtime_port=pico_runtime_port,
        pico_runtime_port_wait_ms=pico_runtime_port_wait_ms,
        pico_runtime_port_poll_ms=pico_runtime_port_poll_ms,
        timeout_ms=timeout_ms,
        max_frame_payload=max_frame_payload,
        bluetooth_backend_plan=bluetooth_backend_plan,
        esp_upload_options=esp_upload_options,
        pico_uf2_upload_options=pico_uf2_upload_options,
        serial_transport=serial_transport,
    )
    if flash:
        connection.flash()
    if smoke:
        _require_smoke(connection)
    return connection


def _connect_sim(
    selector: str,
    endpoint: str,
    *,
    smoke: bool,
    timeout_ms: int,
    max_frame_payload: int,
) -> Connection:
    """A connection to a new virtual board, of the kind the endpoint names."""
    wanted = None if selector == "auto" else detect_target(selector)
    if selector != "auto" and wanted is None:
        raise ValueError(f"unsupported board: {selector!r}")
    simulated = SimTransport(endpoint)
    target = find_target(simulated.board_id)
    if target is None or (wanted is not None and wanted.board_id != target.board_id):
        simulated.close()
        raise ValueError(
            f"{simulated.label} does not stand for {selector!r}; "
            "name the profile in the endpoint, for example sim://uno-r4-wifi"
        )
    connection = Connection(
        target=target,
        port=None,
        transport=simulated,
        endpoint=endpoint,
        connection_option={"transport": "sim", "display_name": simulated.label},
        timeout_ms=timeout_ms,
        max_frame_payload=max_frame_payload,
    )
    # Built here, so the connection's to close.
    connection._owns_transport = True
    if smoke:
        _require_smoke(connection)
    return connection


def _require_smoke(connection: Connection) -> None:
    """``connect(smoke=True)``: pass only if the board did every step.

    :meth:`Session.smoke` raises on anything else, a missing reply included.

    The connection is not handed out on failure, so it is closed here, which
    leaves alone a transport the caller passed in.
    """
    try:
        connection.smoke()
    except BaseException:
        connection.close()
        raise


def _resolve_connection_option(
    selector: str,
    *,
    via: str | None,
    connection_option: dict[str, Any] | None,
    pick_connection: bool,
    input_func: Any,
    output: Any,
) -> dict[str, Any]:
    if connection_option is not None:
        return dict(connection_option)
    if pick_connection:
        return pick_connection_option(selector, input_func=input_func, output=output)
    return select_connection_option(selector, transport=via)


def _connection_uses_serial_port(connection_option: dict[str, Any] | None) -> bool:
    return connection_option is None or connection_option.get("transport") == "serial"


def _connection_uses_bluetooth_endpoint(connection_option: dict[str, Any] | None) -> bool:
    if connection_option is None:
        return False
    return (
        connection_option.get("transport") in {"bluetooth_le", "bluetooth_classic"}
        or connection_option.get("endpoint_transport")
        in {"bluetooth_le_gatt", "bluetooth_classic_rfcomm"}
        or connection_option.get("endpoint_scheme") in {"ble", "btspp", "rfcomm"}
    )


def _parse_tcp_endpoint(endpoint: str) -> tuple[str, int]:
    parsed = urlparse(endpoint if "://" in endpoint else f"tcp://{endpoint}")
    if parsed.scheme != "tcp" or parsed.hostname is None or parsed.port is None:
        raise ValueError("Board VM TCP endpoint must look like tcp://host:port")
    return parsed.hostname, int(parsed.port)


def uno_r4_wifi(**options: Any) -> Connection:
    return connect("arduino-uno-r4-wifi", **options)


def esp32_devkit_v1(**options: Any) -> Connection:
    return connect("esp32-devkit-v1", **options)


def esp32(**options: Any) -> Connection:
    return esp32_devkit_v1(**options)


def raspberry_pi_pico(**options: Any) -> Connection:
    return connect("raspberry-pi-pico", **options)


def pico(**options: Any) -> Connection:
    return raspberry_pi_pico(**options)


def raspberry_pi_pico_w(**options: Any) -> Connection:
    return connect("raspberry-pi-pico-w", **options)


def pico_w(**options: Any) -> Connection:
    return raspberry_pi_pico_w(**options)


def _connection_target(
    selector: str,
    selected_device: BoardDevice | None,
    selected_port: str | None,
) -> BoardTarget:
    if selector != "auto":
        target = detect_target(selector)
        if target is None:
            raise ValueError(f"unsupported board: {selector!r}")
        return target
    if selected_device is not None and selected_device.target is not None:
        return selected_device.target
    if selected_port is not None:
        target = detect_target("arduino-uno-r4-wifi")
        if target is not None:
            return target
    raise ValueError(f"Could not infer the board for {selected_port or 'the selected device'}.\n{device_list()}")


def _flash_without_port(selector: str, flash: bool) -> bool:
    if not flash:
        return False
    target = detect_target(selector)
    return target is not None and target.family == "raspberry_pi_pico"


def devices(paths: Iterable[str] | None = None) -> list[BoardDevice]:
    raw_devices = (
        _native.discover_devices()
        if paths is None
        else _native.classify_devices([str(path) for path in paths])
    )
    return [BoardDevice(raw) for raw in raw_devices]


def device_list(device_candidates: Iterable[BoardDevice | dict[str, Any]] | None = None) -> str:
    items = list(devices() if device_candidates is None else device_candidates)
    if not items:
        return "No Board VM devices found."

    lines = []
    for index, item in enumerate(items, start=1):
        device = item if isinstance(item, BoardDevice) else BoardDevice(item)
        target = device.target
        target_name = target.display_name if target is not None else "Unknown board"
        confidence = f", {device.target_confidence}% match" if device.target_confidence > 0 else ""
        tags = f" [{', '.join(device.tags)}]" if device.tags else ""
        lines.append(f"{index}. {target_name} - {device.port}{confidence}{tags}")
    return "\n".join(lines)


__all__ = [
    "BOOT_POLICIES",
    "DEFAULT_PICO_RUNTIME_PORT_POLL_MS",
    "DEFAULT_PICO_RUNTIME_PORT_WAIT_MS",
    "DEFAULT_RUN_FLAGS",
    "DEFAULT_RUST_WORKSPACE",
    "GPIO_MODES",
    "GPIO_READ_MODES",
    "RUN_FLAGS",
    "RUN_FLAG_BACKGROUND_RUN",
    "RUN_FLAG_KEEP_HANDLES_AFTER_RUN",
    "RUN_FLAG_RESET_VM_BEFORE_RUN",
    "BluetoothTransport",
    "BoardDescriptor",
    "BoardDevice",
    "BoardError",
    "BoardTarget",
    "Capability",
    "Connection",
    "EspUploadOptions",
    "FrameBuilder",
    "NativeSerialLink",
    "PicoUf2UploadOptions",
    "Program",
    "ProtocolError",
    "ProtocolResult",
    "SerialTransport",
    "SerialTransportError",
    "Session",
    "SessionResult",
    "SimChannel",
    "SimDeviceError",
    "SimEvents",
    "SimTransport",
    "SimTransportError",
    "TcpTransport",
    "TransportError",
    "bluetooth_backend",
    "bluetooth_connection_endpoint",
    "bluetooth_devices",
    "bluetooth_endpoint",
    "bluetooth_endpoint_candidates",
    "bluetooth_transact",
    "connect",
    "connection_option_list",
    "connection_options",
    "detect_target",
    "device_list",
    "devices",
    "esp32",
    "esp32_devkit_v1",
    "esp_upload_command",
    "esp_upload_options",
    "find_target",
    "known_targets",
    "pick_bluetooth_endpoint",
    "pick_connection_option",
    "pick_device",
    "pico",
    "pico_uf2_mount",
    "pico_uf2_mounts",
    "pico_uf2_upload_command",
    "pico_uf2_upload_options",
    "pico_w",
    "raspberry_pi_pico",
    "raspberry_pi_pico_w",
    "runtime_devices",
    "select_connection_option",
    "select_device",
    "select_runtime_device",
    "uno_r4_wifi",
    "workloads",
]

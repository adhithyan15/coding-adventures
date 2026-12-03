import io
import pathlib
import socket
import struct
import tempfile
import threading
import time

import pytest

import board_vm_native as board_vm_native_module
from board_vm_native import (
    BluetoothTransport,
    BoardDescriptor,
    BoardDevice,
    BoardTarget,
    Connection,
    EspUploadOptions,
    FrameLimitConfigurationError,
    FrameTooLargeError,
    PicoUf2UploadOptions,
    ProtocolResult,
    Session,
    TcpTransport,
    UnsupportedTimeoutError,
    bluetooth_connection_endpoint,
    bluetooth_devices,
    bluetooth_endpoint,
    bluetooth_endpoint_candidates,
    connect,
    connection_option_list,
    connection_options,
    detect_target,
    device_list,
    devices,
    esp_upload_command,
    esp_upload_options,
    find_target,
    known_targets,
    pick_connection_option,
    pick_device,
    pico,
    pico_uf2_mount,
    pico_uf2_mounts,
    pico_uf2_upload_command,
    pico_uf2_upload_options,
    runtime_devices,
    select_connection_option,
    select_device,
    select_runtime_device,
)


class FakeWriteTransport:
    def __init__(self):
        self.frames = []

    def write(self, frame):
        self.frames.append(frame)


class FakeRunner:
    def __init__(self):
        self.calls = []

    def __call__(self, command, *, cwd=None):
        self.calls.append((command, cwd))
        return {"command": command, "cwd": cwd}


def _invalid_raw_module_input(kind, events):
    if kind == "integer":
        return 7
    if kind == "boolean":
        return False
    if kind == "iterable":
        return [0x41]
    if kind == "custom-iterable":
        class IterableOnly:
            def __iter__(self):
                events.append("__iter__")
                return iter((0x41,))

        return IterableOnly()
    if kind == "iterator":
        return iter((0x41,))
    if kind == "memoryview":
        return memoryview(b"A")
    if kind == "bytes-only":
        class BytesOnly:
            def __bytes__(self):
                events.append("__bytes__")
                return b"A"

        return BytesOnly()
    if kind == "class-spoof":
        class ClassSpoof:
            @property
            def __class__(self):
                events.append("__class__")
                return bytes

        return ClassSpoof()
    if kind == "class-raises":
        class ClassRaises:
            @property
            def __class__(self):
                events.append("__class__")
                raise AssertionError("the wrapper inspected a spoofed __class__")

        return ClassRaises()
    raise AssertionError(f"unknown invalid input kind: {kind}")


def _crc16_ccitt_false(data):
    crc = 0xFFFF
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            if crc & 0x8000:
                crc = ((crc << 1) ^ 0x1021) & 0xFFFF
            else:
                crc = (crc << 1) & 0xFFFF
    return crc


def _cobs_frame(data):
    encoded = bytearray([0])
    code_index = 0
    code = 1
    for byte in data:
        if byte == 0:
            encoded[code_index] = code
            code_index = len(encoded)
            encoded.append(0)
            code = 1
        else:
            encoded.append(byte)
            code += 1
            if code == 0xFF:
                encoded[code_index] = code
                code_index = len(encoded)
                encoded.append(0)
                code = 1
    encoded[code_index] = code
    return bytes(encoded) + b"\x00"


def _run_report_with_impossible_return_count():
    # RunReport fields followed by count=8 and only seven one-byte Unit values.
    payload = struct.pack("<HB I I B B", 7, 0, 1, 2, 0, 0) + b"\x08" + b"\x00" * 7
    header = bytes((1, 1, 9)) + struct.pack("<H", 11) + bytes((len(payload),))
    raw = header + payload
    raw += struct.pack("<H", _crc16_ccitt_false(raw))
    return _cobs_frame(raw)


def _uleb128(value):
    encoded = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        encoded.append(byte | (0x80 if value else 0))
        if not value:
            return bytes(encoded)


def _wire_frame(message_type, payload, *, request_id=1, corrupt_crc=False):
    raw = (
        bytes((1, 1, message_type))
        + struct.pack("<H", request_id)
        + _uleb128(len(payload))
        + payload
    )
    crc = _crc16_ccitt_false(raw) ^ (1 if corrupt_crc else 0)
    return _cobs_frame(raw + struct.pack("<H", crc))


def _hello_ack_wire(max_frame_payload, *, host_nonce=0xB0A2D001):
    payload = (
        b"\x01\x01b\x01v"
        + struct.pack("<IIH", host_nonce, 0x12345678, max_frame_payload)
    )
    return _wire_frame(0x02, payload)


class _ResponseTransport:
    def __init__(self, *responses):
        self.responses = list(responses)
        self.frames = []
        self.timeouts = []

    def transact(self, frame, *, timeout_ms):
        self.frames.append(frame)
        self.timeouts.append(timeout_ms)
        if not self.responses:
            return None
        return self.responses.pop(0)


class _ScriptSocket:
    def __init__(self, response):
        self.response = bytearray(response)
        self.timeouts = []
        self.send_timeouts = []
        self.recv_count = 0
        self.sent = []
        self.closed = False
        self.current_timeout = None
        self.close_error = None
        self.send_error = None

    def settimeout(self, timeout):
        self.current_timeout = timeout
        self.timeouts.append(timeout)

    def setsockopt(self, *args):
        pass

    def sendall(self, data):
        self.send_timeouts.append(self.current_timeout)
        self.sent.append(bytes(data))
        if self.send_error is not None:
            raise self.send_error

    def recv(self, size):
        self.recv_count += 1
        if not self.response:
            return b""
        data = bytes(self.response[:size])
        del self.response[:size]
        return data

    def close(self):
        self.closed = True
        if self.close_error is not None:
            raise self.close_error


class _SocketStream:
    def __init__(self, stream):
        self.stream = stream
        self.read_count = 0

    def fileno(self):
        return self.stream.fileno()

    def write(self, data):
        return self.stream.send(data)

    def flush(self):
        pass

    def read(self, size):
        self.read_count += 1
        return self.stream.recv(size)

    def close(self):
        self.stream.close()


class _UnsupportedStream:
    def __init__(self):
        self.closed = False

    def write(self, data):
        return len(data)

    def flush(self):
        pass

    def fileno(self):
        raise OSError("no bounded-read descriptor")

    def close(self):
        self.closed = True


class _WriteFailureStream(_UnsupportedStream):
    def write(self, data):
        raise OSError("injected write failure")


def _scripted_bluetooth_transport(stream, *, limit=16, timeout_ms=100):
    transport = BluetoothTransport(
        "rfcomm://test",
        timeout_ms=timeout_ms,
        backend={"status": "ready", "stream_path": "/unused", "native_transport": False},
        max_frame_payload=limit,
    )
    transport._stream = _SocketStream(stream)
    return transport


def _socketpair_bluetooth_reply(reply, *, delay=0, trickle=False):
    local, peer = socket.socketpair()

    def serve():
        peer.settimeout(1)
        request = bytearray()
        while not request.endswith(b"\x00"):
            chunk = peer.recv(1)
            if not chunk:
                return
            request.extend(chunk)
        if reply is None:
            time.sleep(delay)
        elif trickle:
            for byte in reply:
                time.sleep(delay)
                try:
                    peer.sendall(bytes((byte,)))
                except OSError:
                    return
        else:
            peer.sendall(reply)
            if delay:
                time.sleep(delay)

    thread = threading.Thread(target=serve, daemon=True)
    thread.start()
    return local, peer, thread


def test_frame_payload_limit_validation_and_hello_preflight():
    assert board_vm_native_module._wire_frame_limit(4096) == 4126
    assert board_vm_native_module._wire_frame_limit(65535) == 65807
    assert Session(max_frame_payload=1).local_max_frame_payload == 1
    assert Session().local_max_frame_payload == 4096
    assert Session(max_frame_payload=65535).local_max_frame_payload == 65535
    for invalid in (0, True, 65536, 1.5, "8"):
        with pytest.raises(FrameLimitConfigurationError):
            Session(max_frame_payload=invalid)

    transport = _ResponseTransport()
    session = Session(transport=transport, max_frame_payload=1)
    with pytest.raises(FrameTooLargeError, match="outgoing Board VM payload"):
        session.hello()
    assert transport.frames == []


def test_frame_limit_normalizes_integer_subclasses_without_caller_hooks():
    class Cap(int):
        def __int__(self):
            return 65_536

        def __lt__(self, other):
            raise AssertionError("comparison override must not run")

        def __gt__(self, other):
            raise AssertionError("comparison override must not run")

    assert Session(max_frame_payload=Cap(7)).local_max_frame_payload == 7
    with pytest.raises(FrameLimitConfigurationError):
        Session(max_frame_payload=Cap(65_536))

    events = []

    class SpoofedClass:
        @property
        def __class__(self):
            events.append("__class__")
            return int

        def __lt__(self, other):
            events.append("__lt__")
            return False

        def __gt__(self, other):
            events.append("__gt__")
            return False

    with pytest.raises(FrameLimitConfigurationError):
        Session(max_frame_payload=SpoofedClass())
    assert events == []


def test_tcp_transport_accepts_delimiter_at_wire_cap_and_latches_overflow(monkeypatch):
    transport = TcpTransport("tcp://127.0.0.1:1", max_frame_payload=1)
    cap = transport.max_wire_bytes
    accepted = _ScriptSocket(b"A" * (cap - 1) + b"\x00")
    monkeypatch.setattr(socket, "create_connection", lambda *args, **kwargs: accepted)
    assert transport.transact(b"Q\x00").endswith(b"\x00")
    assert accepted.recv_count == cap

    overflow = _ScriptSocket(b"A" * cap + b"\x00")
    transport = TcpTransport("tcp://127.0.0.1:1", max_frame_payload=1)
    monkeypatch.setattr(socket, "create_connection", lambda *args, **kwargs: overflow)
    with pytest.raises(FrameTooLargeError):
        transport.transact(b"Q\x00")
    assert overflow.recv_count == cap
    assert overflow.closed
    with pytest.raises(OSError, match="closed after a failed exchange"):
        transport.transact(b"Q\x00")


@pytest.mark.parametrize("transport_kind", ["tcp", "rfcomm"])
def test_stream_transport_accepts_delimiter_at_exact_wire_cap(transport_kind):
    limit = 1
    cap = board_vm_native_module._wire_frame_limit(limit)
    local, peer, thread = _socketpair_bluetooth_reply(b"A" * (cap - 1) + b"\x00")
    if transport_kind == "tcp":
        transport = TcpTransport("tcp://127.0.0.1:1", timeout_ms=100, max_frame_payload=limit)
        transport._socket = local
    else:
        transport = _scripted_bluetooth_transport(local, limit=limit, timeout_ms=100)
    try:
        assert transport.transact(b"Q\x00").endswith(b"\x00")
    finally:
        transport.close()
        peer.close()
        thread.join(timeout=0.5)


def test_tcp_transport_restores_write_timeout_before_next_send(monkeypatch):
    stream = _ScriptSocket(b"A\x00B\x00")
    transport = TcpTransport("tcp://127.0.0.1:1", timeout_ms=100)
    transport._socket = stream
    clock = iter((0.0, 0.0, 0.09, 0.09, 0.095, 0.1, 0.1, 0.15, 0.15, 0.16))
    monkeypatch.setattr(board_vm_native_module.time, "monotonic", lambda: next(clock))
    assert transport.transact(b"Q\x00") == b"A\x00"
    assert transport.transact(b"R\x00") == b"B\x00"
    assert stream.send_timeouts == [0.1, 0.1]


def test_tcp_close_failure_does_not_replace_original_eof():
    stream = _ScriptSocket(b"")
    stream.close_error = RuntimeError("secondary close error")
    transport = TcpTransport("tcp://127.0.0.1:1")
    transport._socket = stream
    with pytest.raises(OSError, match="closed") as raised:
        transport.transact(b"Q\x00")
    assert not isinstance(raised.value, RuntimeError)
    assert transport._closed_after_failure


def test_tcp_write_and_connect_failures_close_and_latch(monkeypatch):
    stream = _ScriptSocket(b"")
    stream.send_error = OSError("injected send failure")
    transport = TcpTransport("tcp://127.0.0.1:1")
    monkeypatch.setattr(socket, "create_connection", lambda *args, **kwargs: stream)
    with pytest.raises(OSError, match="injected send failure"):
        transport.transact(b"Q\x00")
    assert stream.closed
    assert transport._closed_after_failure

    transport = TcpTransport("tcp://127.0.0.1:1")
    monkeypatch.setattr(
        socket,
        "create_connection",
        lambda *args, **kwargs: (_ for _ in ()).throw(ConnectionRefusedError("no listener")),
    )
    with pytest.raises(OSError, match="failed to open Board VM TCP endpoint"):
        transport.transact(b"Q\x00")
    assert transport._closed_after_failure


@pytest.mark.parametrize("transport_kind", ["tcp", "rfcomm"])
def test_stream_transport_deadline_expires_before_first_read(monkeypatch, transport_kind):
    if transport_kind == "tcp":
        stream = _ScriptSocket(b"R\x00")
        transport = TcpTransport("tcp://127.0.0.1:1", timeout_ms=1)
        transport._socket = stream
    else:
        local, peer = socket.socketpair()
        peer.sendall(b"R\x00")
        transport = _scripted_bluetooth_transport(local, timeout_ms=1)
        stream = transport._stream
    clock = iter((0.0, 0.01))
    monkeypatch.setattr(board_vm_native_module.time, "monotonic", lambda: next(clock))
    with pytest.raises(TimeoutError, match="timed out waiting"):
        transport.transact(b"Q\x00")
    if transport_kind == "tcp":
        assert stream.recv_count == 0
        assert stream.closed
    else:
        assert stream.read_count == 0
        peer.close()
        transport.close()


@pytest.mark.parametrize("transport_kind", ["tcp", "rfcomm"])
@pytest.mark.parametrize(("read_completed_at", "late"), [(0.05, False), (0.2, True)])
def test_stream_transport_checks_deadline_after_terminal_delimiter(
    monkeypatch,
    transport_kind,
    read_completed_at,
    late,
):
    clock = iter((0.0, 0.0, read_completed_at))
    monkeypatch.setattr(board_vm_native_module.time, "monotonic", lambda: next(clock))
    if transport_kind == "tcp":
        transport = TcpTransport("tcp://127.0.0.1:1", timeout_ms=100)
        transport._socket = _ScriptSocket(b"\x00")
    else:
        local, peer = socket.socketpair()
        peer.sendall(b"\x00")
        transport = _scripted_bluetooth_transport(local, timeout_ms=100)
    try:
        if late:
            with pytest.raises(TimeoutError):
                transport.transact(b"Q\x00")
            assert transport._closed_after_failure
        else:
            assert transport.transact(b"Q\x00") == b"\x00"
    finally:
        transport.close()
        if transport_kind == "rfcomm":
            peer.close()


def test_rfcomm_unsupported_wait_and_write_errors_fail_closed(monkeypatch):
    local, peer = socket.socketpair()
    peer.sendall(b"R\x00")
    transport = _scripted_bluetooth_transport(local)
    monkeypatch.setattr(board_vm_native_module.select, "select", lambda *a, **k: (_ for _ in ()).throw(ValueError("unsupported fd")))
    try:
        with pytest.raises(UnsupportedTimeoutError, match="cannot wait with a deadline"):
            transport.transact(b"Q\x00")
        assert transport._closed_after_failure
    finally:
        transport.close()
        peer.close()

    transport = _scripted_bluetooth_transport(None)
    stream = _WriteFailureStream()
    transport._stream = stream
    with pytest.raises(OSError, match="injected write failure"):
        transport.transact(b"Q\x00")
    assert stream.closed
    assert transport._closed_after_failure


@pytest.mark.parametrize("malformed", [b"\x01\x00", _wire_frame(0x02, b"\x01", corrupt_crc=True)])
def test_session_latches_tcp_after_malformed_response_but_raw_api_returns_it(malformed, monkeypatch):
    raw_transport = TcpTransport("tcp://127.0.0.1:1")
    raw_stream = _ScriptSocket(malformed)
    monkeypatch.setattr(socket, "create_connection", lambda *args, **kwargs: raw_stream)
    assert raw_transport.transact(b"Q\x00") == malformed

    session_transport = TcpTransport("tcp://127.0.0.1:1")
    session_stream = _ScriptSocket(malformed)
    monkeypatch.setattr(socket, "create_connection", lambda *args, **kwargs: session_stream)
    session = Session(transport=session_transport)
    with pytest.raises((RuntimeError, ValueError)):
        session.hello()
    assert session_stream.closed
    assert session_transport._closed_after_failure


@pytest.mark.parametrize("malformed", [b"\x01\x00", _wire_frame(0x02, b"\x01", corrupt_crc=True)])
def test_session_latches_rfcomm_after_malformed_response_but_raw_api_returns_it(malformed):
    local, peer, thread = _socketpair_bluetooth_reply(malformed)
    raw_transport = _scripted_bluetooth_transport(local)
    try:
        assert raw_transport.transact(b"Q\x00") == malformed
    finally:
        raw_transport.close()
        peer.close()
        thread.join(timeout=0.5)
        assert not thread.is_alive()

    local, peer, thread = _socketpair_bluetooth_reply(malformed)
    session_transport = _scripted_bluetooth_transport(local)
    session = Session(transport=session_transport)
    try:
        with pytest.raises((RuntimeError, ValueError)):
            session.hello()
        assert session_transport._closed_after_failure
    finally:
        session_transport.close()
        peer.close()
        thread.join(timeout=0.5)
        assert not thread.is_alive()


@pytest.mark.parametrize(
    "malformed",
    [
        b"garbage",
        b"\x00\x00",
        b"\x02\x00",
        _cobs_frame(bytes((1, 1, 4, 1, 0)) + b"\x80\x00\x00"),
        _cobs_frame(bytes((1, 1, 4, 1, 0)) + b"\x80\x80\x80\x80\x10\x00\x00"),
        _cobs_frame(bytes((1, 1, 4, 1, 0)) + b"\x80\x80\x80\x80\x80\x00\x00"),
    ],
)
def test_session_structural_decode_still_rejects_malformed_wire_envelopes(malformed):
    session = Session(transport=_ResponseTransport(malformed), max_frame_payload=64)
    with pytest.raises((RuntimeError, ValueError)):
        session.capabilities()


def test_session_rejects_oversized_wire_from_custom_transport_before_decode():
    wire_cap = board_vm_native_module._wire_frame_limit(16)
    response = b"A" * (wire_cap + 1)
    transport = _ResponseTransport(response)
    session = Session(transport=transport, max_frame_payload=16)
    with pytest.raises(FrameTooLargeError, match="wire-frame limit"):
        session.capabilities()
    assert len(response) == wire_cap + 1


@pytest.mark.parametrize("payload_size", [17, 40])
def test_session_uses_actual_bytes_storage_for_custom_transport_limits(payload_size):
    class ForgedWire(bytes):
        def __len__(self):
            return 1

        def __getitem__(self, key):
            return 1

    response = ForgedWire(_wire_frame(0x7F, b"x" * payload_size))
    actual_wire_length = bytes.__len__(response)
    wire_limit = board_vm_native_module._wire_frame_limit(16)
    if payload_size == 17:
        assert actual_wire_length <= wire_limit
    else:
        assert actual_wire_length > wire_limit
    session = Session(transport=_ResponseTransport(response), max_frame_payload=16)
    with pytest.raises(FrameTooLargeError):
        session.capabilities()


def test_session_rejects_nonbytes_custom_response_without_calling_length_hooks():
    events = []

    class ForgedWire:
        def __len__(self):
            events.append("__len__")
            raise AssertionError("untrusted response length hook must not run")

    session = Session(transport=_ResponseTransport(ForgedWire()), max_frame_payload=16)
    with pytest.raises(TypeError, match="responses must be bytes"):
        session.capabilities()
    assert events == []


def test_session_rejects_transport_without_exchange_method():
    session = Session(transport=object())
    with pytest.raises(TypeError, match="transport must expose"):
        session.capabilities()


def test_session_does_not_classify_custom_transport_by_spoofed_class():
    events = []

    class SpoofedBluetooth:
        @property
        def __class__(self):
            events.append("__class__")
            return BluetoothTransport

        def transact(self, frame, *, timeout_ms):
            return _wire_frame(0x7F, b"x" * 17)

    session = Session(transport=SpoofedBluetooth(), max_frame_payload=16)
    with pytest.raises(FrameTooLargeError, match="payload exceeds 16"):
        session.capabilities()
    assert events == []


def test_native_bluetooth_keeps_its_existing_hello_ack_policy(monkeypatch):
    transport = BluetoothTransport(
        "ble://native",
        backend={"status": "ready", "native_transport": True},
    )
    session = Session(transport=transport, max_frame_payload=64)
    monkeypatch.setattr(
        board_vm_native_module,
        "bluetooth_transact",
        lambda endpoint, frame: _hello_ack_wire(0),
    )
    session.hello()
    assert session.effective_payload_limit == 64


def test_session_clamps_post_hello_outgoing_payload_before_transport_io():
    transport = _ResponseTransport(_hello_ack_wire(1))
    session = Session(transport=transport, max_frame_payload=64)
    session.hello()
    calls_after_hello = len(transport.frames)
    with pytest.raises(FrameTooLargeError, match="outgoing Board VM payload"):
        session.upload_raw_module(code=b"x" * 32, max_stack=1)
    assert len(transport.frames) == calls_after_hello


@pytest.mark.parametrize("transport_kind", ["tcp", "rfcomm"])
def test_stream_transports_enforce_one_deadline_during_continuous_progress(transport_kind):
    local, peer, thread = _socketpair_bluetooth_reply(
        b"A" * 30 + b"\x00", delay=0.01, trickle=True
    )
    if transport_kind == "tcp":
        transport = TcpTransport("tcp://127.0.0.1:1", timeout_ms=80, max_frame_payload=128)
        transport._socket = local
    else:
        transport = _scripted_bluetooth_transport(local, limit=128, timeout_ms=80)
    started = time.monotonic()
    try:
        with pytest.raises(TimeoutError):
            transport.transact(b"Q\x00")
        elapsed = time.monotonic() - started
        assert 0.05 <= elapsed < 0.5
        assert transport._closed_after_failure
    finally:
        transport.close()
        peer.close()
        thread.join(timeout=0.5)
        assert not thread.is_alive()


@pytest.mark.parametrize("transport_kind", ["tcp", "rfcomm"])
def test_stream_transport_returns_a_valid_maximum_payload_frame(transport_kind):
    limit = 16
    frame = _wire_frame(0x7F, b"x" * limit)
    assert len(frame) <= board_vm_native_module._wire_frame_limit(limit)
    local, peer, thread = _socketpair_bluetooth_reply(frame)
    if transport_kind == "tcp":
        transport = TcpTransport("tcp://127.0.0.1:1", timeout_ms=100, max_frame_payload=limit)
        transport._socket = local
    else:
        transport = _scripted_bluetooth_transport(local, limit=limit, timeout_ms=100)
    try:
        assert transport.transact(b"Q\x00") == frame
    finally:
        transport.close()
        peer.close()
        thread.join(timeout=0.5)


@pytest.mark.parametrize("transport_kind", ["tcp", "rfcomm"])
def test_stream_transports_enforce_wire_cap(transport_kind):
    limit = 1
    cap = board_vm_native_module._wire_frame_limit(limit)
    local, peer, thread = _socketpair_bluetooth_reply(b"A" * cap + b"\x00")
    if transport_kind == "tcp":
        transport = TcpTransport("tcp://127.0.0.1:1", timeout_ms=100, max_frame_payload=limit)
        transport._socket = local
    else:
        transport = _scripted_bluetooth_transport(local, limit=limit, timeout_ms=100)
    try:
        with pytest.raises(FrameTooLargeError):
            transport.transact(b"Q\x00")
        assert transport._closed_after_failure
    finally:
        transport.close()
        peer.close()
        thread.join(timeout=0.5)


@pytest.mark.parametrize("transport_kind", ["tcp", "rfcomm"])
@pytest.mark.parametrize("reply", [None, b"A"])
def test_stream_transports_timeout_silent_and_partial_peers(transport_kind, reply):
    local, peer, thread = _socketpair_bluetooth_reply(reply, delay=0.15)
    if transport_kind == "tcp":
        transport = TcpTransport("tcp://127.0.0.1:1", timeout_ms=50)
        transport._socket = local
    else:
        transport = _scripted_bluetooth_transport(local, timeout_ms=50)
    started = time.monotonic()
    try:
        with pytest.raises(TimeoutError):
            transport.transact(b"Q\x00")
        assert time.monotonic() - started < 0.4
        assert transport._closed_after_failure
    finally:
        transport.close()
        peer.close()
        thread.join(timeout=0.5)
        assert not thread.is_alive()


def test_rfcomm_retries_readiness_race_and_rejects_unbounded_stream():
    local, peer = socket.socketpair()
    peer.sendall(b"R\x00")
    transport = _scripted_bluetooth_transport(local, timeout_ms=100)
    stream = transport._stream
    original_read = stream.read
    attempts = 0

    def read_after_readiness_race(size):
        nonlocal attempts
        attempts += 1
        if attempts == 1:
            raise BlockingIOError("peer data was consumed by another reader")
        return original_read(size)

    stream.read = read_after_readiness_race
    try:
        assert transport.transact(b"Q\x00") == b"R\x00"
        assert attempts >= 3
    finally:
        transport.close()
        peer.close()

    unsupported = _scripted_bluetooth_transport(None, timeout_ms=100)
    fake = _UnsupportedStream()
    unsupported._stream = fake
    with pytest.raises(UnsupportedTimeoutError, match="cannot provide bounded reads"):
        unsupported.transact(b"Q\x00")
    assert fake.closed
    assert unsupported._closed_after_failure


def test_rfcomm_retries_none_read_and_fails_closed_when_nonblocking_unavailable(monkeypatch):
    local, peer = socket.socketpair()
    peer.sendall(b"R\x00")
    transport = _scripted_bluetooth_transport(local)
    stream = transport._stream
    original_read = stream.read
    attempts = 0

    def read_none_then_data(size):
        nonlocal attempts
        attempts += 1
        if attempts == 1:
            return None
        return original_read(size)

    stream.read = read_none_then_data
    try:
        assert transport.transact(b"Q\x00") == b"R\x00"
    finally:
        transport.close()
        peer.close()

    local, peer = socket.socketpair()
    peer.sendall(b"R\x00")
    transport = _scripted_bluetooth_transport(local)
    monkeypatch.setattr(
        board_vm_native_module.os,
        "set_blocking",
        lambda *args: (_ for _ in ()).throw(OSError("nonblocking unavailable")),
    )
    try:
        with pytest.raises(UnsupportedTimeoutError, match="cannot use nonblocking reads"):
            transport.transact(b"Q\x00")
        assert transport._closed_after_failure
    finally:
        transport.close()
        peer.close()


@pytest.mark.parametrize(("local", "advertised", "expected"), [(64, 16, 16), (64, 64, 64), (32, 64, 32)])
def test_hello_ack_clamps_the_session_payload_limit(local, advertised, expected):
    session = Session(
        transport=_ResponseTransport(_hello_ack_wire(advertised)),
        max_frame_payload=local,
    )
    session.hello()
    assert session.effective_payload_limit == expected


def test_hello_ack_rejects_zero_advertised_payload_limit():
    session = Session(transport=_ResponseTransport(_hello_ack_wire(0)), max_frame_payload=64)
    with pytest.raises(RuntimeError, match="must be nonzero"):
        session.hello()


def test_session_checks_semantic_payload_length_before_response_decode():
    response = _wire_frame(0x04, b"x" * 17)
    assert len(response) <= board_vm_native_module._wire_frame_limit(16)
    session = Session(transport=_ResponseTransport(response), max_frame_payload=16)
    with pytest.raises(FrameTooLargeError, match="payload exceeds 16"):
        session.capabilities()


def test_native_session_builds_protocol_bytes_in_rust():
    session = Session()

    hello = session.hello(host_nonce=0x1234_ABCD)
    assert isinstance(hello.frame, bytes)
    assert len(hello.frame) > 0
    assert session.next_request_id == 2

    caps = session.capabilities()
    assert isinstance(caps.frame, bytes)
    assert len(caps.frame) > 0
    assert session.next_request_id == 3

    module = session.blink_module(pin=13, high_ms=250, low_ms=250, max_stack=4)
    assert isinstance(module, bytes)
    assert len(module) > 0

    gpio_module = session.gpio_read_module(pin=13, mode="pullup", max_stack=2)
    assert isinstance(gpio_module, bytes)
    assert len(gpio_module) > 0

    gpio_write_module = session.gpio_write_module(pin=13, value=True, max_stack=3)
    assert isinstance(gpio_write_module, bytes)
    assert len(gpio_write_module) > 0

    gpio_open_module = session.gpio_open_module(pin=13, mode="output", max_stack=2)
    assert isinstance(gpio_open_module, bytes)
    assert len(gpio_open_module) > 0

    gpio_handle_read_module = session.gpio_handle_read_module(max_stack=2)
    assert isinstance(gpio_handle_read_module, bytes)
    assert len(gpio_handle_read_module) > 0

    gpio_handle_write_module = session.gpio_handle_write_module(value=True, max_stack=3)
    assert isinstance(gpio_handle_write_module, bytes)
    assert len(gpio_handle_write_module) > 0

    gpio_handle_close_module = session.gpio_handle_close_module(max_stack=1)
    assert isinstance(gpio_handle_close_module, bytes)
    assert len(gpio_handle_close_module) > 0

    time_module = session.time_now_module(max_stack=1)
    assert isinstance(time_module, bytes)
    assert len(time_module) > 0

    sleep_module = session.time_sleep_ms_module(250, max_stack=1)
    assert isinstance(sleep_module, bytes)
    assert len(sleep_module) > 0

    raw_module = session.raw_module(code=b"\x00", max_stack=1, const_pool=b"\xAA\x55")
    assert raw_module.startswith(b"BVM1")
    assert raw_module.endswith(b"\xAA\x55")

    stop = session.stop()
    assert isinstance(stop.frame, bytes)
    assert len(stop.frame) > 0
    assert session.next_request_id == 4


@pytest.mark.parametrize("method_name", ["raw_module", "module", "upload_raw_module"])
@pytest.mark.parametrize("argument_name", ["code", "const_pool"])
@pytest.mark.parametrize(
    "input_kind",
    [
        "integer",
        "boolean",
        "iterable",
        "custom-iterable",
        "iterator",
        "memoryview",
        "bytes-only",
        "class-spoof",
        "class-raises",
    ],
)
def test_raw_module_public_methods_reject_non_bytes_without_side_effects(
    monkeypatch,
    method_name,
    argument_name,
    input_kind,
):
    events = []
    snapshot_calls = []
    builder_calls = []
    original_snapshot = board_vm_native_module._snapshot_raw_module_bytes

    def snapshot_spy(value):
        snapshot_calls.append(value)
        return original_snapshot(value)

    def forbidden_builder(*args, **kwargs):
        builder_calls.append((args, kwargs))
        raise AssertionError("invalid raw module input reached a native builder")

    monkeypatch.setattr(board_vm_native_module, "_snapshot_raw_module_bytes", snapshot_spy)
    for builder_name in (
        "raw_module",
        "program_begin_wire",
        "program_chunk_wire",
        "program_end_wire",
    ):
        monkeypatch.setattr(board_vm_native_module._native, builder_name, forbidden_builder)

    transport = FakeWriteTransport()
    session = Session(transport=transport)
    bad_value = _invalid_raw_module_input(input_kind, events)
    values = {"code": b"\x00", "const_pool": b""}
    values[argument_name] = bad_value

    with pytest.raises(TypeError) as error:
        getattr(session, method_name)(max_stack=1, **values)

    assert str(error.value) == f"{argument_name} must be bytes or bytearray"
    assert events == []
    if input_kind == "iterator":
        assert next(bad_value) == 0x41
    assert snapshot_calls == []
    assert builder_calls == []
    assert transport.frames == []


def test_raw_module_validates_both_inputs_before_snapshotting(monkeypatch):
    snapshot_calls = []
    native_calls = []
    original_snapshot = board_vm_native_module._snapshot_raw_module_bytes

    def snapshot_spy(value):
        snapshot_calls.append(value)
        return original_snapshot(value)

    def forbidden_builder(*args):
        native_calls.append(args)
        raise AssertionError("native builder must not run when const_pool is invalid")

    monkeypatch.setattr(board_vm_native_module, "_snapshot_raw_module_bytes", snapshot_spy)
    monkeypatch.setattr(board_vm_native_module._native, "raw_module", forbidden_builder)
    with pytest.raises(TypeError) as error:
        Session().raw_module(code=bytearray(b"code"), max_stack=1, const_pool=3)

    assert str(error.value) == "const_pool must be bytes or bytearray"
    assert snapshot_calls == []
    assert native_calls == []


def test_raw_module_reports_code_error_first_when_both_inputs_are_invalid():
    with pytest.raises(TypeError) as error:
        Session().raw_module(code=1, max_stack=1, const_pool=memoryview(b"x"))

    assert str(error.value) == "code must be bytes or bytearray"


def test_raw_module_snapshots_hostile_bytes_subclasses_before_native_call(monkeypatch):
    events = []
    snapshots = []
    native_args = []
    original_snapshot = board_vm_native_module._snapshot_raw_module_bytes

    class HostileBytes(bytes):
        def __new__(cls, data):
            return super().__new__(cls, data)

        @property
        def __class__(self):
            events.append("bytes.__class__")
            return bytearray

        def __bytes__(self):
            events.append("bytes.__bytes__")
            raise AssertionError("subclass conversion hook must not run")

        def __getitem__(self, key):
            events.append("bytes.__getitem__")
            raise AssertionError("subclass index hook must not run")

        def __iter__(self):
            events.append("bytes.__iter__")
            raise AssertionError("subclass iterator hook must not run")

    class HostileBytearray(bytearray):
        @property
        def __class__(self):
            events.append("bytearray.__class__")
            return bytes

        def __bytes__(self):
            events.append("bytearray.__bytes__")
            raise AssertionError("subclass conversion hook must not run")

        def __getitem__(self, key):
            events.append("bytearray.__getitem__")
            raise AssertionError("subclass index hook must not run")

        def __iter__(self):
            events.append("bytearray.__iter__")
            raise AssertionError("subclass iterator hook must not run")

    def snapshot_spy(value):
        result = original_snapshot(value)
        snapshots.append(result)
        events.append("snapshot")
        return result

    def native_builder(flags, max_stack, code, const_pool):
        native_args.append((flags, max_stack, code, const_pool))
        events.append("native")
        return b"module"

    monkeypatch.setattr(board_vm_native_module, "_snapshot_raw_module_bytes", snapshot_spy)
    monkeypatch.setattr(board_vm_native_module._native, "raw_module", native_builder)
    caller_code = HostileBytearray(b"\x10\x20")
    caller_const_pool = HostileBytes(b"\xAA\x55")

    result = Session().module(
        code=caller_code,
        max_stack=2,
        const_pool=caller_const_pool,
    )

    assert result == b"module"
    assert snapshots == [b"\x10\x20", b"\xAA\x55"]
    assert native_args == [(0, 2, b"\x10\x20", b"\xAA\x55")]
    assert events == ["snapshot", "snapshot", "native"]
    caller_code[0] = 0x99
    assert native_args[0][2] == b"\x10\x20"


def test_known_targets_are_exposed_from_rust_registry():
    targets = known_targets()
    uno_r4_wifi = find_target("arduino-uno-r4-wifi")
    esp32 = find_target("esp32-devkit-v1")
    pico = find_target("raspberry-pi-pico")
    pico_w = find_target("raspberry-pi-pico-w")

    assert all(isinstance(target, BoardTarget) for target in targets)
    assert uno_r4_wifi is not None
    assert "transport.wifi" in uno_r4_wifi.capabilities
    assert "transport.bluetooth_le" in uno_r4_wifi.capabilities
    assert "pwm.write" in uno_r4_wifi.capabilities
    assert "spi.open" in uno_r4_wifi.capabilities
    assert "spi.transfer" in uno_r4_wifi.capabilities
    assert "uart.open" in uno_r4_wifi.capabilities
    assert "uart.write" in uno_r4_wifi.capabilities
    assert "uart.read" in uno_r4_wifi.capabilities
    assert "storage.write" in uno_r4_wifi.capabilities
    assert "storage.read" in uno_r4_wifi.capabilities
    assert "storage.size" in uno_r4_wifi.capabilities
    assert "network.ipv4" in uno_r4_wifi.capabilities
    assert "network.tcp" in uno_r4_wifi.capabilities
    assert "network.tcp.connected" in uno_r4_wifi.capabilities
    assert "network.tcp.available" in uno_r4_wifi.capabilities
    assert "network.udp" in uno_r4_wifi.capabilities
    assert "network.udp.write_bytes" in uno_r4_wifi.capabilities
    assert "network.udp.read_bytes" in uno_r4_wifi.capabilities
    assert "network.udp.available" in uno_r4_wifi.capabilities
    assert "network.dns" in uno_r4_wifi.capabilities
    assert "network.dns.resolve" in uno_r4_wifi.capabilities
    assert "network.dns.set_server" in uno_r4_wifi.capabilities
    assert "network.dns.query" in uno_r4_wifi.capabilities
    assert "network.dns.response_ipv4" in uno_r4_wifi.capabilities
    assert "network.dns.exchange_udp" in uno_r4_wifi.capabilities
    assert "network.dns.exchange_udp_retry" in uno_r4_wifi.capabilities
    assert "network.dns.exchange_udp_fallback" in uno_r4_wifi.capabilities
    assert "network.wifi.associate" in uno_r4_wifi.capabilities
    assert "network.wifi.disconnect" in uno_r4_wifi.capabilities
    assert "network.wifi.status" in uno_r4_wifi.capabilities
    assert uno_r4_wifi.wireless_transports == ["wifi", "bluetooth_le"]
    assert uno_r4_wifi.network_interfaces == [
        {
            "interface": 0,
            "name": "WiFiS3",
            "transport": "wifi",
            "chip": "ESP32-S3 coprocessor",
            "protocols": ["ipv4", "tcp", "udp", "dns"],
            "max_sockets": 4,
            "notes": "Onboard WiFiS3 network interface; Board VM commands use the shared COBS/CRC wire protocol over TCP endpoints.",
        }
    ]
    assert uno_r4_wifi.network_protocols == ["ipv4", "tcp", "udp", "dns"]
    assert uno_r4_wifi.supports_tcp_network is True
    assert uno_r4_wifi.supports_udp_network is True
    assert uno_r4_wifi.supports_wifi is True
    assert uno_r4_wifi.supports_bluetooth is True
    assert uno_r4_wifi.supports_ota_update is True
    assert uno_r4_wifi.command_transports == ["serial", "wifi", "bluetooth_le"]
    assert uno_r4_wifi.ota_transports == ["wifi"]
    assert uno_r4_wifi.supports_command_transport("serial") is True
    assert uno_r4_wifi.led_matrix == {"rows": 8, "columns": 12}
    assert uno_r4_wifi.i2c_buses[0]["name"] == "Wire"
    assert uno_r4_wifi.i2c_buses[1]["name"] == "Wire1"
    assert uno_r4_wifi.spi_buses == [
        {
            "bus": 0,
            "name": "SPI",
            "copi_pin": 11,
            "cipo_pin": 12,
            "sck_pin": 13,
            "default_cs_pin": 10,
            "notes": "Header SPI bus on D11/COPI, D12/CIPO, and D13/SCK with D10 as the conventional chip select",
        }
    ]
    assert uno_r4_wifi.uart_buses == [
        {
            "bus": 0,
            "name": "Serial1",
            "tx_pin": 22,
            "rx_pin": 23,
            "arduino_uart": 1,
            "internal": False,
            "notes": "UNO R4 WiFi UART on D22/TX and D23/RX",
        },
        {
            "bus": 1,
            "name": "Serial2",
            "tx_pin": 1,
            "rx_pin": 0,
            "arduino_uart": 2,
            "internal": False,
            "notes": "Header UART on D1/TX0 and D0/RX0",
        },
        {
            "bus": 2,
            "name": "Serial3",
            "tx_pin": 24,
            "rx_pin": 25,
            "arduino_uart": 3,
            "internal": True,
            "notes": "UNO R4 WiFi module UART on D24/TX WIFI and D25/RX WIFI",
        },
    ]
    assert uno_r4_wifi.digital_pin_count == len(uno_r4_wifi.digital_pins)
    d3 = uno_r4_wifi.digital_pin(3)
    assert d3 is not None
    assert d3["label"] == "D3"
    assert d3["supports_input"] is True
    assert d3["supports_output"] is True
    assert d3["supports_pullup"] is True
    assert d3["supports_pulldown"] is False
    assert d3["supports_pwm"] is True
    assert d3["supports_interrupt"] is True
    assert d3["supports_adc"] is False
    assert esp32 is not None
    assert esp32.family == "esp32"
    assert esp32.runtime_id == "board-vm-esp32"
    assert esp32.onboard_led_pin == 2
    assert esp32.led_matrix is None
    assert "gpio.open" in esp32.capabilities
    assert "transport.bluetooth_classic" in esp32.capabilities
    assert all(item["command_transport"] for item in esp32.wireless)
    assert any(
        item["transport"] == "bluetooth_classic" and item["requires"] == "paired_device"
        for item in esp32.connection_options
    )
    assert pico is not None
    assert pico.wireless == []
    assert pico.network_interfaces == []
    assert [item["transport"] for item in pico.connection_options] == ["serial"]
    assert "transport.wifi" not in pico.capabilities
    assert pico_w is not None
    assert pico_w.onboard_led == {"kind": "wireless_chip_gpio", "pin": 0}
    assert "transport.wifi" in pico_w.capabilities
    assert "ota.wifi" in pico_w.capabilities


def test_connection_options_are_exposed_from_rust_registry():
    options = connection_options("uno-r4-wifi")

    assert options[0] == {
        "transport": "serial",
        "display_name": "USB/serial",
        "command_transport": True,
        "ota_update": False,
        "requires": "serial_port",
        "endpoint_transport": "serial_port",
        "endpoint_scheme": "serial",
        "wire_protocol": "board_vm_cobs_crc",
    }
    assert {
        "transport": "wifi",
        "display_name": "Wi-Fi",
        "command_transport": True,
        "ota_update": True,
        "requires": "network_endpoint",
        "endpoint_transport": "tcp_socket",
        "endpoint_scheme": "tcp",
        "wire_protocol": "board_vm_cobs_crc",
    } in options
    assert "Wi-Fi [commands, OTA]" in connection_option_list("uno-r4-wifi")


def test_bluetooth_endpoints_are_parsed_by_rust_language_core():
    ble = bluetooth_endpoint("ble://uno-r4-wifi/180f/2a19/2a1a")
    rfcomm = bluetooth_endpoint("btspp://ESP32-BoardVM:3")

    assert ble is not None
    assert ble["transport"] == "bluetooth_le"
    assert ble["endpoint_transport"] == "bluetooth_le_gatt"
    assert ble["endpoint_scheme"] == "ble"
    assert ble["device"] == "uno-r4-wifi"
    assert ble["service_uuid"] == "180f"
    assert ble["write_characteristic_uuid"] == "2a19"
    assert ble["notify_characteristic_uuid"] == "2a1a"
    assert ble["channel"] is None

    assert rfcomm is not None
    assert rfcomm["transport"] == "bluetooth_classic"
    assert rfcomm["endpoint_transport"] == "bluetooth_classic_rfcomm"
    assert rfcomm["endpoint_scheme"] == "btspp"
    assert rfcomm["device"] == "ESP32-BoardVM"
    assert rfcomm["channel"] == 3
    assert bluetooth_endpoint("tcp://board-vm.local:4170") is None


def test_bluetooth_endpoint_candidates_are_planned_by_rust_language_core():
    candidates = bluetooth_endpoint_candidates(
        [
            {
                "id": "ignore-me",
                "service_uuids": ["180f"],
            },
            {
                "id": "esp32-board-vm",
                "name": "ESP32 Board VM",
                "paired": True,
                "board_vm_rfcomm_channels": [3, 3, 31],
            },
            {
                "id": "uno-r4",
                "name": "Uno R4 Board VM",
                "address": "AA:BB:CC:DD:EE:FF",
                "service_uuids": ["6E400001-B5A3-F393-E0A9-E50E24DCCA9E"],
            },
        ]
    )

    assert len(candidates) == 2
    rfcomm = next(
        candidate for candidate in candidates if candidate["endpoint"]["channel"] == 3
    )
    ble = next(
        candidate for candidate in candidates if candidate["endpoint"]["service_uuid"]
    )

    assert rfcomm["display_name"] == "ESP32 Board VM"
    assert rfcomm["endpoint"]["endpoint_transport"] == "bluetooth_classic_rfcomm"
    assert rfcomm["endpoint"]["endpoint"] == "btspp://esp32-board-vm:3"
    assert rfcomm["paired"] is True
    assert rfcomm["requires_pairing"] is False

    assert ble["display_name"] == "Uno R4 Board VM"
    assert ble["endpoint"]["endpoint_transport"] == "bluetooth_le_gatt"
    assert ble["device"] == "AA:BB:CC:DD:EE:FF"
    assert ble["endpoint"]["service_uuid"] == "6e400001-b5a3-f393-e0a9-e50e24dcca9e"
    assert ble["paired"] is False
    assert ble["requires_pairing"] is True


def test_bluetooth_transport_uses_rust_backend_open_plan():
    plan = {
        "endpoint": bluetooth_endpoint("btspp://ESP32-BoardVM:3"),
        "backend": "macos_rfcomm",
        "status": "ready",
        "stream_path": "/dev/cu.ESP32-BoardVM",
        "message": None,
    }

    transport = BluetoothTransport("btspp://ESP32-BoardVM:3", backend=plan)

    assert transport.endpoint == "btspp://ESP32-BoardVM:3"
    assert transport.status == "ready"
    assert transport.stream_path == "/dev/cu.ESP32-BoardVM"
    assert transport.backend["endpoint"]["endpoint_transport"] == "bluetooth_classic_rfcomm"


def test_bluetooth_stream_is_reused_until_transport_close(tmp_path):
    stream_path = tmp_path / "board-vm-stream.bin"
    stream_path.write_bytes(b"\x01\x00")
    transport = BluetoothTransport(
        "btspp://test-board:3",
        backend={"status": "ready", "stream_path": str(stream_path)},
    )

    stream = transport._io()
    assert transport._read_frame(timeout_ms=10) == b"\x01\x00"
    assert transport._io() is stream

    transport.write(b"\x02")
    assert transport._io() is stream
    assert not stream.closed

    transport.close()
    assert stream.closed
    assert transport._stream is None
    transport.close()


def test_bluetooth_transport_delegates_native_transact_to_rust(monkeypatch):
    endpoint = "ble://uno-r4-wifi/180f/2a19/2a1a"
    calls = []

    def fake_bluetooth_transact(actual_endpoint, frame):
        calls.append((actual_endpoint, frame))
        return b"response"

    monkeypatch.setattr(board_vm_native_module, "bluetooth_transact", fake_bluetooth_transact)
    plan = {
        "endpoint": bluetooth_endpoint(endpoint),
        "backend": "macos_core_bluetooth",
        "status": "ready",
        "stream_path": None,
        "native_transport": True,
        "message": None,
    }

    transport = BluetoothTransport(endpoint, backend=plan)

    assert transport.native_transport is True
    assert transport.transact(b"request") == b"response"
    assert calls == [(endpoint, b"request")]
    try:
        transport.write(b"request")
    except OSError as error:
        assert "native Board VM Bluetooth transport" in str(error)
    else:
        raise AssertionError("expected native Bluetooth write to fail")


def test_bluetooth_endpoint_candidates_default_to_host_discovery(monkeypatch):
    monkeypatch.setattr(
        board_vm_native_module._native,
        "bluetooth_devices",
        lambda: [
            {
                "id": "esp32-board-vm",
                "name": "ESP32 Board VM",
                "paired": True,
                "board_vm_rfcomm_channels": [3],
            }
        ],
    )

    candidates = bluetooth_endpoint_candidates()

    assert bluetooth_devices()[0]["id"] == "esp32-board-vm"
    assert len(candidates) == 1
    assert candidates[0]["endpoint"]["endpoint"] == "btspp://esp32-board-vm:3"


def test_bluetooth_connection_endpoint_filters_to_the_selected_transport():
    option = select_connection_option("uno-r4-wifi", transport="BLE")

    endpoint = bluetooth_connection_endpoint(
        option,
        devices=[
            {
                "id": "esp32-board-vm",
                "name": "ESP32 Board VM",
                "paired": True,
                "board_vm_rfcomm_channels": [3],
            },
            {
                "id": "uno-r4",
                "name": "Uno R4 Board VM",
                "address": "AA:BB:CC:DD:EE:FF",
                "service_uuids": ["6E400001-B5A3-F393-E0A9-E50E24DCCA9E"],
            },
        ],
    )

    assert endpoint == (
        "ble://AA:BB:CC:DD:EE:FF"
        "?service=6e400001-b5a3-f393-e0a9-e50e24dcca9e"
        "&write=6e400002-b5a3-f393-e0a9-e50e24dcca9e"
        "&notify=6e400003-b5a3-f393-e0a9-e50e24dcca9e"
    )


def test_connect_can_prompt_for_bluetooth_endpoint_with_pairing_status():
    output = io.StringIO()

    connection = connect(
        "uno-r4-wifi",
        via="BLE",
        bluetooth_devices=[
            {
                "id": "uno-a",
                "name": "Uno A",
                "address": "AA:BB:CC:DD:EE:01",
                "service_uuids": ["6E400001-B5A3-F393-E0A9-E50E24DCCA9E"],
            },
            {
                "id": "uno-b",
                "name": "Uno B",
                "address": "AA:BB:CC:DD:EE:02",
                "paired": True,
                "service_uuids": ["6E400001-B5A3-F393-E0A9-E50E24DCCA9E"],
            },
        ],
        pick_bluetooth_endpoint=True,
        input_func=lambda _prompt: "2",
        output=output,
    )

    assert connection.connection_transport == "bluetooth_le"
    assert connection.endpoint == (
        "ble://AA:BB:CC:DD:EE:02"
        "?service=6e400001-b5a3-f393-e0a9-e50e24dcca9e"
        "&write=6e400002-b5a3-f393-e0a9-e50e24dcca9e"
        "&notify=6e400003-b5a3-f393-e0a9-e50e24dcca9e"
    )
    rendered = output.getvalue()
    assert "1. Uno A [pairing required]" in rendered
    assert "2. Uno B [paired]" in rendered
    assert "Select Bluetooth endpoint [1-2]: " in rendered


def test_connection_options_can_be_selected_without_exposing_ports():
    default = select_connection_option("uno-r4-wifi")
    wifi = select_connection_option("uno-r4-wifi", transport="wifi")
    friendly_wifi = select_connection_option("uno-r4-wifi", transport="Wi-Fi")
    friendly_serial = select_connection_option("uno-r4-wifi", transport="USB serial")
    ota = select_connection_option("uno-r4-wifi", ota=True)

    assert default["transport"] == "serial"
    assert wifi["transport"] == "wifi"
    assert friendly_wifi["transport"] == "wifi"
    assert friendly_serial["transport"] == "serial"
    assert ota["transport"] == "wifi"

    try:
        select_connection_option("raspberry-pi-pico", transport="wifi")
    except ValueError as error:
        message = str(error)
    else:
        raise AssertionError("expected wifi selection to fail for non-wireless Pico")
    assert "No wifi connection option" in message
    assert "USB/serial" in message


def test_connection_option_picker_prompts_for_repl_use():
    output = io.StringIO()

    option = pick_connection_option(
        "uno-r4-wifi",
        input_func=lambda _prompt: "2",
        output=output,
    )

    assert option["transport"] == "wifi"
    rendered = output.getvalue()
    assert "1. USB/serial [commands] - requires serial_port" in rendered
    assert "2. Wi-Fi [commands, OTA] - requires network_endpoint" in rendered
    assert "Select connection [1-3]: " in rendered


def test_connect_records_the_rust_selected_serial_connection_option():
    found = devices(["/dev/tty.usbserial-CP2102-esp32"])

    connection = connect("esp32", device_candidates=found)

    assert connection.connection_transport == "serial"
    assert connection.connection_option["display_name"] == "USB/serial"
    assert connection.serial_connection is True
    assert connection.wireless_connection is False


def test_connect_can_use_a_wireless_connection_option_with_an_injected_endpoint():
    transport = FakeWriteTransport()

    connection = connect(
        "uno-r4-wifi",
        via="Wi-Fi",
        smoke=True,
        transport=transport,
    )

    assert connection.port is None
    assert connection.connection_transport == "wifi"
    assert connection.wireless_connection is True
    assert connection.ota_connection is True
    assert len(transport.frames) == 2


def test_connect_auto_selects_bluetooth_endpoint_candidates():
    connection = connect(
        "uno-r4-wifi",
        via="BLE",
        bluetooth_devices=[
            {
                "id": "uno-r4",
                "name": "Uno R4 Board VM",
                "address": "AA:BB:CC:DD:EE:FF",
                "service_uuids": ["6E400001-B5A3-F393-E0A9-E50E24DCCA9E"],
            }
        ],
    )

    assert connection.port is None
    assert connection.connection_transport == "bluetooth_le"
    assert connection.endpoint == (
        "ble://AA:BB:CC:DD:EE:FF"
        "?service=6e400001-b5a3-f393-e0a9-e50e24dcca9e"
        "&write=6e400002-b5a3-f393-e0a9-e50e24dcca9e"
        "&notify=6e400003-b5a3-f393-e0a9-e50e24dcca9e"
    )


def test_connect_builds_a_bluetooth_transport_from_rust_backend_plan():
    connection = connect(
        "esp32",
        via="bluetooth_classic",
        bluetooth_devices=[
            {
                "id": "esp32-board-vm",
                "name": "ESP32 Board VM",
                "paired": True,
                "board_vm_rfcomm_channels": [3],
            }
        ],
        bluetooth_backend_plan={
            "endpoint": bluetooth_endpoint("btspp://esp32-board-vm:3"),
            "backend": "macos_rfcomm",
            "status": "ready",
            "stream_path": "/dev/cu.ESP32-BoardVM",
            "message": None,
        },
    )

    transport = connection.session().transport

    assert connection.port is None
    assert connection.connection_transport == "bluetooth_classic"
    assert connection.endpoint == "btspp://esp32-board-vm:3"
    assert isinstance(transport, BluetoothTransport)
    assert transport.backend["backend"] == "macos_rfcomm"
    assert transport.stream_path == "/dev/cu.ESP32-BoardVM"


def test_connect_builds_a_tcp_transport_for_wifi_endpoints():
    connection = connect(
        "uno-r4-wifi",
        via="Wi-Fi",
        endpoint="tcp://board-vm.local:4170",
    )

    assert connection.port is None
    assert connection.endpoint == "tcp://board-vm.local:4170"
    assert connection.connection_transport == "wifi"
    transport = connection._active_transport()
    assert isinstance(transport, TcpTransport)
    assert transport.endpoint == "tcp://board-vm.local:4170"
    assert transport.host == "board-vm.local"
    assert transport.port == 4170


def test_tcp_transport_transacts_with_a_local_endpoint():
    request = b"\x01\x02\x00"
    response = b"\x03\x04\x00"
    listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", 0))
    listener.listen(1)
    received = []
    errors = []

    def serve():
        try:
            conn, _addr = listener.accept()
            with conn:
                frame = bytearray()
                while not frame.endswith(b"\x00"):
                    chunk = conn.recv(1)
                    if not chunk:
                        break
                    frame.extend(chunk)
                received.append(bytes(frame))
                conn.sendall(response)
        except OSError as error:
            errors.append(error)

    thread = threading.Thread(target=serve)
    thread.start()
    endpoint = f"tcp://127.0.0.1:{listener.getsockname()[1]}"
    transport = TcpTransport(endpoint, timeout_ms=500)

    try:
        assert transport.transact(request, timeout_ms=500) == response
        thread.join(timeout=1)
        assert not thread.is_alive()
        assert errors == []
        assert received == [request]
    finally:
        transport.close()
        listener.close()


def test_wifi_endpoint_dispatch_requires_endpoint_when_not_injected():
    connection = connect("uno-r4-wifi", via="Wi-Fi")

    try:
        connection.smoke()
    except ValueError as error:
        message = str(error)
    else:
        raise AssertionError("expected missing TCP endpoint to fail")

    assert "requires a Board VM TCP endpoint" in message


def test_connect_can_prompt_for_the_connection_option_after_the_board():
    output = io.StringIO()

    connection = connect(
        "uno-r4-wifi",
        pick_connection=True,
        input_func=lambda _prompt: "2",
        output=output,
        transport=FakeWriteTransport(),
    )

    assert connection.connection_transport == "wifi"
    assert connection.port is None
    assert "Select connection [1-3]: " in output.getvalue()


def test_targets_are_detected_from_rust_owned_aliases():
    esp32 = detect_target("esp32")
    pico = detect_target("Raspberry Pi Pico")
    pico_w = find_target("pico-w")

    assert esp32 is not None
    assert esp32.board_id == "esp32-devkit-v1"
    assert esp32.rust_target == "xtensa-esp32-none-elf"
    assert pico is not None
    assert pico.board_id == "raspberry-pi-pico"
    assert pico_w is not None
    assert pico_w.board_id == "raspberry-pi-pico-w"
    assert detect_target("not-a-board") is None


def test_esp_upload_options_are_exposed_from_rust_language_core():
    options = esp_upload_options("esp32")

    assert isinstance(options, EspUploadOptions)
    assert options.board_id == "esp32-devkit-v1"
    assert options.baud_rate == 115_200
    assert options.timeout_ms == 1_000
    assert options.reset_into_bootloader is True
    assert options.offset == 0x1000
    assert options.block_size == 0x400
    assert options.flash_size == 4 * 1024 * 1024
    assert options.verify_md5 is True
    assert options.stay_in_bootloader is False
    assert esp_upload_options("pico") is None

    overridden = esp_upload_options("esp32", offset=0x2000, verify_md5=False)
    assert overridden is not None
    assert overridden.offset == 0x2000
    assert overridden.verify_md5 is False


def test_pico_uf2_upload_options_are_exposed_from_rust_language_core():
    options = pico_uf2_upload_options("pico")

    assert isinstance(options, PicoUf2UploadOptions)
    assert options.board_id == "raspberry-pi-pico"
    assert options.command == "pico-uf2"
    assert options.volume_label == "RPI-RP2"
    assert options.image_extension == ".uf2"
    assert options.auto_detect_mount is True
    assert pico_uf2_upload_options("pico-w") is not None
    assert pico_uf2_upload_options("esp32") is None


def test_pico_uf2_mounts_are_discovered_by_rust_language_core():
    with tempfile.TemporaryDirectory(prefix="board-vm-pico-uf2") as root:
        mount = pathlib.Path(root) / "RPI-RP2"
        mount.mkdir()
        (mount / "INFO_UF2.TXT").write_text(
            "UF2 Bootloader\nModel: Raspberry Pi RP2\n",
            encoding="utf-8",
        )
        (mount / "INDEX.HTM").write_text("<html></html>", encoding="utf-8")
        (pathlib.Path(root) / "NOT-PICO").mkdir()

        assert pico_uf2_mounts([root]) == [str(mount)]


def test_pico_uf2_mount_selects_single_discovered_mount():
    with tempfile.TemporaryDirectory(prefix="board-vm-pico-uf2") as root:
        mount = pathlib.Path(root) / "RPI-RP2"
        mount.mkdir()
        (mount / "INFO_UF2.TXT").write_text(
            "UF2 Bootloader\nModel: Raspberry Pi RP2\n",
            encoding="utf-8",
        )
        (mount / "INDEX.HTM").write_text("<html></html>", encoding="utf-8")

        assert pico_uf2_mount([root]) == str(mount)


def test_pico_uf2_mount_reports_multiple_discovered_mounts():
    with (
        tempfile.TemporaryDirectory(prefix="board-vm-pico-uf2-a") as root_a,
        tempfile.TemporaryDirectory(prefix="board-vm-pico-uf2-b") as root_b,
    ):
        mount_a = pathlib.Path(root_a) / "RPI-RP2"
        mount_b = pathlib.Path(root_b) / "RPI-RP2"
        for mount in (mount_a, mount_b):
            mount.mkdir()
            (mount / "INFO_UF2.TXT").write_text(
                "UF2 Bootloader\nModel: Raspberry Pi RP2\n",
                encoding="utf-8",
            )
            (mount / "INDEX.HTM").write_text("<html></html>", encoding="utf-8")

        try:
            pico_uf2_mount([root_a, root_b])
        except ValueError as error:
            message = str(error)
        else:
            raise AssertionError("expected ambiguous Pico BOOTSEL mount selection to fail")

        assert "Multiple Pico BOOTSEL UF2 mounts" in message
        assert str(mount_a) in message
        assert str(mount_b) in message


def test_esp_upload_command_uses_rust_owned_options():
    command = esp_upload_command(
        "esp32",
        port="/dev/cu.usbserial-110",
        image="/tmp/board-vm-esp32.bin",
        offset=0x2000,
        verify_md5=False,
        stay_in_bootloader=True,
    )

    assert command == [
        "esp-upload",
        "--port",
        "/dev/cu.usbserial-110",
        "--image",
        "/tmp/board-vm-esp32.bin",
        "--baud",
        "115200",
        "--timeout-ms",
        "1000",
        "--offset",
        "8192",
        "--block-size",
        "1024",
        "--flash-size",
        "4194304",
        "--no-verify",
        "--stay-in-bootloader",
    ]


def test_pico_uf2_upload_command_uses_rust_owned_options():
    command = pico_uf2_upload_command(
        "pico",
        image="/tmp/board-vm-pico.uf2",
        mount="/Volumes/RPI-RP2",
    )

    assert command == [
        "pico-uf2",
        "--image",
        "/tmp/board-vm-pico.uf2",
        "--mount",
        "/Volumes/RPI-RP2",
    ]


def test_pico_uf2_upload_command_auto_selects_single_mount():
    with tempfile.TemporaryDirectory(prefix="board-vm-pico-uf2") as root:
        mount = pathlib.Path(root) / "RPI-RP2"
        mount.mkdir()
        (mount / "INFO_UF2.TXT").write_text(
            "UF2 Bootloader\nModel: Raspberry Pi RP2\n",
            encoding="utf-8",
        )
        (mount / "INDEX.HTM").write_text("<html></html>", encoding="utf-8")

        command = pico_uf2_upload_command(
            "pico-w",
            image="/tmp/board-vm-pico-w.uf2",
            roots=[root],
        )

    assert command == [
        "pico-uf2",
        "--image",
        "/tmp/board-vm-pico-w.uf2",
        "--mount",
        str(mount),
    ]


def test_esp_upload_command_can_select_a_discovered_esp_device():
    found = devices([
        "/dev/cu.usbmodem1101",
        "/dev/tty.usbserial-CP2102-esp32",
    ])

    selected = select_device("esp32", device_candidates=found)
    command = esp_upload_command(
        "esp32",
        device_candidates=found,
        image="/tmp/board-vm-esp32.bin",
        offset=0x2000,
        verify_md5=False,
    )

    assert selected.port == "/dev/tty.usbserial-CP2102-esp32"
    assert command == [
        "esp-upload",
        "--port",
        "/dev/tty.usbserial-CP2102-esp32",
        "--image",
        "/tmp/board-vm-esp32.bin",
        "--baud",
        "115200",
        "--timeout-ms",
        "1000",
        "--offset",
        "8192",
        "--block-size",
        "1024",
        "--flash-size",
        "4194304",
        "--no-verify",
    ]


def test_esp_upload_command_rejects_non_esp_targets():
    try:
        esp_upload_command("pico", port="/dev/cu.usbmodem", image="fw.bin")
    except ValueError as error:
        assert "ESP upload is not supported" in str(error)
    else:
        raise AssertionError("expected ValueError")


def test_devices_are_classified_by_rust_language_core():
    found = devices([
        "/dev/cu.usbmodem1101",
        "/dev/tty.usbserial-CP2102-esp32",
        "/dev/serial/by-id/usb-Raspberry_Pi_Pico_E660-DAPLINK-if00",
    ])

    assert all(isinstance(device, BoardDevice) for device in found)
    assert found[0].port == "/dev/cu.usbmodem1101"
    assert found[0].target is None
    assert "usb_cdc" in found[0].tags

    esp = next(device for device in found if "usbserial" in device.port)
    assert esp.target is not None
    assert esp.target.board_id == "esp32-devkit-v1"
    assert "uart" in esp.tags

    pico = next(device for device in found if "Raspberry_Pi_Pico" in device.port)
    assert pico.target is not None
    assert pico.target.board_id == "raspberry-pi-pico"
    assert pico.bootloader is True

    rendered = device_list(found)
    assert "ESP32 DevKit V1" in rendered
    assert "/dev/cu.usbmodem1101" in rendered


def test_runtime_device_selection_ignores_pico_bootloader_devices():
    found = devices(
        [
            "/dev/serial/by-id/usb-Raspberry_Pi_Pico_E660-DAPLINK-if00",
            "/dev/serial/by-id/usb-Raspberry_Pi_Pico_Board_VM-if00",
        ]
    )

    selected = select_runtime_device("pico", device_candidates=found)
    runtime = runtime_devices("pico", device_candidates=found)

    assert selected.port == "/dev/serial/by-id/usb-Raspberry_Pi_Pico_Board_VM-if00"
    assert selected.bootloader is False
    assert [device.port for device in runtime] == [selected.port]


def test_pick_device_prompts_for_ambiguous_devices():
    found = devices([
        "/dev/cu.usbmodem1101",
        "/dev/cu.usbmodem2201",
    ])
    output = io.StringIO()

    selected = pick_device(
        device_candidates=found,
        input_func=lambda _prompt: "2",
        output=output,
    )

    assert selected.port == "/dev/cu.usbmodem2201"
    assert "1. Unknown board" in output.getvalue()
    assert "2. Unknown board" in output.getvalue()
    assert "Select board [1-2]: " in output.getvalue()


def test_python_connect_auto_selects_device_and_dispatches_native_session():
    found = devices(["/dev/tty.usbserial-CP2102-esp32"])
    transport = FakeWriteTransport()

    connection = connect(
        "esp32",
        device_candidates=found,
        transport=transport,
    )
    result = connection.session().run_command("blink 42", program_id=7)

    assert isinstance(connection, Connection)
    assert connection.board_id == "esp32-devkit-v1"
    assert connection.port == "/dev/tty.usbserial-CP2102-esp32"
    assert [item.command for item in result.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert result.frames == transport.frames


def test_python_connect_can_smoke_auto_selected_device():
    found = devices(["/dev/tty.usbserial-CP2102-esp32"])
    transport = FakeWriteTransport()

    connection = connect(
        "esp32",
        smoke=True,
        device_candidates=found,
        transport=transport,
    )

    assert connection.port == "/dev/tty.usbserial-CP2102-esp32"
    assert len(transport.frames) == 2
    assert all(isinstance(frame, bytes) and frame for frame in transport.frames)


def test_python_esp_connect_flash_uses_rust_owned_upload_command():
    found = devices(["/dev/tty.usbserial-CP2102-esp32"])
    runner = FakeRunner()

    connection = connect(
        "esp32",
        flash=True,
        firmware_image="/tmp/board-vm-esp32.bin",
        device_candidates=found,
        cargo_workspace="/repo/code/packages/rust",
        runner=runner,
        esp_upload_options={"offset": 0x2000, "verify_md5": False},
    )

    assert connection.port == "/dev/tty.usbserial-CP2102-esp32"
    assert runner.calls == [
        (
            [
                "cargo",
                "run",
                "-p",
                "board-vm-cli",
                "--bin",
                "board-vm",
                "--",
                "esp-upload",
                "--port",
                "/dev/tty.usbserial-CP2102-esp32",
                "--image",
                "/tmp/board-vm-esp32.bin",
                "--baud",
                "115200",
                "--timeout-ms",
                "1000",
                "--offset",
                "8192",
                "--block-size",
                "1024",
                "--flash-size",
                "4194304",
                "--no-verify",
            ],
            str(pathlib.Path("/repo/code/packages/rust")),
        )
    ]


def test_python_pico_flash_rediscover_runtime_port():
    runner = FakeRunner()
    runtime_devices = devices(["/dev/serial/by-id/usb-Raspberry_Pi_Pico_Board_VM-if00"])

    connection = pico(
        flash=True,
        firmware_image="/tmp/board-vm-pico.uf2",
        pico_uf2_mount="/Volumes/RPI-RP2",
        pico_runtime_port_wait_ms=0,
        device_discovery=lambda: runtime_devices,
        cargo_workspace="/repo/code/packages/rust",
        runner=runner,
    )

    assert connection.board_id == "raspberry-pi-pico"
    assert connection.port == "/dev/serial/by-id/usb-Raspberry_Pi_Pico_Board_VM-if00"
    assert runner.calls == [
        (
            [
                "cargo",
                "run",
                "-p",
                "board-vm-cli",
                "--bin",
                "board-vm",
                "--",
                "pico-uf2",
                "--image",
                "/tmp/board-vm-pico.uf2",
                "--mount",
                "/Volumes/RPI-RP2",
            ],
            str(pathlib.Path("/repo/code/packages/rust")),
        )
    ]


def test_python_pico_flash_can_smoke_rediscovered_runtime_port():
    runner = FakeRunner()
    transport = FakeWriteTransport()
    runtime_devices = devices(["/dev/serial/by-id/usb-Raspberry_Pi_Pico_Board_VM-if00"])

    connection = pico(
        flash=True,
        smoke=True,
        firmware_image="/tmp/board-vm-pico.uf2",
        pico_uf2_mount="/Volumes/RPI-RP2",
        pico_runtime_port_wait_ms=0,
        device_discovery=lambda: runtime_devices,
        cargo_workspace="/repo/code/packages/rust",
        runner=runner,
        transport=transport,
    )

    assert connection.port == "/dev/serial/by-id/usb-Raspberry_Pi_Pico_Board_VM-if00"
    assert len(runner.calls) == 1
    assert len(transport.frames) == 2


def test_session_dispatches_frames_through_write_transport():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.blink(program_id=7, instruction_budget=24, handshake=True, query_caps=True)

    assert [item.command for item in result.results] == [
        "hello",
        "capabilities",
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert result.frames == transport.frames
    assert all(isinstance(frame, bytes) and frame for frame in result.frames)
    assert result.responses == [None] * 6
    assert result.decoded_responses == [None] * 6


def test_session_smoke_dispatches_hello_and_capabilities():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.smoke(host_nonce=123)

    assert [item.command for item in result.results] == ["hello", "capabilities"]
    assert result.frames == transport.frames


def test_run_command_accepts_repl_style_blink():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.run_command("blink 42", program_id=9)

    assert [item.command for item in result.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert result.frames == transport.frames


def test_run_command_accepts_repl_style_stop():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.run_command("stop")

    assert [item.command for item in result.results] == ["stop"]
    assert result.frames == transport.frames


def test_store_program_dispatches_rust_owned_wire_frame():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.store_program(program_id=9, slot=2, boot_policy="run-at-boot")
    command = session.run_command("store-program 10 3 store-only")

    assert result.command == "store_program"
    assert isinstance(result.frame, bytes)
    assert result.frame == transport.frames[0]
    assert [item.command for item in command.results] == ["store_program"]
    assert command.frames == transport.frames[1:]


def test_run_accepts_configurable_rust_owned_flags():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.run(
        program_id=9,
        instruction_budget=42,
        keep_handles=True,
        background=False,
        time_budget_ms=250,
    )

    assert result.command == "run"
    assert isinstance(result.frame, bytes)
    assert result.frame == transport.frames[0]
    assert session.next_request_id == 2


def test_run_command_accepts_repl_style_gpio_read():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.run_command("gpio-read 13 pullup 24", program_id=9)

    assert [item.command for item in result.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert result.frames == transport.frames


def test_run_command_accepts_repl_style_gpio_write_and_levels():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.run_command("gpio-write 13 high 24", program_id=9)
    high = session.run_command("gpio-high 13 24", program_id=10)
    low = session.run_command("gpio-low 13 24", program_id=11)

    assert [item.command for item in result.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert [item.command for item in high.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert [item.command for item in low.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert result.frames + high.frames + low.frames == transport.frames


def test_run_command_accepts_repl_style_gpio_handle_commands():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    open_result = session.run_command("gpio-open 13 output 24", program_id=9)
    read = session.run_command("gpio-handle-read 24", program_id=10)
    write = session.run_command("gpio-handle-write high 24", program_id=11)
    close = session.run_command("gpio-handle-close 24", program_id=12)

    assert [item.command for item in open_result.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert [item.command for item in read.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert [item.command for item in write.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert [item.command for item in close.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert open_result.frames + read.frames + write.frames + close.frames == transport.frames


def test_run_command_accepts_repl_style_time_now():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.run_command("time-now 42", program_id=9)

    assert [item.command for item in result.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert result.frames == transport.frames


def test_run_command_accepts_repl_style_time_sleep_ms():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.run_command("time-sleep-ms 250 42", program_id=9)
    upload = session.run_command("upload-time-sleep-ms 125", program_id=10)

    assert [item.command for item in result.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
        "run",
    ]
    assert [item.command for item in upload.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
    ]
    assert result.frames + upload.frames == transport.frames


def test_upload_raw_module_uses_rust_owned_module_builder():
    transport = FakeWriteTransport()
    session = Session(transport=transport)

    result = session.upload_raw_module(
        program_id=12,
        code=bytearray(b"\x00"),
        max_stack=1,
        const_pool=bytearray(b"\xAA\x55"),
    )

    assert [item.command for item in result.results] == [
        "program_begin",
        "program_chunk",
        "program_end",
    ]
    assert result.frames == transport.frames


def test_board_descriptor_wraps_rust_decoded_capability_payload():
    descriptor = BoardDescriptor(
        {
            "board_id": "arduino-uno-r4-wifi",
            "runtime_id": "board-vm-uno-r4",
            "max_program_bytes": 1024,
            "max_stack_values": 16,
            "max_handles": 4,
            "supports_store_program": False,
            "capabilities": [
                {"id": 1, "version": 1, "flags": 1, "name": "gpio.open"},
                {
                    "id": 0x7001,
                    "version": 1,
                    "flags": 2,
                    "name": "program.ram_exec",
                    "protocol_feature": True,
                    "flag_names": ["protocol_feature"],
                },
            ],
        }
    )

    assert descriptor.board_id == "arduino-uno-r4-wifi"
    assert descriptor.runtime_id == "board-vm-uno-r4"
    assert descriptor.capability_names == ["gpio.open", "program.ram_exec"]
    assert descriptor.supports("gpio.open")
    assert descriptor.supports(0x7001)
    assert descriptor.capability("gpio.open").name == "gpio.open"
    assert descriptor.capability("gpio.open").bytecode_callable
    assert descriptor.capability("program.ram_exec").protocol_feature
    assert descriptor.capability("program.ram_exec").flag_names == ["protocol_feature"]

    result = ProtocolResult(
        command="capabilities",
        frame=b"frame",
        decoded_response={"kind": "caps_report", "payload": descriptor.raw},
    )
    assert result.board_descriptor.capability_names == descriptor.capability_names


def test_session_decode_response_rejects_small_impossible_run_return_count():
    session = Session()

    try:
        session.decode_response(_run_report_with_impossible_return_count())
    except RuntimeError as error:
        assert "RunReturnCountExceedsPayload" in str(error)
    else:
        raise AssertionError(
            "expected the native decoder to reject return_count=8 with seven tags"
        )

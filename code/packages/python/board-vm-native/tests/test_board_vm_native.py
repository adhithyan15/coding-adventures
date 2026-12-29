import builtins
import functools
import io
import os
import pathlib
import select
import socket
import struct
import sys
import tempfile
import threading
import time

from coding_adventures_test_bootstrap import (
    MonkeyPatch,
    Suite,
    parametrize,
    raises,
    register_namespace,
    run_main,
)

import board_vm_native as board_vm_native_module
from board_vm_native import (
    BoardError,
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
from fake_board import AnsweringBoard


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


def _wire_frame(message_type, payload, *, request_id=1, corrupt_crc=False, flags=1):
    raw = (
        bytes((1, flags, message_type))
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


def _error_wire(code, message, *, request_id, flags=0x06):
    """An ERROR frame, marked as an error response unless ``flags`` says not."""
    payload = struct.pack("<HHHI", code, request_id, 0, 0)
    payload += _uleb128(len(message)) + message
    return _wire_frame(0x13, payload, request_id=request_id, flags=flags)


class _ClosingResponseTransport(_ResponseTransport):
    closed = False

    def close(self):
        self.closed = True


def test_connect_smoke_fails_when_the_board_refuses_a_step():
    for responses, step in (
        ([_hello_ack_wire(256), _error_wire(7, b"no caps", request_id=2)], "capabilities"),
        ([_error_wire(7, b"no caps", request_id=1)], "hello"),
    ):
        board = _ClosingResponseTransport(*responses)
        try:
            connect("esp32", transport=board, port="/dev/never-opened", smoke=True)
        except BoardError as error:
            assert error.command == step
            assert (error.code, error.board_message) == (7, "no caps")
            assert str(error) == f"Board VM board rejected {step}: 7 no caps"
            assert error.result.refused
        else:
            raise AssertionError(f"a refused {step} passed the smoke test")
        # The caller's transport is the caller's to close.
        assert not board.closed


def test_connect_smoke_fails_on_any_reply_that_is_not_the_steps_own():
    # An ERROR frame not marked as an error decodes as a "raw" reply, which
    # is not a capability report either.
    board = _ResponseTransport(
        _hello_ack_wire(256), _error_wire(7, b"no caps", request_id=2, flags=0x02)
    )
    try:
        connect("esp32", transport=board, port="/dev/never-opened", smoke=True)
    except BoardError as error:
        assert (error.command, error.result.refused) == ("capabilities", False)
        assert str(error) == "Board VM board answered capabilities with a raw reply"
    else:
        raise AssertionError("a smoke step with the wrong reply passed")


def test_connect_smoke_fails_when_no_reply_is_read():
    # Nothing came back, so nothing was tested: a write-only transport, a
    # silent one, and a serial connection with no transport at all.
    for transport in (FakeWriteTransport(), _ResponseTransport(), None):
        try:
            connect("esp32", transport=transport, port="/dev/never-opened", smoke=True)
        except BoardError as error:
            assert str(error) == "Board VM board sent no reply to hello"
        else:
            raise AssertionError(f"a smoke test with no reply passed: {transport}")


def test_a_board_cannot_write_to_the_terminal_through_an_exception():
    hostile = "a\x1b[2J\r\nforged\x9b31m\u202ereversed\u2066"
    board = _ResponseTransport(_error_wire(7, hostile.encode(), request_id=1))
    try:
        connect("esp32", transport=board, port="/dev/never-opened", smoke=True)
    except BoardError as error:
        assert error.board_message == hostile
        shown = str(error)
        assert shown.isprintable(), repr(shown)
        assert shown.endswith(
            "7 a\\x1b[2J\\r\\nforged\\x9b31m\\u202ereversed\\u2066"
        ), repr(shown)
    else:
        raise AssertionError("a refusal passed")

    board = _ResponseTransport(_error_wire(7, b"x" * 201, request_id=1))
    try:
        connect("esp32", transport=board, port="/dev/never-opened", smoke=True)
    except BoardError as error:
        assert str(error).endswith("7 " + "x" * 200 + "...")
        assert len(error.board_message) == 201
    else:
        raise AssertionError("a refusal passed")


def test_smoke_hands_refusals_back_and_raise_for_errors_judges_them():
    session = Session(
        transport=_ResponseTransport(
            _hello_ack_wire(256), _error_wire(7, b"no caps", request_id=2)
        )
    )
    result = session.smoke()
    assert [r.refused for r in result.results] == [False, True]
    try:
        result.raise_for_errors()
    except BoardError as error:
        assert error.command == "capabilities"
    else:
        raise AssertionError("expected a BoardError")

    # A write-only transport reads no reply, so there is nothing to judge.
    silent = Session(transport=FakeWriteTransport()).smoke()
    assert silent.raise_for_errors() is silent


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



# ---------------------------------------------------------------------------
# Windows: no file-descriptor streams
#
# The rfcomm tests stand a ``socket.socketpair()`` end in for the Bluetooth
# serial stream, and the transport reads it with ``os.get_blocking`` /
# ``os.set_blocking`` / ``select`` on its descriptor.  On Windows a socket
# handle is not a file descriptor, so ``os.get_blocking`` raises EBADF and the
# transport (correctly) refuses with ``UnsupportedTimeoutError``.  These tests
# therefore return early on Windows with a note; the tcp cases and everything
# else still run there.
# ---------------------------------------------------------------------------

_WINDOWS = sys.platform == "win32"


def _posix_fd_streams_only(check, *, always=False):
    """Skip ``check`` on Windows (explicit early return, like the other skips).

    ``always`` is for tests that are rfcomm-only; otherwise only the cases
    whose arguments name the ``"rfcomm"`` transport are skipped.
    """

    @functools.wraps(check)
    def guarded(*args):
        if _WINDOWS and (always or "rfcomm" in args):
            print(
                f"note: {check.__name__}: skipped on Windows "
                "(socket handles are not file descriptors)",
                file=sys.stderr,
            )
            return None
        return check(*args)

    return guarded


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


# ---------------------------------------------------------------------------
# Public-interface seams
#
# The transports are exercised through their public constructors and methods
# only.  Where a test needs to hand a transport a scripted peer, it does so by
# replacing a *standard-library* hook the transport calls (``socket.
# create_connection`` for TCP, ``open`` for the Bluetooth stream path), never by
# assigning to the transport's private attributes.  ``MonkeyPatch`` undoes every
# replacement when the test ends.
# ---------------------------------------------------------------------------

_SCRIPTED_STREAM_PATH = "/board-vm/scripted-rfcomm-stream"


class _NoNodelaySocket:
    """A socketpair end that can stand in for a connected TCP socket.

    ``TcpTransport`` sets ``TCP_NODELAY`` on the socket it connects, which a
    Unix-domain socketpair does not support; everything else is delegated.
    """

    def __init__(self, sock):
        self._sock = sock

    def setsockopt(self, *args):
        pass

    def __getattr__(self, name):
        return getattr(self._sock, name)


def _wire_cap(limit):
    """The wire-frame byte cap the public ``max_wire_bytes`` reports for ``limit``."""
    return TcpTransport("tcp://127.0.0.1:1", max_frame_payload=limit).max_wire_bytes


def _assert_latched(transport):
    """A transport that failed an exchange refuses every later exchange."""
    with raises(OSError, match="closed after a failed exchange"):
        transport.transact(b"Q\x00")


def _tcp_over(mp, sock, **options):
    """A public ``TcpTransport`` whose connection attempt yields ``sock``."""
    mp.setattr(socket, "create_connection", lambda *args, **kwargs: sock)
    return TcpTransport("tcp://127.0.0.1:1", **options)


def _bluetooth_over(mp, stream, *, limit=16, timeout_ms=100):
    """A public ``BluetoothTransport`` whose stream path opens as ``stream``."""
    real_open = builtins.open

    def scripted_open(file, *args, **kwargs):
        if file == _SCRIPTED_STREAM_PATH:
            return stream
        return real_open(file, *args, **kwargs)

    mp.setattr(builtins, "open", scripted_open)
    return BluetoothTransport(
        "rfcomm://test",
        timeout_ms=timeout_ms,
        backend={
            "status": "ready",
            "stream_path": _SCRIPTED_STREAM_PATH,
            "native_transport": False,
        },
        max_frame_payload=limit,
    )


def _stream_transport(mp, kind, sock, *, limit=None, timeout_ms=100):
    """TCP or Bluetooth transport reading and writing ``sock``."""
    if kind == "tcp":
        options = {} if limit is None else {"max_frame_payload": limit}
        return _tcp_over(mp, _NoNodelaySocket(sock), timeout_ms=timeout_ms, **options)
    return _bluetooth_over(
        mp, _SocketStream(sock), limit=16 if limit is None else limit, timeout_ms=timeout_ms
    )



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
    assert _wire_cap(4096) == 4126
    assert _wire_cap(65535) == 65807
    assert Session(max_frame_payload=1).local_max_frame_payload == 1
    assert Session().local_max_frame_payload == 4096
    assert Session(max_frame_payload=65535).local_max_frame_payload == 65535
    for invalid in (0, True, 65536, 1.5, "8"):
        with raises(FrameLimitConfigurationError):
            Session(max_frame_payload=invalid)

    transport = _ResponseTransport()
    session = Session(transport=transport, max_frame_payload=1)
    with raises(FrameTooLargeError, match="outgoing Board VM payload"):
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
    with raises(FrameLimitConfigurationError):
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

    with raises(FrameLimitConfigurationError):
        Session(max_frame_payload=SpoofedClass())
    assert events == []


def test_tcp_transport_accepts_delimiter_at_wire_cap_and_latches_overflow():
    with MonkeyPatch() as monkeypatch:
        transport = TcpTransport("tcp://127.0.0.1:1", max_frame_payload=1)
        cap = transport.max_wire_bytes
        accepted = _ScriptSocket(b"A" * (cap - 1) + b"\x00")
        monkeypatch.setattr(socket, "create_connection", lambda *args, **kwargs: accepted)
        assert transport.transact(b"Q\x00").endswith(b"\x00")
        assert accepted.recv_count == cap

        overflow = _ScriptSocket(b"A" * cap + b"\x00")
        transport = TcpTransport("tcp://127.0.0.1:1", max_frame_payload=1)
        monkeypatch.setattr(socket, "create_connection", lambda *args, **kwargs: overflow)
        with raises(FrameTooLargeError):
            transport.transact(b"Q\x00")
        assert overflow.recv_count == cap
        assert overflow.closed
        with raises(OSError, match="closed after a failed exchange"):
            transport.transact(b"Q\x00")


@_posix_fd_streams_only
def check_stream_transport_accepts_delimiter_at_exact_wire_cap(transport_kind):
    limit = 1
    cap = _wire_cap(limit)
    local, peer, thread = _socketpair_bluetooth_reply(b"A" * (cap - 1) + b"\x00")
    with MonkeyPatch() as mp:
        transport = _stream_transport(mp, transport_kind, local, limit=limit)
        try:
            assert transport.transact(b"Q\x00").endswith(b"\x00")
        finally:
            transport.close()
            peer.close()
            thread.join(timeout=0.5)



def test_tcp_transport_restores_write_timeout_before_next_send():
    with MonkeyPatch() as monkeypatch:
        stream = _ScriptSocket(b"A\x00B\x00")
        transport = _tcp_over(monkeypatch, stream, timeout_ms=100)
        clock = iter((0.0, 0.0, 0.09, 0.09, 0.095, 0.1, 0.1, 0.15, 0.15, 0.16))
        monkeypatch.setattr(time, "monotonic", lambda: next(clock))
        assert transport.transact(b"Q\x00") == b"A\x00"
        assert transport.transact(b"R\x00") == b"B\x00"
        assert stream.send_timeouts == [0.1, 0.1]



def test_tcp_close_failure_does_not_replace_original_eof():
    with MonkeyPatch() as monkeypatch:
        stream = _ScriptSocket(b"")
        stream.close_error = RuntimeError("secondary close error")
        transport = _tcp_over(monkeypatch, stream)
        with raises(OSError, match="closed") as raised:
            transport.transact(b"Q\x00")
        assert not isinstance(raised.value, RuntimeError)
        _assert_latched(transport)



def test_tcp_write_and_connect_failures_close_and_latch():
    with MonkeyPatch() as monkeypatch:
        stream = _ScriptSocket(b"")
        stream.send_error = OSError("injected send failure")
        transport = TcpTransport("tcp://127.0.0.1:1")
        monkeypatch.setattr(socket, "create_connection", lambda *args, **kwargs: stream)
        with raises(OSError, match="injected send failure"):
            transport.transact(b"Q\x00")
        assert stream.closed
        _assert_latched(transport)

        transport = TcpTransport("tcp://127.0.0.1:1")
        monkeypatch.setattr(
            socket,
            "create_connection",
            lambda *args, **kwargs: (_ for _ in ()).throw(ConnectionRefusedError("no listener")),
        )
        with raises(OSError, match="failed to open Board VM TCP endpoint"):
            transport.transact(b"Q\x00")
        _assert_latched(transport)


@_posix_fd_streams_only
def check_stream_transport_deadline_expires_before_first_read(transport_kind):
    with MonkeyPatch() as monkeypatch:
        if transport_kind == "tcp":
            stream = _ScriptSocket(b"R\x00")
            transport = _tcp_over(monkeypatch, stream, timeout_ms=1)
        else:
            local, peer = socket.socketpair()
            peer.sendall(b"R\x00")
            stream = _SocketStream(local)
            transport = _bluetooth_over(monkeypatch, stream, timeout_ms=1)
        clock = iter((0.0, 0.01))
        monkeypatch.setattr(time, "monotonic", lambda: next(clock))
        with raises(TimeoutError, match="timed out waiting"):
            transport.transact(b"Q\x00")
        if transport_kind == "tcp":
            assert stream.recv_count == 0
            assert stream.closed
        else:
            assert stream.read_count == 0
            peer.close()
            transport.close()



@_posix_fd_streams_only
def check_stream_transport_checks_deadline_after_terminal_delimiter(
    transport_kind,
    read_completed_at,
    late,
):
    with MonkeyPatch() as monkeypatch:
        clock = iter((0.0, 0.0, read_completed_at))
        monkeypatch.setattr(time, "monotonic", lambda: next(clock))
        if transport_kind == "tcp":
            transport = _tcp_over(
                monkeypatch, _ScriptSocket(b"\x00"), timeout_ms=100
            )
        else:
            local, peer = socket.socketpair()
            peer.sendall(b"\x00")
            transport = _bluetooth_over(
                monkeypatch, _SocketStream(local), timeout_ms=100
            )
        try:
            if late:
                with raises(TimeoutError):
                    transport.transact(b"Q\x00")
                _assert_latched(transport)
            else:
                assert transport.transact(b"Q\x00") == b"\x00"
        finally:
            transport.close()
            if transport_kind == "rfcomm":
                peer.close()



@functools.partial(_posix_fd_streams_only, always=True)
def test_rfcomm_unsupported_wait_and_write_errors_fail_closed():
    with MonkeyPatch() as monkeypatch:
        local, peer = socket.socketpair()
        peer.sendall(b"R\x00")
        transport = _bluetooth_over(monkeypatch, _SocketStream(local))
        monkeypatch.setattr(
            select,
            "select",
            lambda *a, **k: (_ for _ in ()).throw(ValueError("unsupported fd")),
        )
        try:
            with raises(
                UnsupportedTimeoutError, match="cannot wait with a deadline"
            ):
                transport.transact(b"Q\x00")
            _assert_latched(transport)
        finally:
            transport.close()
            peer.close()

    with MonkeyPatch() as monkeypatch:
        stream = _WriteFailureStream()
        transport = _bluetooth_over(monkeypatch, stream)
        with raises(OSError, match="injected write failure"):
            transport.transact(b"Q\x00")
        assert stream.closed
        _assert_latched(transport)



def check_session_latches_tcp_after_malformed_response_but_raw_api_returns_it(malformed):
    with MonkeyPatch() as monkeypatch:
        raw_stream = _ScriptSocket(malformed)
        raw_transport = _tcp_over(monkeypatch, raw_stream)
        assert raw_transport.transact(b"Q\x00") == malformed

        session_stream = _ScriptSocket(malformed)
        session_transport = _tcp_over(monkeypatch, session_stream)
        session = Session(transport=session_transport)
        with raises((RuntimeError, ValueError)):
            session.hello()
        assert session_stream.closed
        _assert_latched(session_transport)



@functools.partial(_posix_fd_streams_only, always=True)
def check_session_latches_rfcomm_after_malformed_response_but_raw_api_returns_it(malformed):
    with MonkeyPatch() as monkeypatch:
        local, peer, thread = _socketpair_bluetooth_reply(malformed)
        raw_transport = _bluetooth_over(monkeypatch, _SocketStream(local))
        try:
            assert raw_transport.transact(b"Q\x00") == malformed
        finally:
            raw_transport.close()
            peer.close()
            thread.join(timeout=0.5)
            assert not thread.is_alive()

        local, peer, thread = _socketpair_bluetooth_reply(malformed)
        session_transport = _bluetooth_over(monkeypatch, _SocketStream(local))
        session = Session(transport=session_transport)
        try:
            with raises((RuntimeError, ValueError)):
                session.hello()
            _assert_latched(session_transport)
        finally:
            session_transport.close()
            peer.close()
            thread.join(timeout=0.5)
            assert not thread.is_alive()



def check_session_structural_decode_still_rejects_malformed_wire_envelopes(malformed):
    session = Session(transport=_ResponseTransport(malformed), max_frame_payload=64)
    with raises((RuntimeError, ValueError)):
        session.capabilities()


def test_session_rejects_oversized_wire_from_custom_transport_before_decode():
    wire_cap = _wire_cap(16)
    response = b"A" * (wire_cap + 1)
    transport = _ResponseTransport(response)
    session = Session(transport=transport, max_frame_payload=16)
    with raises(FrameTooLargeError, match="wire-frame limit"):
        session.capabilities()
    assert len(response) == wire_cap + 1


def check_session_uses_actual_bytes_storage_for_custom_transport_limits(payload_size):
    class ForgedWire(bytes):
        def __len__(self):
            return 1

        def __getitem__(self, key):
            return 1

    response = ForgedWire(_wire_frame(0x7F, b"x" * payload_size))
    actual_wire_length = bytes.__len__(response)
    wire_limit = _wire_cap(16)
    if payload_size == 17:
        assert actual_wire_length <= wire_limit
    else:
        assert actual_wire_length > wire_limit
    session = Session(transport=_ResponseTransport(response), max_frame_payload=16)
    with raises(FrameTooLargeError):
        session.capabilities()


def test_session_rejects_nonbytes_custom_response_without_calling_length_hooks():
    events = []

    class ForgedWire:
        def __len__(self):
            events.append("__len__")
            raise AssertionError("untrusted response length hook must not run")

    session = Session(transport=_ResponseTransport(ForgedWire()), max_frame_payload=16)
    with raises(TypeError, match="responses must be bytes"):
        session.capabilities()
    assert events == []


def test_session_rejects_transport_without_exchange_method():
    session = Session(transport=object())
    with raises(TypeError, match="transport must expose"):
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
    with raises(FrameTooLargeError, match="payload exceeds 16"):
        session.capabilities()
    assert events == []


def test_native_bluetooth_keeps_its_existing_hello_ack_policy():
    with MonkeyPatch() as monkeypatch:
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
    with raises(FrameTooLargeError, match="outgoing Board VM payload"):
        session.upload_raw_module(code=b"x" * 32, max_stack=1)
    assert len(transport.frames) == calls_after_hello


@_posix_fd_streams_only
def check_stream_transports_enforce_one_deadline_during_continuous_progress(transport_kind):
    local, peer, thread = _socketpair_bluetooth_reply(
        b"A" * 30 + b"\x00", delay=0.01, trickle=True
    )
    with MonkeyPatch() as monkeypatch:
        transport = _stream_transport(
            monkeypatch, transport_kind, local, limit=128, timeout_ms=80
        )
        started = time.monotonic()
        try:
            with raises(TimeoutError):
                transport.transact(b"Q\x00")
            elapsed = time.monotonic() - started
            assert 0.05 <= elapsed < 0.5
            _assert_latched(transport)
        finally:
            transport.close()
            peer.close()
            thread.join(timeout=0.5)
            assert not thread.is_alive()



@_posix_fd_streams_only
def check_stream_transport_returns_a_valid_maximum_payload_frame(transport_kind):
    limit = 16
    frame = _wire_frame(0x7F, b"x" * limit)
    assert len(frame) <= _wire_cap(limit)
    local, peer, thread = _socketpair_bluetooth_reply(frame)
    with MonkeyPatch() as monkeypatch:
        transport = _stream_transport(
            monkeypatch, transport_kind, local, limit=limit, timeout_ms=100
        )
        try:
            assert transport.transact(b"Q\x00") == frame
        finally:
            transport.close()
            peer.close()
            thread.join(timeout=0.5)



@_posix_fd_streams_only
def check_stream_transports_enforce_wire_cap(transport_kind):
    limit = 1
    cap = _wire_cap(limit)
    local, peer, thread = _socketpair_bluetooth_reply(b"A" * cap + b"\x00")
    with MonkeyPatch() as monkeypatch:
        transport = _stream_transport(
            monkeypatch, transport_kind, local, limit=limit, timeout_ms=100
        )
        try:
            with raises(FrameTooLargeError):
                transport.transact(b"Q\x00")
            _assert_latched(transport)
        finally:
            transport.close()
            peer.close()
            thread.join(timeout=0.5)



@_posix_fd_streams_only
def check_stream_transports_timeout_silent_and_partial_peers(transport_kind, reply):
    local, peer, thread = _socketpair_bluetooth_reply(reply, delay=0.15)
    with MonkeyPatch() as monkeypatch:
        transport = _stream_transport(
            monkeypatch, transport_kind, local, timeout_ms=50
        )
        started = time.monotonic()
        try:
            with raises(TimeoutError):
                transport.transact(b"Q\x00")
            assert time.monotonic() - started < 0.4
            _assert_latched(transport)
        finally:
            transport.close()
            peer.close()
            thread.join(timeout=0.5)
            assert not thread.is_alive()



@functools.partial(_posix_fd_streams_only, always=True)
def test_rfcomm_retries_readiness_race_and_rejects_unbounded_stream():
    with MonkeyPatch() as monkeypatch:
        local, peer = socket.socketpair()
        peer.sendall(b"R\x00")
        stream = _SocketStream(local)
        transport = _bluetooth_over(monkeypatch, stream, timeout_ms=100)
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

    with MonkeyPatch() as monkeypatch:
        fake = _UnsupportedStream()
        unsupported = _bluetooth_over(monkeypatch, fake, timeout_ms=100)
        with raises(UnsupportedTimeoutError, match="cannot provide bounded reads"):
            unsupported.transact(b"Q\x00")
        assert fake.closed
        _assert_latched(unsupported)



@functools.partial(_posix_fd_streams_only, always=True)
def test_rfcomm_retries_none_read_and_fails_closed_when_nonblocking_unavailable():
    with MonkeyPatch() as monkeypatch:
        local, peer = socket.socketpair()
        peer.sendall(b"R\x00")
        stream = _SocketStream(local)
        transport = _bluetooth_over(monkeypatch, stream)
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

    with MonkeyPatch() as monkeypatch:
        local, peer = socket.socketpair()
        peer.sendall(b"R\x00")
        transport = _bluetooth_over(monkeypatch, _SocketStream(local))
        monkeypatch.setattr(
            os,
            "set_blocking",
            lambda *args: (_ for _ in ()).throw(OSError("nonblocking unavailable")),
        )
        try:
            with raises(
                UnsupportedTimeoutError, match="cannot use nonblocking reads"
            ):
                transport.transact(b"Q\x00")
            _assert_latched(transport)
        finally:
            transport.close()
            peer.close()



def check_hello_ack_clamps_the_session_payload_limit(local, advertised, expected):
    session = Session(
        transport=_ResponseTransport(_hello_ack_wire(advertised)),
        max_frame_payload=local,
    )
    session.hello()
    assert session.effective_payload_limit == expected


def test_hello_ack_rejects_zero_advertised_payload_limit():
    session = Session(transport=_ResponseTransport(_hello_ack_wire(0)), max_frame_payload=64)
    with raises(RuntimeError, match="must be nonzero"):
        session.hello()


def test_session_checks_semantic_payload_length_before_response_decode():
    response = _wire_frame(0x04, b"x" * 17)
    assert len(response) <= _wire_cap(16)
    session = Session(transport=_ResponseTransport(response), max_frame_payload=16)
    with raises(FrameTooLargeError, match="payload exceeds 16"):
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


def check_raw_module_public_methods_reject_non_bytes_without_side_effects(
    method_name,
    argument_name,
    input_kind,
):
    events = []
    transport = FakeWriteTransport()
    session = Session(transport=transport)
    bad_value = _invalid_raw_module_input(input_kind, events)
    values = {"code": b"\x00", "const_pool": b""}
    values[argument_name] = bad_value

    with raises(TypeError) as error:
        getattr(session, method_name)(max_stack=1, **values)

    assert str(error.value) == f"{argument_name} must be bytes or bytearray"
    assert events == []
    if input_kind == "iterator":
        assert next(bad_value) == 0x41
    assert transport.frames == []



def test_raw_module_validates_both_inputs_before_snapshotting():
    with raises(TypeError) as error:
        Session().raw_module(code=bytearray(b"code"), max_stack=1, const_pool=3)

    assert str(error.value) == "const_pool must be bytes or bytearray"



def test_raw_module_reports_code_error_first_when_both_inputs_are_invalid():
    with raises(TypeError) as error:
        Session().raw_module(code=1, max_stack=1, const_pool=memoryview(b"x"))

    assert str(error.value) == "code must be bytes or bytearray"


def test_raw_module_snapshots_hostile_bytes_subclasses_before_native_call():
    events = []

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

    caller_code = HostileBytearray(b"\x10\x20")
    caller_const_pool = HostileBytes(b"\xAA\x55")

    result = Session().module(
        code=caller_code,
        max_stack=2,
        const_pool=caller_const_pool,
    )

    # The module is built from the plain byte values, and none of the hostile
    # subclass hooks ran while the caller's bytes were copied.
    expected = Session().module(
        code=b"\x10\x20",
        max_stack=2,
        const_pool=b"\xAA\x55",
    )
    assert result == expected
    assert events == []
    # Mutating the caller's buffer afterwards cannot change the built module.
    caller_code[0] = 0x99
    assert result == expected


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


@functools.partial(_posix_fd_streams_only, always=True)
def test_bluetooth_stream_is_reused_until_transport_close():
    # Observed through the public transact/write/close methods and the bytes
    # that land in the stream file: a reused stream keeps its file position, a
    # re-opened one starts again at offset 0.
    with tempfile.TemporaryDirectory(prefix="board-vm-stream") as root:
        stream_path = pathlib.Path(root) / "board-vm-stream.bin"
        stream_path.write_bytes(b"\x09\x01\x00\x00")
        transport = BluetoothTransport(
            "btspp://test-board:3",
            backend={"status": "ready", "stream_path": str(stream_path)},
        )

        # Opens the stream, writes at offset 0 and reads the framed reply.
        assert transport.transact(b"\x02", timeout_ms=10) == b"\x01\x00"
        assert stream_path.read_bytes() == b"\x02\x01\x00\x00"

        # Same stream: the write continues at offset 3 instead of offset 0.
        transport.write(b"\x05")
        assert stream_path.read_bytes() == b"\x02\x01\x00\x05"

        # close() drops the stream (and is idempotent); the next write
        # re-opens the file and so lands at offset 0 again.
        transport.close()
        transport.close()
        transport.write(b"\x06")
        assert stream_path.read_bytes() == b"\x06\x01\x00\x05"
        transport.close()



def test_bluetooth_transport_delegates_native_transact_to_rust():
    with MonkeyPatch() as monkeypatch:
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


def test_bluetooth_endpoint_candidates_default_to_host_discovery():
    # Host discovery is the public ``bluetooth_devices()`` function; replace it
    # (a documented export) rather than the native module underneath it.
    with MonkeyPatch() as monkeypatch:
        monkeypatch.setattr(
            board_vm_native_module,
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

        candidates = board_vm_native_module.bluetooth_endpoint_candidates()

        assert board_vm_native_module.bluetooth_devices()[0]["id"] == "esp32-board-vm"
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
    transport = AnsweringBoard()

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
    transport = connection.session().transport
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
    transport = AnsweringBoard()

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
    transport = AnsweringBoard()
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


# ---------------------------------------------------------------------------
# Registration
#
# Plain ``test_*`` functions are collected from this module.  The ``check_*``
# functions take parameters, so each is registered once per case below (they
# used to be pytest-parametrised).  Test ids are ``<prefix>/<check>/<case-id>``.
# ---------------------------------------------------------------------------

TRANSPORT_KINDS = ["tcp", "rfcomm"]
MALFORMED_RESPONSES = [b"\x01\x00", _wire_frame(0x02, b"\x01", corrupt_crc=True)]
STRUCTURAL_MALFORMED = [
    b"garbage",
    b"\x00\x00",
    b"\x02\x00",
    _cobs_frame(bytes((1, 1, 4, 1, 0)) + b"\x80\x00\x00"),
    _cobs_frame(bytes((1, 1, 4, 1, 0)) + b"\x80\x80\x80\x80\x10\x00\x00"),
    _cobs_frame(bytes((1, 1, 4, 1, 0)) + b"\x80\x80\x80\x80\x80\x00\x00"),
]
RAW_MODULE_METHODS = ["raw_module", "module", "upload_raw_module"]
RAW_MODULE_ARGUMENTS = ["code", "const_pool"]
RAW_MODULE_INPUT_KINDS = [
    "integer",
    "boolean",
    "iterable",
    "custom-iterable",
    "iterator",
    "memoryview",
    "bytes-only",
    "class-spoof",
    "class-raises",
]


def register_tests(suite: Suite) -> None:
    """Register every test in this module into ``suite``."""
    prefix = "board-vm-native"
    register_namespace(suite, prefix, globals())

    def table(check, cases, ids):
        name = check.__name__.replace("check_", "test_", 1)
        parametrize(suite, f"{prefix}/{name}", cases, check, ids=ids)

    table(
        check_stream_transport_accepts_delimiter_at_exact_wire_cap,
        TRANSPORT_KINDS,
        TRANSPORT_KINDS,
    )
    table(
        check_stream_transport_deadline_expires_before_first_read,
        TRANSPORT_KINDS,
        TRANSPORT_KINDS,
    )
    deadline_cases = [
        (kind, completed_at, late)
        for kind in TRANSPORT_KINDS
        for completed_at, late in [(0.05, False), (0.2, True)]
    ]
    table(
        check_stream_transport_checks_deadline_after_terminal_delimiter,
        deadline_cases,
        [f"{k}.{'late' if late else 'in-time'}" for k, _, late in deadline_cases],
    )
    table(
        check_session_latches_tcp_after_malformed_response_but_raw_api_returns_it,
        MALFORMED_RESPONSES,
        ["short-frame", "bad-crc"],
    )
    table(
        check_session_latches_rfcomm_after_malformed_response_but_raw_api_returns_it,
        MALFORMED_RESPONSES,
        ["short-frame", "bad-crc"],
    )
    table(
        check_session_structural_decode_still_rejects_malformed_wire_envelopes,
        STRUCTURAL_MALFORMED,
        [f"envelope-{i}" for i in range(len(STRUCTURAL_MALFORMED))],
    )
    table(
        check_session_uses_actual_bytes_storage_for_custom_transport_limits,
        [17, 40],
        ["payload-17", "payload-40"],
    )
    table(
        check_stream_transports_enforce_one_deadline_during_continuous_progress,
        TRANSPORT_KINDS,
        TRANSPORT_KINDS,
    )
    table(
        check_stream_transport_returns_a_valid_maximum_payload_frame,
        TRANSPORT_KINDS,
        TRANSPORT_KINDS,
    )
    table(
        check_stream_transports_enforce_wire_cap,
        TRANSPORT_KINDS,
        TRANSPORT_KINDS,
    )
    timeout_cases = [(kind, reply) for kind in TRANSPORT_KINDS for reply in (None, b"A")]
    table(
        check_stream_transports_timeout_silent_and_partial_peers,
        timeout_cases,
        [f"{k}.{'silent' if r is None else 'partial'}" for k, r in timeout_cases],
    )
    table(
        check_hello_ack_clamps_the_session_payload_limit,
        [(64, 16, 16), (64, 64, 64), (32, 64, 32)],
        ["clamped-down", "equal", "local-smaller"],
    )
    raw_cases = [
        (method, argument, kind)
        for method in RAW_MODULE_METHODS
        for argument in RAW_MODULE_ARGUMENTS
        for kind in RAW_MODULE_INPUT_KINDS
    ]
    table(
        check_raw_module_public_methods_reject_non_bytes_without_side_effects,
        raw_cases,
        [f"{m}.{a}.{k}" for m, a, k in raw_cases],
    )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))

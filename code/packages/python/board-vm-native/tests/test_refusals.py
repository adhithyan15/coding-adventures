"""A call returns only when the board did what it asked (#24272).

Every ``Session`` call that talks to a board is run against a board that
misbehaves at one of its steps, once for each step and each way of
misbehaving.  The call must raise the right kind of error, name the step, and
send nothing further.
"""

from __future__ import annotations

import subprocess

from checks import check
from coding_adventures_test_bootstrap import Suite, raises, register_namespace, run_main
from fake_board import AnsweringBoard, error, hello_ack, parse

import board_vm_native as sdk
from board_vm_native import (
    BoardError,
    FrameBuilder,
    ProtocolError,
    Session,
    TransportError,
    connect,
)

COMMAND_OF = {
    0x01: "hello",
    0x03: "capabilities",
    0x05: "program_begin",
    0x06: "program_chunk",
    0x07: "program_end",
    0x08: "run",
    0x0A: "stop",
    0x0B: "reset_vm",
    0x0C: "store_program",
}
FIRST = {"handshake": True, "query_caps": True}

# Every call that talks to the board, by the name of the method it exercises.
CALLS = [
    ("hello", lambda s: s.hello()),
    ("capabilities", lambda s: s.capabilities()),
    ("board_descriptor", lambda s: s.board_descriptor()),
    ("smoke", lambda s: s.smoke()),
    ("upload", lambda s: s.upload(module_bytes=s.blink_module())),
    ("upload_blink", lambda s: s.upload_blink()),
    ("upload_gpio_read", lambda s: s.upload_gpio_read(pin=13)),
    ("upload_gpio_write", lambda s: s.upload_gpio_write(pin=13, value=True)),
    ("upload_gpio_open", lambda s: s.upload_gpio_open(pin=13)),
    ("upload_gpio_handle_read", lambda s: s.upload_gpio_handle_read()),
    ("upload_gpio_handle_write", lambda s: s.upload_gpio_handle_write(value=True)),
    ("upload_gpio_handle_close", lambda s: s.upload_gpio_handle_close()),
    ("upload_time_now", lambda s: s.upload_time_now()),
    ("upload_time_sleep_ms", lambda s: s.upload_time_sleep_ms(duration_ms=1)),
    ("upload_raw_module", lambda s: s.upload_raw_module(code=b"\x00", max_stack=1)),
    ("store_program", lambda s: s.store_program()),
    ("run", lambda s: s.run()),
    ("stop", lambda s: s.stop()),
    ("reset_vm", lambda s: s.reset_vm()),
    ("blink", lambda s: s.blink(**FIRST)),
    ("gpio_read", lambda s: s.gpio_read(pin=13, **FIRST)),
    ("gpio_write", lambda s: s.gpio_write(pin=13, value=True, **FIRST)),
    ("gpio_high", lambda s: s.gpio_high(pin=13)),
    ("gpio_low", lambda s: s.gpio_low(pin=13)),
    ("gpio_open", lambda s: s.gpio_open(pin=13, **FIRST)),
    ("gpio_handle_read", lambda s: s.gpio_handle_read()),
    ("gpio_handle_write", lambda s: s.gpio_handle_write(value=True)),
    ("gpio_handle_close", lambda s: s.gpio_handle_close()),
    ("time_now", lambda s: s.time_now(**FIRST)),
    ("time_sleep_ms", lambda s: s.time_sleep_ms(1, **FIRST)),
    ("run_command", lambda s: s.run_command("blink 42")),
]
FAULTS = {
    "error": BoardError,
    "wrong_kind": ProtocolError,
    "wrong_request": ProtocolError,
    "nothing": ProtocolError,
    "echo": ProtocolError,
}


def _steps(call) -> list[str]:
    """The commands a call sends to a board that does everything."""
    board = AnsweringBoard()
    call(Session(transport=board))
    return [COMMAND_OF[parse(wire)[0]] for wire in board.frames]


def _fails(call, board, expected):
    try:
        call(Session(transport=board))
    except expected as caught:
        return caught
    raise AssertionError(f"did not raise {expected.__name__}")


def test_the_table_has_every_call_that_talks_to_a_board():
    quiet = {"decode_response", "raw_module", "module", "caps", "sleep_ms"}
    methods = {
        name
        for name in dir(Session)
        if not name.startswith("_") and not name.endswith("_module")
    } | {"upload_raw_module"}
    check(methods - quiet == {name for name, _ in CALLS})


def test_every_fault_at_every_step_of_every_call_raises_and_stops_there():
    for name, call in CALLS:
        steps = _steps(call)
        check(steps, name)
        for index, command in enumerate(steps):
            for fault, expected in FAULTS.items():
                board = AnsweringBoard({index: fault})
                caught = _fails(call, board, expected)
                where = f"{name}, step {index} ({command}), {fault}: {caught}"
                check(len(board.frames) == index + 1, where)
                check(command in str(caught), where)
                if expected is BoardError:
                    check((caught.command, caught.code) == (command, 7), where)


def test_a_faulted_program_is_not_success():
    for name, call in CALLS:
        for index, command in enumerate(_steps(call)):
            if command in {"run", "stop"}:
                caught = _fails(call, AnsweringBoard({index: "faulted"}), BoardError)
                check(caught.command == command, name)
                check(str(caught) == f"Board VM board rejected {command}: program faulted")


def test_an_error_for_an_unreadable_request_is_still_the_boards_answer():
    board = AnsweringBoard({0: lambda _id: error(0, 3, "frame CRC mismatch")})
    check(_fails(Session.hello, board, BoardError).board_message == "frame CRC mismatch")
    # An error naming some other request is not this request's answer.
    board = AnsweringBoard({0: lambda request_id: error(request_id + 5)})
    _fails(Session.hello, board, ProtocolError)


def test_a_reply_that_fails_is_not_learned_from():
    board = AnsweringBoard({0: lambda request_id: hello_ack(request_id + 1, 0)})
    session = Session(transport=board, max_frame_payload=1024)
    with raises(ProtocolError):
        session.hello()
    check(session.effective_payload_limit == 1024)


def test_the_errors_are_the_ruby_sdks_three():
    check(issubclass(ProtocolError, TransportError))
    check(not issubclass(BoardError, TransportError))
    for transport_error in (
        sdk.SerialTransportError,
        sdk.SimTransportError,
        sdk.FrameTooLargeError,
        sdk.UnsupportedTimeoutError,
    ):
        check(issubclass(transport_error, TransportError))


def test_a_session_with_no_transport_sends_nothing_and_says_so():
    session = Session()
    for call in (Session.hello, Session.run, Session.blink):
        try:
            call(session)
        except TransportError as caught:
            check("has no transport" in str(caught))
        else:
            raise AssertionError("a call with no transport succeeded")


def test_a_write_only_transport_is_refused_before_anything_is_written():
    class WriteOnly:
        written = 0

        def write(self, _frame):
            self.written += 1

    board = WriteOnly()
    with raises(TypeError, match="transact"):
        Session(transport=board).blink()
    check(board.written == 0)


def test_a_failed_upload_tool_is_not_a_flash():
    def failed(command, *, cwd=None):
        return subprocess.CompletedProcess(command, 2, stdout="", stderr="no")

    connection = connect(
        "esp32", port="/dev/never-opened", runner=failed, firmware_image="never-read.bin"
    )
    with raises(subprocess.CalledProcessError, match="exit status 2"):
        connection.flash()


class LoggedBoard(AnsweringBoard):
    """An answering board that notes when its port is closed."""

    def __init__(self, faults, port, events):
        super().__init__(faults)
        self.port, self.events, self.closes = port, events, 0

    def close(self):
        super().close()
        self.closes += 1
        self.events.append(f"close {self.port}")


def _tool(events):
    """A runner that notes that it ran, and succeeds."""

    def run(command, *, cwd=None):
        events.append("tool")
        return subprocess.CompletedProcess(command, 0, stdout="", stderr="")

    return run


def test_flash_closes_the_port_first_and_the_next_call_reopens_it():
    ports = SerialPorts()
    connection = connect(
        "esp32",
        port="/dev/never-opened",
        serial_transport=ports,
        runner=_tool(ports.events),
        firmware_image="never-read.bin",
    )
    session = connection.session()
    session.hello()
    connection.flash()
    check(ports.events == ["close /dev/never-opened", "tool"])
    # A session made before the flash follows the connection to the new port.
    session.hello()
    check(len(ports.boards) == 2)
    check(len(ports.boards[1].frames) == 1)


def test_rediscovery_moves_the_connection_to_the_new_port():
    ports = SerialPorts()
    found = sdk.BoardDevice(
        {"port": "/dev/never-new", "board_id": "raspberry-pi-pico", "kind": "runtime"}
    )
    connection = connect(
        "raspberry-pi-pico",
        port="/dev/never-old",
        serial_transport=ports,
        runner=_tool(ports.events),
        firmware_image="never-read.uf2",
        pico_uf2_mount="/never/mounted",
        device_discovery=lambda: [found],
        pico_runtime_port_wait_ms=0,
    )
    session = connection.session()
    session.hello()
    connection.flash()
    session.hello()
    check(ports.events == ["close /dev/never-old", "tool"])
    check(ports.opened == ["/dev/never-old", "/dev/never-new"])


def test_close_closes_the_port_once_and_stops_the_connection():
    ports = SerialPorts()
    with connect("esp32", port="/dev/never-opened", serial_transport=ports) as connection:
        session = connection.session()
        session.hello()
    connection.close()
    check(connection.closed)
    check(ports.boards[0].closes == 1)
    for call in (session.hello, connection.session, connection.flash):
        with raises(TransportError, match="is closed"):
            call()
    check(len(ports.opened) == 1)


def test_an_injected_transport_is_never_closed():
    events = []
    board = LoggedBoard(None, "injected", events)
    with connect(
        "esp32",
        port="/dev/never-opened",
        transport=board,
        runner=_tool(events),
        firmware_image="never-read.bin",
    ) as connection:
        connection.session().hello()
        connection.flash()
        connection.session().hello()
    check(board.closes == 0)
    check(events == ["tool"])


def test_a_failed_smoke_leaves_an_injected_transport_open():
    board = AnsweringBoard({0: "nothing"})
    with raises(ProtocolError, match="no reply"):
        connect("esp32", port="/dev/never-opened", transport=board, smoke=True)
    check(not board.closed)


class SerialPorts:
    """Stands where ``SerialTransport`` does, so that no real port is opened."""

    def __init__(self, faults=None, events=None):
        self.faults = faults
        self.events = [] if events is None else events
        self.opened = []
        self.boards = []

    def __call__(self, port, *, timeout_ms):
        self.opened.append(port)
        self.boards.append(LoggedBoard(self.faults, port, self.events))
        return self.boards[-1]


def test_a_serial_connection_talks_to_the_port_it_was_given():
    # As the Ruby SDK does: port= is enough, one transport serves every
    # session, and nothing is built before it is needed.
    ports = SerialPorts()
    connection = connect("esp32", port="/dev/never-opened", serial_transport=ports)
    check(ports.opened == [])
    connection.session().hello()
    connection.session().hello()
    check(ports.opened == ["/dev/never-opened"])
    check(len(ports.boards[0].frames) == 2)


def test_smoke_over_serial_fails_when_the_board_does_not_answer():
    ports = SerialPorts({0: "nothing"})
    with raises(ProtocolError, match="no reply"):
        connect("esp32", port="/dev/never-opened", smoke=True, serial_transport=ports)
    check(ports.boards[0].closed)


def test_an_error_with_request_id_0_is_the_answer_and_another_id_is_not():
    # A board that could not read the request cannot name it.
    session = Session(transport=AnsweringBoard({0: lambda _id: error(0)}))
    with raises(BoardError, match="refused"):
        session.hello()
    session = Session(transport=AnsweringBoard({0: lambda _id: error(6)}))
    with raises(ProtocolError, match="is for request 6"):
        session.hello()


def test_the_request_id_wraps_past_zero():
    # After 65535 comes 1: the id checked is the one in the frame.
    board = AnsweringBoard()
    session = Session(transport=board, next_request_id=0xFFFF)
    session.hello()
    session.hello()
    check([parse(wire)[1] for wire in board.frames] == [0xFFFF, 1])


# The bytes the firmware's encoder sends for a stored program, which a Rust test
# in board-vm-device holds to this file (#24275).
# Found from the package, not from this file: the negative controls run a copy
# of this file from a temporary directory.
FIRMWARE_REPLIES = (
    sdk.DEFAULT_RUST_WORKSPACE.parents[1] / "fixtures/board-vm/protocol/v1/store-program-reply.tsv"
)


def test_the_firmwares_store_program_reply_is_accepted():
    rows = FIRMWARE_REPLIES.read_text(encoding="utf-8").splitlines()
    [row] = [line for line in rows if line.startswith("STORE_PROGRAM_OK_V1\t")]
    reply = bytes.fromhex(row.split("\t")[-1])
    session = Session(transport=AnsweringBoard({0: lambda _id: reply}))

    result = session.store_program(program_id=1, slot=2)

    check(result.decoded_response["message_type"] == "store_program")
    check(result.decoded_response["request_id"] == 1)


class EchoingLine:
    """A shorted TX and RX: every byte sent comes straight back."""

    def __init__(self):
        self.frames = []

    def transact(self, wire, *, timeout_ms=None):
        self.frames.append(wire)
        return wire


def test_a_line_that_only_echoes_is_never_a_board():
    # The program steps and STORE_PROGRAM share the request's message type, so
    # only the response flag stands between an echo and success.
    for name, call in CALLS:
        line = EchoingLine()
        caught = _fails(call, line, ProtocolError)
        check(len(line.frames) == 1, name)
        check("is not marked as a response" in str(caught), name)


def test_connect_smoke_fails_when_any_step_does():
    for index, fault in ((0, "error"), (1, "error"), (1, "wrong_kind"), (0, "nothing")):
        board = AnsweringBoard({index: fault})
        with raises(FAULTS[fault]):
            connect("esp32", transport=board, port="/dev/never-opened", smoke=True)
        # The caller's transport is the caller's to close.
        check(not board.closed)


def test_a_frame_builder_builds_and_claims_nothing():
    result = FrameBuilder().blink(**FIRST)
    check([r.command for r in result.results] == _steps(lambda s: s.blink(**FIRST)))
    check(result.responses == [None] * len(result.results))
    check(result.frames == _frames(lambda s: s.blink(**FIRST)))
    with raises(sdk.FrameTooLargeError):
        FrameBuilder(max_frame_payload=1).hello()


def _frames(call) -> list[bytes]:
    board = AnsweringBoard()
    call(Session(transport=board))
    return board.frames


def test_a_board_cannot_write_to_the_terminal_through_an_exception():
    hostile = "a\x1b[2J\r\nforged\x9b31m\u202ereversed\u2066"
    board = AnsweringBoard({0: lambda request_id: error(request_id, 7, hostile)})
    caught = _fails(Session.hello, board, BoardError)
    check(caught.board_message == hostile)
    shown = str(caught)
    check(shown.isprintable(), repr(shown))
    check(
        shown.endswith(
        "7 a\\x1b[2J\\r\\nforged\\x9b31m\\u202ereversed\\u2066"
    ), repr(shown)
    )

    board = AnsweringBoard({0: lambda request_id: error(request_id, 7, "x" * 201)})
    caught = _fails(Session.hello, board, BoardError)
    check(str(caught).endswith("7 " + "x" * 200 + "..."))
    check(len(caught.board_message) == 201)


if __name__ == "__main__":
    _suite = Suite()
    register_namespace(_suite, "board-vm-refusals", globals())
    raise SystemExit(run_main(_suite))

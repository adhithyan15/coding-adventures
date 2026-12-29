"""The serial transport (over the real native link and a pseudo-terminal
board) and the program builder."""

import threading
import time

from checks import check
from coding_adventures_test_bootstrap import Suite, raises, register_namespace, run_main
from pty_board import PtyBoard

import board_vm_native as sdk
from board_vm_native import (
    NativeSerialLink,
    Program,
    SerialTransport,
    SerialTransportError,
    Session,
    workloads,
)

# `bvm-bench emit` output (experiments/check_workloads.py regenerates it).
RUST_MODULES = {
    "mix": "42564d310100040062120212014001250012041202400125011478563412250213000125032402140d66190062145f"
    "f36e3c60240140036b60250224022402120d6765250224002402121f676a40022403120161250324036a32ca240010"
    "4002240040042401400424025000",
    "toggle": "42564d31010003002a120212014001250013f40125012400240112016312006840022401120161250124016a32e824"
    "0040040000",
    "pulse": "42564d31010002003112021201400125001205250124001140021364004010240010400213c80040102401120161250124"
    "016a32e0240040040000",
    "edit0": "42564d31010003002a1202120140012500130a0025012400240112016312006840022401120161250124016a32e82400"
    "40040000",
}


def _serial(board: PtyBoard) -> SerialTransport:
    return SerialTransport(
        board.path,
        timeout_ms=600,
        console_prefix="#BVM",
        settle_ms=0,
        pseudo_terminal=True,
    )


class _Rig:
    def __enter__(self):
        self.board = PtyBoard()
        self.transport = _serial(self.board)
        self.session = Session(transport=self.transport, timeout_ms=600)
        return self

    def __exit__(self, *_exc):
        self.transport.close()
        self.board.close()

    def caps(self):
        return self.session.capabilities().decoded_response["kind"]


def _assert_dirt_was_sent(board: PtyBoard, fault: str) -> None:
    check(not board.faults_pending(), "the fault was never used")
    check([name for name, _ in board.emitted] == [fault])
    check(sum(size for _, size in board.emitted) > 0)


def _panics(entry: str, call) -> None:
    """Arm ``entry`` and make ``call``: it must raise, and nothing must abort."""
    sdk.board_vm_native.serial_panic_arm(entry)
    with raises(RuntimeError, match="native_panic"):
        call()


def test_a_native_panic_at_each_serial_entry_raises_and_closes_the_link():
    native = sdk.board_vm_native
    board = PtyBoard()
    options = (board.path, 115_200, 600, "", 0, 1)
    try:
        _panics("open", lambda: native.serial_open(*options))
        _panics("assemble", lambda: native.assemble("halt", 0))
        for entry, call in {
            "transact": lambda handle: native.serial_transact(handle, b"\x00", 600),
            "ping": lambda handle: native.serial_ping(handle, 600),
            "is_open": native.serial_is_open,
            "close": native.serial_close,
        }.items():
            handle = native.serial_open(*options)
            check(native.serial_is_open(handle), entry)
            _panics(entry, lambda: call(handle))
            check(not native.serial_is_open(handle), f"{entry}: still open")
            with raises(RuntimeError, match="closed"):
                native.serial_ping(handle, 600)
            native.serial_close(handle)
        # The process is fine, and so is the next link to the same board.
        handle = native.serial_open(*options)
        native.serial_ping(handle, 600)
        native.serial_close(handle)
    finally:
        board.close()


def test_a_native_panic_through_the_transport_reads_as_closed():
    with _Rig() as rig:
        rig.session.hello()
        sdk.board_vm_native.serial_panic_arm("transact")
        with raises(SerialTransportError, match="native_panic"):
            rig.session.hello()
        check(not rig.transport.is_open())
        rig.transport.close()
        check(rig.session.hello().decoded_response["kind"] == "hello_ack")


def test_a_session_runs_and_ping_drains_the_line():
    with _Rig() as rig:
        check(not rig.transport.is_open())
        check(rig.session.hello().decoded_response["kind"] == "hello_ack")
        check(rig.transport.is_open())
        check(rig.caps() == "caps_report")
        rig.session.upload(module_bytes=workloads.toggle(10).to_module())
        report = rig.session.run(background=False)
        check(report.decoded_response["kind"] == "run_report")
        rig.transport.ping()
        rig.transport.close()
        check(not rig.transport.is_open())
        rig.transport.close()
        with rig.transport as again:
            check(again.is_open())


def test_a_dirty_line_at_start_is_ignored():
    with _Rig() as rig:
        rig.board.inject("dirty", hello=True)
        check(rig.session.hello().decoded_response["kind"] == "hello_ack")
        _assert_dirt_was_sent(rig.board, "dirty")


def test_console_text_between_frames_is_dropped():
    with _Rig() as rig:
        check(rig.caps() == "caps_report")
        rig.board.inject("chatter")
        check(rig.caps() == "caps_report")
        _assert_dirt_was_sent(rig.board, "chatter")


def test_a_stale_answer_is_refused_and_the_next_exchange_is_clean():
    with _Rig() as rig:
        rig.caps()
        rig.board.inject("stale")
        with raises(SerialTransportError, match="answers request"):
            rig.caps()
        check(not rig.transport.is_open())
        check(rig.caps() == "caps_report")


def test_a_flood_of_console_text_cannot_hold_a_request():
    with _Rig() as rig:
        rig.caps()
        rig.board.inject("flood")
        with raises(SerialTransportError):
            rig.caps()
        check(rig.caps() == "caps_report")


def test_a_silent_board_times_out():
    with _Rig() as rig:
        rig.caps()
        rig.board.inject("silent")
        started = time.monotonic()
        with raises(SerialTransportError, match="timed out waiting for Board VM response"):
            rig.caps()
        check(time.monotonic() - started < 5)
        check(rig.caps() == "caps_report")


def test_bytes_that_are_no_frame_are_refused():
    with _Rig() as rig:
        rig.caps()
        rig.board.inject("garbage")
        with raises(SerialTransportError):
            rig.caps()
        check(rig.caps() == "caps_report")


def test_a_write_to_an_unplugged_board_fails():
    with _Rig() as rig:
        rig.caps()
        rig.board.unplug()
        with raises(SerialTransportError):
            rig.caps()


def test_a_board_that_never_answers_says_so_at_start():
    with _Rig() as rig:
        rig.board.mute = True
        with raises(SerialTransportError, match="the board sent nothing"):
            rig.transport.open()
        check(not rig.transport.is_open())


def test_a_missing_port_is_an_open_error():
    with raises(SerialTransportError, match="nonexistent"):
        SerialTransport("/nonexistent/tty", settle_ms=0).transact(b"\x01\x00")


def test_other_threads_run_while_the_board_is_waited_for():
    with _Rig() as rig:
        rig.caps()
        rig.board.inject("silent")
        done = threading.Event()
        ticks = [0]

        def tick():
            while not done.wait(0.01):
                ticks[0] += 1

        ticker = threading.Thread(target=tick)
        ticker.start()
        with raises(SerialTransportError):
            rig.caps()
        done.set()
        ticker.join()
        check(ticks[0] > 10)


def test_the_native_link_refuses_use_before_open():
    link = NativeSerialLink()
    check(not link.is_open())
    with raises(RuntimeError, match="closed"):
        link.ping(10)
    link.close()


def test_native_arguments_are_checked():
    native = sdk.board_vm_native
    with raises(TypeError):
        native.serial_open(1, 115200, 10, "", 0, 0)
    with raises(TypeError):
        native.serial_open("/x", 115200, 10, 1, 0, 0)
    with raises(RuntimeError, match="timeout"):
        native.serial_open("/x", 115200, 0, "", 0, 0)
    with raises(RuntimeError, match="closed"):
        native.serial_ping(99999, 10)
    with raises(TypeError):
        native.serial_transact(1, "text", 10)
    with raises(RuntimeError):
        native.assemble("bogus", 0)
    check(native.serial_is_open(99999) is False)
    check(native.serial_close(99999) is None)


class _FakeLink:
    def __init__(self, fail_on=None):
        self.fail_on = fail_on
        self.calls = []
        self.opened = False

    def _record(self, *call):
        self.calls.append(call)
        if call[0] == self.fail_on:
            raise RuntimeError(f"{call[0]} broke")

    def open(self, *arguments):
        self._record("open", *arguments)
        self.opened = True

    def transact(self, frame, timeout_ms):
        self._record("transact", frame, timeout_ms)
        return b"reply"

    def ping(self, timeout_ms):
        self._record("ping", timeout_ms)

    def is_open(self):
        return self.opened

    def close(self):
        self.opened = False


def test_it_opens_once_and_passes_its_settings():
    link = _FakeLink()
    transport = SerialTransport("p", baud_rate=9600, timeout_ms=7, link=link)
    check(transport.transact(b"a") == b"reply")
    check(transport.transact(b"b", timeout_ms=8.5) == b"reply")
    transport.ping(3)
    check(transport.is_open())
    check(
        link.calls == [
            ("open", "p", 9600, 7, "", 2000, False),
            ("transact", b"a", 7),
            ("transact", b"b", 9),
            ("ping", 3),
        ]
    )


def test_every_link_failure_is_a_transport_error():
    for name in ("open", "transact", "ping"):
        transport = SerialTransport("p", link=_FakeLink(fail_on=name))
        with raises(SerialTransportError, match=f"{name} broke"):
            transport.ping() if name == "ping" else transport.transact(b"a")


def test_the_workloads_are_the_rust_hosts_bytes():
    ours = {
        "mix": workloads.mix(),
        "toggle": workloads.toggle(),
        "pulse": workloads.pulse(),
        "edit0": workloads.toggle(workloads.edit_count(0)),
    }
    for name, program in ours.items():
        check(program.to_module().hex() == RUST_MODULES[name], name)
    # Control: one more write is a different module.
    check(workloads.toggle(11).to_module().hex() != RUST_MODULES["edit0"])


def test_each_statement_writes_its_words():
    p = Program()
    pin = p.gpio_open(13, "input_pulldown")
    x = p.var(3)
    y = p.var(70_000)
    p.set(x, ((x - 1) | y ^ 2) << 1)
    p.set(x, x + (y < 300).to_u32())
    p.set(x, (x * 2 >> 1 & 3) == 0)
    p.write(pin, p.read(pin))
    check(
        p.finish().assembly == (
            "push_u8:13 push_u8:3 call:gpio_open local_set:0 push_u8:3 local_set:1 "
            "push_u32:70000 local_set:2 "
            "local_get:1 push_u8:1 sub_u32 local_get:2 push_u8:2 xor_u32 or_u32 push_u8:1 shl_u32 local_set:1 "
            "local_get:1 local_get:2 push_u16:300 lt_u32 bool_to_u32 add_u32 local_set:1 "
            "local_get:1 push_u8:2 mul_u32 push_u8:1 shr_u32 push_u8:3 and_u32 push_u8:0 eq_u32 local_set:1 "
            "local_get:0 local_get:0 call:gpio_read call:gpio_write halt"
        )
    )
    q = Program()
    q.var(5, width="u16")
    q.return_value(True)
    check(q.assembly == "push_u16:5 local_set:0 push_true return_top")


def test_mistakes_are_refused_where_they_are_made():
    def repeat(p, *args, **kwargs):
        with p.repeat(*args, **kwargs):
            pass

    mistakes = [
        lambda p: p.gpio_open(256),
        lambda p: p.gpio_open(True),
        lambda p: p.gpio_open(1, "sideways"),
        lambda p: p.sleep_ms(-1),
        lambda p: p.sleep_ms(1.5),
        lambda p: repeat(p, 0),
        lambda p: repeat(p, 256, counter="u8"),
        lambda p: repeat(p, 1, counter="u64"),
        lambda p: p.var(-1),
        lambda p: p.var(1 << 16, width="u16"),
        lambda p: [p.var(0) for _ in range(9)],
        lambda p: (p.return_value(1), p.sleep_ms(1)),
    ]
    for mistake in mistakes:
        with raises(ValueError):
            mistake(Program())
    value = Program().var(1)
    with raises(TypeError):
        _ = value != 1
    with raises(TypeError):
        bool(value == 1)


def test_the_assembler_is_injected_and_rust_refuses_too_little_stack():
    class Assembler:
        def assemble(self, words, stack):
            return words, stack

    check(Program().to_module(Assembler()) == ("halt", 0))
    short = Program(max_stack=1)
    short.write(short.gpio_open(1), True)
    with raises(RuntimeError, match="stack"):
        short.to_module()


if __name__ == "__main__":
    _suite = Suite()
    register_namespace(_suite, "board-vm-serial", globals())
    raise SystemExit(run_main(_suite))

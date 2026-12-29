"""The panic net: every exported function raises, and none aborts (#24263).

A panic that unwinds into CPython's C ABI kills the interpreter.  The
extension wraps every function where its method table is built
(``src/net.rs``).  Each wrapper trips the panic probe under the function's own
exported name, so arming that name makes exactly that function panic.  The
tests here go through *every* function the module exports, so a new one that
is not netted fails them: it does not raise ``native_panic`` when armed.

The probe exists only in a ``panic-probe`` build, which is what the BUILD
tests; ``check_release.py`` shows a release library has none.
"""

import re
import threading
from pathlib import Path

import board_vm_native as sdk
from board_vm_native import board_vm_native as native
from checks import check
from coding_adventures_test_bootstrap import Suite, register_namespace, run_main

# Found through the package under test, not this file: ``check_controls.py``
# runs a copy of the suite from a temporary directory.
SOURCES = Path(sdk.__file__).resolve().parent.parent
# The module's init function is the one C entry point Python does not reach
# through the method table; its body runs in `net::run`.
ALLOWED_C_FUNCTIONS = {"PyInit_board_vm_native"}


def _exported() -> list:
    return sorted(
        name
        for name, value in vars(native).items()
        if callable(value) and not name.startswith("__")
    )


def _unnetted(names, arm_as=lambda name: name) -> list:
    """Arm and call each function; return those that did not raise the panic."""
    failed = []
    for name in names:
        function = getattr(native, name)
        native.serial_panic_arm(arm_as(name))
        try:
            function()
        except RuntimeError as error:
            if str(error).startswith(f"native_panic: {name} panicked: panic probe at"):
                continue
        except (TypeError, ValueError):
            pass
        failed.append(name)
    native.serial_panic_arm("")
    return failed


def _raises_panic(name: str, call) -> None:
    native.serial_panic_arm(name)
    try:
        call()
    except RuntimeError as error:
        check(str(error).startswith("native_panic: "), str(error))
        check(str(error).isprintable(), "the message is not escaped")
    else:
        check(False, f"{name} did not raise")


def _sources() -> dict:
    return {
        path.name: path.read_text(encoding="utf-8") for path in SOURCES.glob("*.rs")
    }


def _around_the_net(sources: dict) -> list:
    """Source that makes a Python-callable function without ``net.rs``."""
    found = []
    for name, text in sorted(sources.items()):
        if name == "net.rs":
            continue
        code = re.sub(r"//[^\n]*", "", text)
        for match in re.finditer(r'extern\s+"[^"]*"\s+fn\s+(\w+)', code):
            if match[1] not in ALLOWED_C_FUNCTIONS:
                found.append(f"{name}: extern fn {match[1]}")
        for _ in re.finditer(r"\bPyMethodDef\s*\{", code):
            found.append(f"{name}: a PyMethodDef literal")
    return found


class TestPanicNet:
    def test_every_exported_function_turns_a_panic_into_an_error(self):
        names = _exported()
        # The controls: the enumeration sees the module's families.
        for expected in (
            "hello_wire",
            "decode_response",
            "bluetooth_transact",
            "discover_devices",
            "serial_open",
            "assemble",
            "sim_open",
        ):
            check(expected in names, f"{expected} is not enumerated")
        check(len(names) >= 45, len(names))
        failed = _unnetted(names)
        check(failed == [], failed)
        # The interpreter lives and the module works.
        check(native.caps_query_wire(1)["frame"])
        check(native.detect_target("pico") is not None)

    def test_the_enumeration_refuses_a_function_that_does_not_panic(self):
        # The negative control: with the probe armed under another name the
        # function returns normally, as one outside the net would.
        check(_unnetted(["known_targets"], lambda name: "nothing") == ["known_targets"])

    def test_framing_and_decode_response_raise_and_then_work(self):
        handle = native.sim_open("sim://")
        request = native.hello_wire(1, "net-test", 7)["frame"]
        response = native.sim_transact(handle, request)
        _raises_panic("hello_wire", lambda: native.hello_wire(1, "net-test", 7))
        _raises_panic("decode_response", lambda: native.decode_response(response))
        check(native.hello_wire(1, "net-test", 7)["frame"] == request)
        check(native.decode_response(response)["kind"] == "hello_ack")
        native.sim_close(handle)

    def test_a_panic_at_open_is_not_reported_as_a_bad_argument(self):
        native.serial_panic_arm("sim_open")
        try:
            sdk.SimTransport("sim://")
        except RuntimeError as error:
            check(str(error).startswith("native_panic: sim_open panicked"), str(error))
        else:
            check(False, "no error")
        # The control: a refused endpoint is still a bad argument.
        try:
            sdk.SimTransport("sim://board nowhere")
        except ValueError:
            pass
        else:
            check(False, "no error")

    def test_a_panic_while_the_interpreter_lock_is_released_takes_it_back(self):
        _raises_panic("without_gil", lambda: native.sim_open("sim://"))
        # The lock is held again: Python code and other threads still run.
        ran = []
        worker = threading.Thread(target=lambda: ran.append(native.sim_open("sim://")))
        worker.start()
        worker.join(timeout=30)
        check(len(ran) == 1, ran)
        native.sim_close(ran[0])

    def test_no_function_is_made_outside_the_net(self):
        # The control: there is source to read.
        check({"lib.rs", "net.rs", "serial_link.rs", "sim_link.rs"} <= set(_sources()))
        check(_around_the_net(_sources()) == [], _around_the_net(_sources()))

    def test_the_bridge_has_no_c_function_of_its_own(self):
        # python-bridge only declares CPython's API: no finaliser or callback
        # of its own that a panic could unwind out of.  Python's side of an
        # open link is an integer, with no dealloc.
        bridge = SOURCES.parents[2] / "rust" / "python-bridge" / "src" / "lib.rs"
        code = re.sub(r"//[^\n]*", "", bridge.read_text(encoding="utf-8"))
        check("PyModule_Create2" in code, "not the bridge")
        check(not re.findall(r'extern\s+"[^"]*"\s+fn\s+\w+', code))

    def test_the_source_check_sees_a_function_made_outside_the_net(self):
        sources = _sources()
        sources["lib.rs"] += (
            '\nunsafe extern "C" fn py_rogue() {}\n'
            "static ROGUE: PyMethodDef = PyMethodDef { };\n"
        )
        check(
            _around_the_net(sources)
            == ["lib.rs: extern fn py_rogue", "lib.rs: a PyMethodDef literal"],
            _around_the_net(sources),
        )


if __name__ == "__main__":
    _suite = Suite()
    register_namespace(_suite, "board-vm-net", globals())
    raise SystemExit(run_main(_suite))

"""``RESET_VM`` end to end, on ``sim://``: the shared rows every SDK runs.

A program opens D13 and keeps it.  The reset releases it, so a new program can
open it.  A close that fails once is made good by the board's fault-stop hook;
one that fails in the hook too is reported, and the VM is reset all the same
(BVM22, "When release fails").
"""

from __future__ import annotations

from checks import check
from coding_adventures_test_bootstrap import Suite, raises, register_namespace, run_main

import board_vm_native as sdk
from board_vm_native import BoardError, connect

ROWS = sdk.DEFAULT_RUST_WORKSPACE.parents[1] / "fixtures/board-vm/reset-vm/sim.tsv"


def rows():
    lines = ROWS.read_text(encoding="utf-8").splitlines()
    check(lines[0] == "# bvm-reset-vm-v2", lines[0])
    kept = [line.split("\t") for line in lines if line and not line.startswith("#")]
    check(kept[0] == ["id", "scenario", "closes", "reply"], kept[0])
    return kept[1:]


# gpio.open(13, output), then return the handle.  Unlike ``upload_gpio_open``
# it leaves nothing on the VM stack, so it can be run again.
OPEN_D13 = bytes([0x12, 13, 0x12, 1, 0x40, 1, 0x50])


def run_keeping(session):
    """Run the uploaded program, releasing nothing first, and keep D13 open."""
    return session.run(reset_vm=False, keep_handles=True, background=False)


def open_and_keep(session):
    session.upload(module_bytes=session.raw_module(code=OPEN_D13, max_stack=2))
    run_keeping(session)


def test_without_a_reset_the_kept_pin_is_in_the_way():
    # The control: what RESET_VM is being asked to undo.
    with connect(endpoint="sim://board esp32") as connection:
        session = connection.session()
        open_and_keep(session)
        with raises(BoardError, match="resource busy while kept handles"):
            run_keeping(session)


def test_a_run_refused_for_its_stack_depth_says_so():
    # upload_gpio_open leaves the handle on the stack as well as returning it.
    with connect(endpoint="sim://board esp32") as connection:
        session = connection.session()
        session.upload_gpio_open(pin=13, mode="output")
        run_keeping(session)
        with raises(BoardError, match="entry stack depth 1, expected 0"):
            run_keeping(session)


def test_a_reset_releases_what_a_program_kept_open():
    check(len(rows()) == 3)
    for name, scenario, closes, reply in rows():
        with connect(endpoint="sim://" + scenario.replace("|", "\n")) as connection:
            session = connection.session()
            open_and_keep(session)
            events = connection.transport.events().listed
            check(events == ("gpio_open:13:output",), f"{name}: {events}")

            if reply == "ok":
                session.reset_vm()
            else:
                with raises(BoardError, match=reply):
                    session.reset_vm()
            events = connection.transport.events().listed
            seen = ";".join(e for e in events if e.startswith("gpio_close"))
            check(seen == closes, f"{name}: {events}")

            # A new program can open it, whatever the reset had to report.
            # ``events()`` drains: these are only the events since the reset.
            open_and_keep(session)
            events = connection.transport.events().listed
            check(events.count("gpio_open:13:output") == 1, f"{name}: {events}")


if __name__ == "__main__":
    _suite = Suite()
    register_namespace(_suite, "board-vm-reset-vm", globals())
    raise SystemExit(run_main(_suite))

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
    kept = [line.split("\t") for line in lines if line and not line.startswith("#")]
    check(kept[0] == ["id", "scenario", "closed", "reply"], kept[0])
    return kept[1:]


def run_keeping(session):
    """Run the uploaded program, releasing nothing first, and keep D13 open."""
    return session.run(reset_vm=False, keep_handles=True, background=False)


def test_a_reset_releases_what_a_program_kept_open():
    check(len(rows()) == 3)
    for name, scenario, closed, reply in rows():
        with connect(endpoint="sim://" + scenario.replace("|", "\n")) as connection:
            session = connection.session()
            session.upload_gpio_open(pin=13, mode="output")
            run_keeping(session)
            # Held: running it again cannot open the pin.
            with raises(BoardError):
                run_keeping(session)
            connection.transport.events()

            if reply == "ok":
                session.reset_vm()
            else:
                with raises(BoardError, match=reply):
                    session.reset_vm()
            events = connection.transport.events().listed
            check(("gpio_close:13" in events) == (closed == "yes"), f"{name}: {events}")

            # A new program can open it, whatever the reset had to report.
            session.upload_gpio_open(pin=13, mode="output")
            check(run_keeping(session) is not None, name)
            events = connection.transport.events().listed
            check("gpio_open:13:output" in events, f"{name}: {events}")


if __name__ == "__main__":
    _suite = Suite()
    register_namespace(_suite, "board-vm-reset-vm", globals())
    raise SystemExit(run_main(_suite))

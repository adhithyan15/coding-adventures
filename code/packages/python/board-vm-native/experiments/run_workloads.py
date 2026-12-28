"""Ten sessions on a real board, each running mix, toggle and pulse in the
foreground and checking every report.

    PYTHONPATH=src python3 experiments/run_workloads.py <board> <port> <baud> [sessions]

``board`` is esp32_devkit_v1, raspberry_pi_pico or uno_r4_wifi (printed, and
used only as a label).  Exits 1 if any session is wrong.  Nothing is retried.
"""

import sys
import time

from board_vm_native import SerialTransport, SerialTransportError, Session, workloads

board, port, baud = sys.argv[1], sys.argv[2], int(sys.argv[3])
sessions = int(sys.argv[4]) if len(sys.argv) > 4 else 10
sys.stdout.reconfigure(line_buffering=True)

programs = {"mix": workloads.mix(), "toggle": workloads.toggle(), "pulse": workloads.pulse()}
# Instructions a halted run executes, from the Rust VM for toggle; for the
# others every later session must match the first.
expected_instructions = {"toggle": 9 + 14 * workloads.TOGGLE_WRITES}
expected_returns = {"mix": [991_168_396], "toggle": [], "pulse": []}


def payload(result, kind):
    decoded = result.decoded_response
    if decoded is None or decoded["kind"] != kind:
        raise SerialTransportError(f"expected {kind}, got {decoded}")
    return decoded["payload"]


correct = 0
for number in range(1, sessions + 1):
    transport = SerialTransport(port, baud_rate=baud, timeout_ms=5_000, console_prefix="#BVM")
    try:
        session = Session(transport=transport, timeout_ms=5_000)
        hello = payload(session.hello(), "hello_ack")
        capabilities = session.capabilities()
        payload(capabilities, "caps_report")
        if number == 1:
            print(f"board: {board}")
            print(f"hello: {hello['board_name']} / {hello['runtime_name']}")
            print(f"caps: {' '.join(capabilities.board_descriptor.capability_names)}")
        wrong = 0
        for name, program in programs.items():
            module = program.to_module()
            uploaded = session.upload(module_bytes=module)
            if any(r.decoded_response["kind"] == "error" for r in uploaded.results):
                raise SerialTransportError(f"upload of {name} was refused")
            started = time.monotonic()
            report = payload(
                session.run(background=False, instruction_budget=10_000_000), "run_report"
            )
            host_ms = round((time.monotonic() - started) * 1000)
            transport.ping()
            returns = [value["value"] for value in report["returns"]]
            expected_instructions.setdefault(name, report["instructions_executed"])
            ok = (
                report["status"] == "halted"
                and returns == expected_returns[name]
                and report["instructions_executed"] == expected_instructions[name]
                and report["stack_depth"] == 0
                and report["open_handles"] == 0
            )
            wrong += not ok
            print(
                f"session {number} {name}: bytes={len(module)} status={report['status']} "
                f"returns={returns} instructions={report['instructions_executed']} "
                f"stack={report['stack_depth']} handles={report['open_handles']} "
                f"elapsed_ms={report['elapsed_ms']} host_ms={host_ms} ok={str(ok).lower()}"
            )
        correct += wrong == 0
    except SerialTransportError as error:
        print(f"session {number}: FAILED {error}")
    finally:
        transport.close()
print(f"sessions correct: {correct}/{sessions}")
sys.exit(0 if correct == sessions else 1)

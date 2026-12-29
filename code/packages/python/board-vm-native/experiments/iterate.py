"""The BVM20 live iteration-latency run, driven from Python.

    PYTHONPATH=src python3 experiments/iterate.py <board> <port> <baud> <out.csv> [edits]

For edit e = 0..9: build ``toggle`` with 10 + 2e writes, upload it, run it in
the foreground, check the report.  One CSV row per edit in the columns of the
Rust host's iterate-live.csv:

* assemble_us: the builder in Python plus the Rust assembler
* upload_us: PROGRAM_BEGIN, PROGRAM_CHUNK, PROGRAM_END
* run_us: RUN, then PING.  The benchmark firmware prints its trace after the
  run report; the ping is answered only once that is out, so the trace is
  received inside this edit, as the Rust host also waits for it
* total_us: from "the edit is saved" to the end of run_us

trace_ok differs from the Rust host's: Python never sees the trace, so it means
the run report is right.
"""

import sys
import time

from board_vm_native import SerialTransport, Session, workloads

_board, port, baud, out = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
edits = int(sys.argv[5]) if len(sys.argv) > 5 else 10


def microseconds():
    return time.monotonic_ns() // 1000


wrong = 0
transport = SerialTransport(port, baud_rate=baud, timeout_ms=5_000, console_prefix="#BVM")
# A result file is evidence: "x" refuses to write over one.
with transport, open(out, "x", encoding="ascii") as csv:
    session = Session(transport=transport, timeout_ms=5_000)
    session.hello()
    print("edit,module_bytes,assemble_us,upload_us,run_us,total_us,trace_ok", file=csv)
    for edit in range(edits):
        count = workloads.edit_count(edit)
        t0 = microseconds()
        module = workloads.toggle(count).to_module()
        t1 = microseconds()
        session.upload(module_bytes=module)
        t2 = microseconds()
        decoded = session.run(background=False, instruction_budget=10_000_000).decoded_response
        transport.ping()
        t3 = microseconds()
        report = decoded["payload"]
        ok = (
            decoded["kind"] == "run_report"
            and report["status"] == "halted"
            and report["instructions_executed"] == 9 + 14 * count
            and report["stack_depth"] == 0
            and report["open_handles"] == 0
        )
        wrong += not ok
        print(
            f"{edit},{len(module)},{t1 - t0},{t2 - t1},{t3 - t2},{t3 - t0},{str(ok).lower()}",
            file=csv,
            flush=True,
        )
print(f"iterate: {edits} edits, {wrong} wrong; wrote {out}")
sys.exit(1 if wrong else 0)

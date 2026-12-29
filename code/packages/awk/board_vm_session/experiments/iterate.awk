# iterate.awk -- the BVM20 live iteration-latency runs, driven from AWK.
#
#   awk -v bvm_command=... -v bvm_tmpdir=... -v bvm_port=/dev/... \
#       -v out=iterate-live.csv -f src/bvm.awk \
#       -f experiments/workloads.awk -f experiments/iterate.awk
#
# For edit e = 0..9: build `toggle` with 10 + 2e writes, upload it, run it in
# the foreground, check the report. One CSV row per edit in the columns of
# the Rust host's iterate-live.csv (analyze.py reads total_us and trace_ok):
#
#   assemble_us  building the assembly text in AWK (Rust turns it into
#                bytecode during the upload request)
#   upload_us    the upload request
#   run_us       the run request, then a ping. On the bench firmware the board
#                prints its trace after the RUN report; the ping is answered
#                only once that is out, so the trace is received (and dropped
#                by --console-prefix) inside this edit, as the Rust host also
#                waits for it
#   total_us     from "the edit is saved" to the end of run_us
#
# trace_ok differs from the Rust host's: AWK never sees the trace, so it means
# the run report is right (halted, the expected instruction count, nothing
# left open or on the stack).
#
# Other variables: bvm_endpoint, bvm_baud, bvm_console_prefix,
# bvm_timeout_ms, edits (10).

function fail(message) {
    print "iterate: " message > "/dev/stderr"
    bvm_close()
    exit 1
}

BEGIN {
    config["command"] = bvm_command
    config["tmpdir"] = bvm_tmpdir
    if (bvm_port != "") {
        config["port"] = bvm_port
    } else {
        config["endpoint"] = bvm_endpoint
    }
    if (bvm_baud != "") {
        config["baud"] = bvm_baud
    }
    if (bvm_console_prefix != "") {
        config["console_prefix"] = bvm_console_prefix
    }
    config["timeout_ms"] = (bvm_timeout_ms == "") ? 5000 : bvm_timeout_ms
    if (edits == "") {
        edits = 10
    }
    if (out == "") {
        fail("name the CSV with -v out=FILE")
    }
    # A result file is evidence: never write over one.
    if ((getline line < out) >= 0) {
        fail(out " already exists")
    }
    close(out)

    bvm_check(bvm_open(config))
    print "edit,module_bytes,assemble_us,upload_us,run_us,total_us,trace_ok" > out
    wrong = 0
    for (e = 0; e < edits; e++) {
        count = edit_count(e)
        bvm_check(t0 = bvm_clock())
        asm = toggle_asm(count)
        bvm_check(t1 = bvm_clock())
        bvm_check(bvm_upload_asm(1, asm))
        bytes = bvm_field("bytes")
        bvm_check(t2 = bvm_clock())
        bvm_check(bvm_run(1, 10000000, "foreground"))
        ok = bvm_field("status") == "halted" && \
            bvm_field("instructions") + 0 == toggle_instructions(count) && \
            bvm_field("stack_depth") + 0 == 0 && bvm_field("open_handles") + 0 == 0
        bvm_check(bvm_ping())
        bvm_check(t3 = bvm_clock())
        if (!ok) {
            wrong++
        }
        printf "%d,%d,%.0f,%.0f,%.0f,%.0f,%s\n", e, bytes, t1 - t0, t2 - t1, \
            t3 - t2, t3 - t0, ok ? "true" : "false" > out
        fflush(out)
    }
    close(out)
    bvm_check(bvm_close())
    print "iterate: " edits " edits, " wrong " wrong; wrote " out
    exit (wrong > 0)
}

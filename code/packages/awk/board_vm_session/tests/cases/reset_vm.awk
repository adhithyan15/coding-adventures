# RESET_VM end to end (#24250): a program that holds D13, then the reset,
# then a new program that opens it.  The rows are the ones every SDK runs.

# The events of the last reply, between semicolons, so one can be searched for.
function events() {
    return ";" (("events" in BVM_REPLY) ? BVM_REPLY["events"] : "") ";"
}

function row(id, scenario, closes, reply, module,    config, path, lines, count, i, seen) {
    path = work "/" id
    print session > path
    count = split(scenario, lines, "|")
    for (i = 1; i <= count; i++) {
        print lines[i] > path
    }
    close(path)
    config["command"] = here "/scenario_session.sh"
    config["tmpdir"] = tmp; config["board"] = path
    check(bvm_open(config), id ": open")

    # An endless blink, run in the background: it holds D13.
    check(bvm_upload_hex(1, module), id ": upload")
    check(bvm_run(1, 1), id ": run")
    is(bvm_field("status"), "running", id ": holds the pin")
    check(events() ~ /;gpio_open:13:output;/, id ": opened")

    if (reply == "ok") {
        check(bvm_reset(), id ": reset")
    } else {
        check(!bvm_reset(), id ": the reset reports")
        is(BVM_ERROR_KIND, "board", id ": kind")
        check(index(BVM_ERROR, reply) > 0, id ": " reply)
    }
    count = split(events(), lines, ";")
    for (i = 1; i <= count; i++) {
        if (lines[i] ~ /^gpio_close/) {
            seen = seen (seen == "" ? "" : ";") lines[i]
        }
    }
    is(seen, closes, id ": closes")

    # A new program can open it, whatever the reset had to report.
    check(bvm_upload_hex(1, module), id ": upload again")
    check(bvm_run(1, 1), id ": run again")
    check(events() ~ /;gpio_open:13:output;/, id ": opened again")
    check(bvm_close(), id ": close")
}

BEGIN {
    fixtures = here "/../../../../fixtures/board-vm"
    while ((getline line < (fixtures "/sim-background-blink.txt")) > 0) {
        if (line ~ /^module /) {
            module = substr(line, 8)
        }
    }
    getline line < (fixtures "/reset-vm/sim.tsv")
    is(line, "# bvm-reset-vm-v2", "the fixture's version")
    while ((getline line < (fixtures "/reset-vm/sim.tsv")) > 0) {
        if (line !~ /^(#|id\t)/ && split(line, f, "\t") == 4) {
            rows++
            row(f[1], f[2], f[3], f[4], module)
        }
    }
    is(rows, 3, "three shared rows")

    # gpio.handle_read is written to take a handle an earlier run left.
    delete config["board"]; config["command"] = session; config["tmpdir"] = tmp
    config["endpoint"] = "sim://"
    check(bvm_open(config), "open")
    check(bvm_upload_hex(1, "42564d3101040200042040035000"), "upload the reader")
    check(!bvm_run(1, 10, "foreground"), "refused")
    check(index(BVM_ERROR, "entry stack depth 0, expected 1") > 0, "the depths are named")
    check(bvm_close(), "close")
    check(tmp_is_empty(), "tidy")
    done()
}

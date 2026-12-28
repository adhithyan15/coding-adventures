# check_workloads.awk -- are the AWK programs the Rust host's programs?
#
# `dir` holds edit0.bvm .. edit9.bvm, written by the bench's own `bvm-bench
# emit`. For each edit this uploads the AWK assembly and the Rust module to
# the same session and requires the same size and CRC32 (the module's bytes),
# and the same run report and pin events from the simulator.
#
# Variables: bvm_command, bvm_tmpdir, dir, edits (10), skew (added to the AWK
# count; used by the tests as a negative control).

function fail(message) {
    print "check_workloads: " message > "/dev/stderr"
    bvm_close()
    exit 1
}

function module_hex(path,    command, line, hex) {
    command = "od -An -v -tx1 " bvm__quote(path)
    hex = ""
    while ((command | getline line) > 0) {
        gsub(/[ \t]/, "", line)
        hex = hex line
    }
    close(command)
    if (hex == "") {
        fail("cannot read " path)
    }
    return hex
}

function summary() {
    bvm_check(bvm_run(1, 10000000, "foreground"))
    return bvm_field("status") " " bvm_field("instructions") " " bvm_field("events")
}

BEGIN {
    config["command"] = bvm_command
    config["tmpdir"] = bvm_tmpdir
    config["endpoint"] = "sim://"
    if (edits == "") {
        edits = 10
    }
    bvm_check(bvm_open(config))
    for (e = 0; e < edits; e++) {
        bvm_check(bvm_upload_asm(1, toggle_asm(edit_count(e) + skew)))
        mine = bvm_field("bytes") " " bvm_field("crc32")
        my_run = summary()
        bvm_check(bvm_upload_hex(1, module_hex(dir "/edit" e ".bvm")))
        theirs = bvm_field("bytes") " " bvm_field("crc32")
        their_run = summary()
        if (mine != theirs) {
            fail("edit " e ": module differs: awk " mine ", rust " theirs)
        }
        split(their_run, part, " ")
        if (my_run != their_run || part[1] != "halted" || \
            part[2] + 0 != toggle_instructions(edit_count(e))) {
            fail("edit " e ": runs differ or are wrong: " my_run " / " their_run)
        }
        print "edit " e ": module " mine ", instructions " part[2] ": same"
    }
    bvm_check(bvm_close())
}

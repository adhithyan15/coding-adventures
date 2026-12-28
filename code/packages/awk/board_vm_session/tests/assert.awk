# assert.awk -- the smallest test helpers that will do. AWK has no test
# framework; a case is a BEGIN block that calls these and ends with done().

function check(condition, label) {
    CHECKS++
    if (!condition) {
        FAILURES++
        print "  FAIL: " label " (error: " BVM_ERROR_KIND " " BVM_ERROR ")"
    }
}

function is(actual, expected, label) {
    check(actual "" == expected "", label ": expected '" expected "', got '" actual "'")
}

function done() {
    if (CHECKS == 0) {
        print "  FAIL: no checks ran"
        exit 1
    }
    print "  " CHECKS " checks, " FAILURES + 0 " failed"
    exit (FAILURES > 0)
}

# Start a session with the fake, following `script` (lines joined by "\n").
# `watchdog` seconds, if not empty.
function open_fake(script, watchdog,    config, path) {
    SCRIPTS++
    path = work "/script" SCRIPTS
    print script > path
    close(path)
    config["command"] = fake
    config["tmpdir"] = tmp
    config["board"] = path
    if (watchdog != "") {
        config["watchdog_s"] = watchdog
    }
    FAKE_LOG = path ".log"
    return bvm_open(config)
}

# The requests the fake saw, joined by "|".
function fake_saw(    line, all) {
    all = ""
    while ((getline line < FAKE_LOG) > 0) {
        all = all (all == "" ? "" : "|") line
    }
    close(FAKE_LOG)
    return all
}

# Is the temp directory empty again?
function tmp_is_empty(    command, line, count) {
    command = "ls -A " bvm__quote(tmp)
    count = 0
    while ((command | getline line) > 0) {
        count++
    }
    close(command)
    return count == 0
}

function banner() {
    return "ok session version=1 connection=fake board=fake runtime=fake max_frame_payload=256"
}

function run_line(id, status) {
    return "ok run program_id=" id " status=" status " instructions=3 elapsed_ms=0 " \
        "stack_depth=0 open_handles=0 returns="
}

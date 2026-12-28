# bvm.awk -- drive a Board VM board from POSIX AWK.
#
# AWK cannot load native code: it has no extension interface at all. What it
# can do is start programs and read and write files. So the host side of
# Board VM runs as a program, `board-vm-session` (Rust), and this file talks
# to it one text line at a time (code/specs/BVM04h):
#
#                  print > in            stdin
#     your.awk ------------------> FIFO ---------> board-vm-session ---> board
#     your.awk <------------------ FIFO <--------- stdout
#                  getline < out
#
# There is one VM. Nothing here encodes bytecode, validates a program or
# interprets one; the builder at the bottom only writes assembly words.
#
# Use it with   awk -f bvm.awk -f your_program.awk
#
# Naming. AWK has one global namespace, so everything here starts with `bvm_`
# (public functions), `bvm__` (private ones), `BVM_` (public variables) or
# `BVM__` (private state).
#
# Errors. AWK has no exceptions. A function that fails returns 0 (or "") and
# sets BVM_ERROR and BVM_ERROR_KIND. `bvm_check(ok)` turns that into an exit.
# AWK silently creates a variable for any misspelled name, so: options are
# checked against a list, reply fields are read with `bvm_field` which refuses
# a name that is not there, and tests/lint.awk refuses undefined `bvm_` calls
# (AWK itself only complains when the call is reached).

# ---------------------------------------------------------------------------
# Errors
# ---------------------------------------------------------------------------

function bvm__fail(kind, message) {
    BVM_ERROR_KIND = kind
    BVM_ERROR = message
    # A wrong call is a bug in the program, so say it even if nobody asks.
    if (kind == "usage") {
        print "bvm: usage: " message > "/dev/stderr"
    }
    return 0
}

function bvm__ok() {
    BVM_ERROR_KIND = ""
    BVM_ERROR = ""
    return 1
}

# bvm_check(ok): stop the program if the last call failed.
function bvm_check(ok) {
    if (ok == 0 || ok == "") {
        print "bvm: " BVM_ERROR_KIND ": " BVM_ERROR > "/dev/stderr"
        bvm_close()
        exit 1
    }
    return ok
}

# ---------------------------------------------------------------------------
# The shell
# ---------------------------------------------------------------------------

# Quote one word for `sh`. Inside single quotes every byte is literal; a
# single quote itself is written '\'' (close, escaped quote, reopen). Every
# value that reaches system() or a command pipe goes through here.
function bvm__quote(text,    i, c, out) {
    out = "'"
    for (i = 1; i <= length(text); i++) {
        c = substr(text, i, 1)
        if (c == "'") {
            out = out "'\\''"
        } else {
            out = out c
        }
    }
    return out "'"
}

# A fresh directory only we can enter, inside the caller's temp directory.
# `mkdir` fails if the name exists, so nobody can plant it first.
function bvm__private_dir(parent,    command, name) {
    if (substr(parent, 1, 1) != "/") {
        parent = "./" parent
    }
    command = "cd " bvm__quote(parent) " >/dev/null 2>&1 && umask 077 && i=0 && " \
        "while [ $i -lt 100 ]; do d=bvm.$$.$i; " \
        "if mkdir \"$d\" 2>/dev/null; then echo \"$d\"; break; fi; " \
        "i=$((i+1)); done"
    name = ""
    command | getline name
    close(command)
    if (name !~ /^bvm\.[0-9]+\.[0-9]+$/) {
        return ""
    }
    return parent "/" name
}

# The shell text that starts the session and its watchdog.
#
# The session child opens `in` then `out`, each on its own line, and AWK opens
# them in the same order: opening a FIFO waits for the other end, so any other
# order waits for ever. The redirects come first so that a program that cannot
# even start still gives AWK end of output.
#
# After the program ends the shell records its exit status and then swallows
# anything still being written: writing to a FIFO with no reader would kill
# AWK with SIGPIPE.
#
# AWK has no read timeout, so the watchdog is a second shell that looks at the
# `beat` file once a second. AWK writes a new number there before each
# request and `idle` after the answer. The same number `limit` times in a row
# means an exchange is stuck: kill the session and write a line saying so into
# `out`, which unblocks AWK whatever else still holds the pipe. (It leaves a
# file called `expired` first: killing the session also ends the pipe, and AWK
# may see that before it sees the line.) It opens the FIFOs with `<>`, which
# never waits for the other end: a watchdog that could block in `open` would
# outlive the program. Holding `in` open means a late write cannot raise
# SIGPIPE. It also tidies
# up if AWK itself dies ($PPID of a system() shell is AWK).
function bvm__launch_text(dir, argv, limit,    child, dog) {
    child = "( exec < \"$D/in\"\n" \
        "exec > \"$D/out\"\n" \
        "exec 3<&0\n" \
        argv " <&3 3<&- &\n" \
        "echo $! > \"$D/pid\"\n" \
        "{ wait $!; } 2>/dev/null\n" \
        "echo $? > \"$D/status.new\" && mv \"$D/status.new\" \"$D/status\"\n" \
        "exec cat <&3 3<&- >/dev/null\n" \
        ") &\n"
    dog = "( stop() { [ -f \"$D/status\" ] && return; read p < \"$D/pid\" && " \
        "case $p in \"\"|*[!0-9]*|0*|1) false;; esac && { kill $p; sleep 1; [ -f \"$D/status\" ] || kill -9 $p; }; }\n" \
        "seen= n=0\n" \
        "while sleep 1; do\n" \
        "[ -d \"$D\" ] || exit 0\n" \
        "if ! kill -0 $PPID; then stop; : <> \"$D/in\"; : <> \"$D/out\"\n" \
        "  rm -f \"$D/in\" \"$D/out\" \"$D/beat\" \"$D/pid\" \"$D/status\" " \
        "\"$D/status.new\" \"$D/watchdog\" \"$D/expired\"; rmdir \"$D\"; exit 0; fi\n" \
        "b=; read b < \"$D/beat\"\n" \
        "if [ \"$b\" != idle ] && [ \"$b\" = \"$seen\" ]; then n=$((n+1)); else n=0; fi\n" \
        "seen=$b\n" \
        "if [ $n -eq " limit " ]; then : > \"$D/expired\"\n" \
        "  exec 4<> \"$D/in\"; echo 'watchdog expired' 1<> \"$D/out\"\n" \
        "  stop; fi\n" \
        "done ) </dev/null >/dev/null 2>&1 &\n" \
        "echo $! > \"$D/watchdog\"\n"
    return "D=" bvm__quote(dir) "\n" child dog
}

# ---------------------------------------------------------------------------
# Opening and closing
# ---------------------------------------------------------------------------

# bvm__option(config, key, flag): " --flag 'value'" if the option was given.
function bvm__option(config, key, flag) {
    if (key in config) {
        return " " flag " " bvm__quote(config[key])
    }
    return ""
}

# bvm_open(config): start a session. `config` is an array:
#   command        the board-vm-session program (required)
#   tmpdir         a directory to make the private FIFO directory in (required)
#   endpoint|port  where the board is
#   board baud timeout_ms console_prefix   passed to the program
#   watchdog_s     seconds one exchange may take (default 30)
function bvm_open(config,    key, known, names, argv, limit, dir, kind, why) {
    if (BVM__OPEN) {
        return bvm__fail("usage", "a session is already open; call bvm_close first")
    }
    split("command tmpdir endpoint port board baud timeout_ms console_prefix watchdog_s", names, " ")
    for (key in names) {
        known[names[key]] = 1
    }
    for (key in config) {
        if (!(key in known)) {
            return bvm__fail("usage", "unknown option '" key "'")
        }
        if (config[key] ~ /[\n\r]/) {
            return bvm__fail("usage", "option " key " contains a line break")
        }
    }
    if (config["command"] == "" || config["tmpdir"] == "") {
        return bvm__fail("usage", "bvm_open needs command and tmpdir")
    }
    limit = ("watchdog_s" in config) ? config["watchdog_s"] : 30
    if (limit !~ /^[1-9][0-9]*$/) {
        return bvm__fail("usage", "watchdog_s must be a positive whole number")
    }
    argv = bvm__quote(config["command"]) \
        bvm__option(config, "endpoint", "--endpoint") \
        bvm__option(config, "port", "--port") \
        bvm__option(config, "board", "--board") \
        bvm__option(config, "baud", "--baud") \
        bvm__option(config, "timeout_ms", "--timeout-ms") \
        bvm__option(config, "console_prefix", "--console-prefix")

    dir = bvm__private_dir(config["tmpdir"])
    if (dir == "") {
        return bvm__fail("closed", "could not make a directory in " config["tmpdir"])
    }
    BVM__DIR = dir
    BVM__IN = dir "/in"
    BVM__OUT = dir "/out"
    BVM__BEAT = dir "/beat"
    BVM__SEQ = 0
    BVM__OPEN = 1
    BVM__BROKEN = 0
    if (system("mkfifo -m 600 " bvm__quote(BVM__IN) " " bvm__quote(BVM__OUT)) != 0) {
        bvm__remove()
        return bvm__fail("closed", "mkfifo failed")
    }
    bvm__beat("start")
    if (system(bvm__launch_text(dir, argv, limit)) != 0) {
        bvm__remove()
        return bvm__fail("closed", "could not start a shell")
    }
    # Open our write end first (writing nothing), as the child does.
    printf "" > BVM__IN
    # The session speaks first.
    if (!bvm__receive("session")) {
        kind = BVM_ERROR_KIND
        why = BVM_ERROR
        BVM__BROKEN = 1
        bvm_close()
        return bvm__fail(kind, why)
    }
    bvm__beat("idle")
    for (key in BVM_REPLY) {
        BVM_SESSION[key] = BVM_REPLY[key]
    }
    return bvm__ok()
}

function bvm__beat(value) {
    print value > BVM__BEAT
    close(BVM__BEAT)
}

function bvm__remove() {
    # Two shells' worth of paths: BVM__DIR may be relative, so `cd` is undone.
    system("(cd " bvm__quote(BVM__DIR) " && rm -f in out beat pid status status.new watchdog expired); " \
        "rmdir " bvm__quote(BVM__DIR))
    BVM__OPEN = 0
}

# bvm_close(): end the session, wait for the program and remove the FIFOs.
# Fails if the program sent more lines than it was asked for, or did not exit
# cleanly. Safe to call twice.
function bvm_close(    line, extra, status, path, kind, message) {
    if (!BVM__OPEN) {
        return bvm__ok()
    }
    kind = ""
    if (!BVM__BROKEN) {
        if (!bvm__exchange("quit", "quit")) {
            kind = BVM_ERROR_KIND
            message = BVM_ERROR
        }
    }
    if (!BVM__BROKEN) {
        # Anything more before end of output means replies are out of step.
        bvm__beat("drain")
        extra = 0
        while ((getline line < BVM__OUT) > 0 && line != "watchdog expired" && extra < 100) {
            extra++
        }
        if (bvm__expired()) {
            kind = "watchdog"
            message = "the session did not end after quit; it was killed"
        } else if (extra > 0) {
            kind = "bad_response"
            message = "the session sent " extra " lines nobody asked for"
        }
        bvm__beat("idle")
    } else {
        # A session we can no longer talk to is not asked to leave.
        system("cd " bvm__quote(BVM__DIR) " && [ ! -f status ] && read p < pid && " \
            "case $p in \"\"|*[!0-9]*|0*|1) false;; esac && { kill $p; sleep 1; [ -f status ] || kill -9 $p; } 2>/dev/null")
    }
    close(BVM__IN)
    close(BVM__OUT)
    # `|| exit 0`, not `&&`: with `&&` only the first command depends on the
    # cd, and the rest would read pid and watchdog files from whatever
    # directory the caller is in.
    system("cd " bvm__quote(BVM__DIR) " || exit 0; i=0; while [ ! -f status ] && [ $i -lt 100 ]; do " \
        "sleep 0.05 2>/dev/null || sleep 1; i=$((i+1)); done; " \
        "[ -f status ] || { read p < pid && case $p in \"\"|*[!0-9]*|0*|1) false;; esac && kill -9 $p; }; " \
        "read w < watchdog && case $w in \"\"|*[!0-9]*|0*|1) false;; esac && kill $w 2>/dev/null")
    path = BVM__DIR "/status"
    status = ""
    getline status < path
    close(path)
    BVM_EXIT_STATUS = status
    bvm__remove()
    if (kind == "" && !BVM__BROKEN && status != "0") {
        kind = "closed"
        message = "the session ended with status '" status "'"
    }
    if (kind != "") {
        return bvm__fail(kind, message)
    }
    return bvm__ok()
}

# ---------------------------------------------------------------------------
# One line out, one line back
# ---------------------------------------------------------------------------

# Lose the session: after a line we cannot match to its request, no later
# line can be trusted either.
function bvm__lost(kind, message) {
    BVM__BROKEN = 1
    return bvm__fail(kind, message)
}

function bvm__decode(text,    out, i, high, low, code) {
    out = ""
    for (i = 1; i <= length(text); i++) {
        if (substr(text, i, 1) == "%" && i + 2 <= length(text)) {
            high = index("0123456789ABCDEF", substr(text, i + 1, 1))
            low = index("0123456789ABCDEF", substr(text, i + 2, 1))
            if (high && low) {
                code = (high - 1) * 16 + low - 1
                # Only printable ASCII is turned back into itself.
                out = out ((code >= 32 && code < 127) ? sprintf("%c", code) : "?")
                i += 2
                continue
            }
        }
        out = out substr(text, i, 1)
    }
    return out
}

# The keys a successful answer to each verb must carry. A line cut short
# lacks some of them.
function bvm__required(verb) {
    if (verb == "session") {
        return "version board runtime max_frame_payload"
    }
    if (verb == "hello") {
        return "board runtime protocol max_frame_payload"
    }
    if (verb == "caps") {
        return "board runtime max_program_bytes max_stack max_handles store_program capabilities"
    }
    if (verb == "upload") {
        return "program_id bytes crc32"
    }
    if (verb == "run" || verb == "stop") {
        return "program_id status instructions elapsed_ms stack_depth open_handles returns"
    }
    if (verb == "clock") {
        return "monotonic_us"
    }
    return ""
}

# Is `value` what `key` must hold?
function bvm__valid(key, value) {
    if (key == "program_id" || key == "bytes" || key == "instructions" || \
        key == "elapsed_ms" || key == "stack_depth" || key == "open_handles" || \
        key == "monotonic_us") {
        return value ~ /^[0-9]+$/
    }
    if (key == "crc32") {
        return length(value) == 8 && value ~ /^[0-9a-f]+$/
    }
    if (key == "status") {
        return value ~ /^(halted|running|stopped|budget_exceeded|faulted)$/
    }
    return 1
}

# Did the watchdog kill the session?
function bvm__expired(    path, mark, found) {
    path = BVM__DIR "/expired"
    found = (getline mark < path) >= 0
    close(path)
    return found
}

# Read the line that answers `verb` into BVM_REPLY.
function bvm__receive(verb,    line, got, count, words, i, at, key, needed, keys) {
    split("", BVM_REPLY)
    line = ""
    got = (getline line < BVM__OUT)
    if (line == "watchdog expired" || (got <= 0 && bvm__expired())) {
        return bvm__lost("watchdog", "no answer to " verb "; the session was killed")
    }
    if (got <= 0) {
        return bvm__lost("closed", "the session ended during " verb)
    }
    count = split(line, words, " ")
    if (count < 2 || (words[1] != "ok" && words[1] != "err")) {
        return bvm__lost("bad_response", "not a response line: " substr(line, 1, 80))
    }
    # A line the program could not attribute is answered as `request`.
    if (words[2] != verb && !(words[1] == "err" && words[2] == "request")) {
        return bvm__lost("bad_response", "expected an answer to " verb ", got " substr(words[2], 1, 40))
    }
    for (i = 3; i <= count; i++) {
        at = index(words[i], "=")
        key = substr(words[i], 1, at - 1)
        if (at < 2 || key !~ /^[a-z0-9_]+$/ || key in BVM_REPLY) {
            return bvm__lost("bad_response", "malformed field in the answer to " verb)
        }
        BVM_REPLY[key] = substr(words[i], at + 1)
    }
    if (words[1] == "err") {
        if (BVM_REPLY["kind"] !~ /^[a-z0-9_]+$/) {
            return bvm__lost("bad_response", "an err line without a kind")
        }
        return bvm__fail(BVM_REPLY["kind"], verb ": " bvm__decode(BVM_REPLY["message"]))
    }
    needed = split(bvm__required(verb), keys, " ")
    for (i = 1; i <= needed; i++) {
        key = keys[i]
        if (!(key in BVM_REPLY) || !bvm__valid(key, BVM_REPLY[key])) {
            return bvm__lost("bad_response", "the answer to " verb " lacks a usable " key)
        }
    }
    return bvm__ok()
}

function bvm__exchange(verb, line,    ok) {
    split("", BVM_REPLY)
    if (!BVM__OPEN || BVM__BROKEN) {
        return bvm__fail("closed", "no usable session for " verb)
    }
    if (length(line) > 8192 || line ~ /[\n\r]/) {
        return bvm__fail("usage", "a request is one line of at most 8192 bytes")
    }
    BVM__SEQ++
    bvm__beat(BVM__SEQ)
    print line > BVM__IN
    fflush(BVM__IN)
    ok = bvm__receive(verb)
    bvm__beat("idle")
    return ok
}

# bvm_request(verb, arguments): any request by name. Unknown verbs are
# refused here rather than sent. (`quit` is bvm_close's business.)
function bvm_request(verb, arguments) {
    if (verb !~ /^(hello|caps|upload|run|stop|ping|reset|clock)$/) {
        return bvm__fail("usage", "unknown request '" verb "'")
    }
    return bvm__exchange(verb, arguments == "" ? verb : verb " " arguments)
}

# bvm_field(name): a value from the last reply. Asking for one that is not
# there is a mistake, not an empty string.
function bvm_field(name) {
    if (!(name in BVM_REPLY)) {
        bvm__fail("usage", "the last reply has no field '" name "'")
        return ""
    }
    return BVM_REPLY[name]
}

function bvm_hello() {
    return bvm_request("hello")
}

function bvm_caps() {
    return bvm_request("caps")
}

function bvm_ping() {
    return bvm_request("ping")
}

function bvm_reset() {
    return bvm_request("reset")
}

function bvm_stop() {
    return bvm_request("stop")
}

# The session's monotonic clock in microseconds, or "" on failure.
function bvm_clock() {
    if (!bvm_request("clock")) {
        return ""
    }
    return BVM_REPLY["monotonic_us"]
}

function bvm__program_id(id) {
    return id ~ /^[0-9]+$/
}

function bvm__upload(id, form, text) {
    if (!bvm__program_id(id)) {
        return bvm__fail("usage", "a program id is a whole number")
    }
    if (!bvm_request("upload", id " " form " " text)) {
        return 0
    }
    if (BVM_REPLY["program_id"] + 0 != id + 0) {
        return bvm__lost("bad_response", "upload answered for another program")
    }
    return 1
}

# bvm_upload_asm(id, asm): assemble, validate and upload (all in Rust).
function bvm_upload_asm(id, asm) {
    if (asm == "") {
        # Keep the builder's own message if that is why it is empty.
        if (BVM__BUILD_ERROR != "") {
            return bvm__fail("usage", BVM__BUILD_ERROR)
        }
        return bvm__fail("usage", "nothing to upload")
    }
    return bvm__upload(id, "asm", asm)
}

function bvm_upload_hex(id, hex) {
    if (hex !~ /^[0-9A-Fa-f]+$/) {
        return bvm__fail("usage", "upload_hex takes hex digits")
    }
    return bvm__upload(id, "hex", hex)
}

# bvm_run(id, budget, mode): mode is "" (a background run, which a real
# device cuts into slices and answers `running`) or "foreground" (answer when
# done). The report is read with bvm_field.
function bvm_run(id, budget, mode) {
    if (!bvm__program_id(id) || budget !~ /^[0-9]+$/) {
        return bvm__fail("usage", "bvm_run takes a program id and a budget")
    }
    if (mode != "" && mode != "foreground") {
        return bvm__fail("usage", "unknown run mode '" mode "'")
    }
    if (!bvm_request("run", id " " budget (mode == "" ? "" : " " mode))) {
        return 0
    }
    if (BVM_REPLY["program_id"] + 0 != id + 0) {
        return bvm__lost("bad_response", "run answered for another program")
    }
    return 1
}

# ---------------------------------------------------------------------------
# The program builder
# ---------------------------------------------------------------------------
#
#     bvm_program_new()
#     led = bvm_gpio_open(13, "output")
#     bvm_repeat(3)
#     bvm_high(led); bvm_sleep_ms(250); bvm_low(led); bvm_sleep_ms(250)
#     bvm_end_repeat()
#     bvm_pin_close(led)
#     asm = bvm_program_asm()
#
# AWK has no closures, so a loop is a pair of calls. The builder writes
# assembly words and keeps track of the VM's eight local slots: an open pin
# keeps its handle in one, a running loop its counter. A mistake poisons the
# program: bvm_program_asm returns "" and nothing is uploaded.

function bvm_program_new() {
    BVM__WORDS = ""
    BVM__BUILD_ERROR = ""
    BVM__DEPTH = 0
    BVM__LABELS = 0
    split("", BVM__SLOT_USED)
    split("", BVM__PIN_SLOT)
    split("", BVM__LOOP_SLOT)
    split("", BVM__LOOP_LABEL)
}

function bvm__build_fail(message) {
    if (BVM__BUILD_ERROR == "") {
        BVM__BUILD_ERROR = message
    }
    bvm__fail("usage", message)
    return ""
}

function bvm__word(word) {
    BVM__WORDS = BVM__WORDS (BVM__WORDS == "" ? "" : " ") word
}

function bvm__take_slot(    slot) {
    for (slot = 0; slot < 8; slot++) {
        if (!(slot in BVM__SLOT_USED)) {
            BVM__SLOT_USED[slot] = 1
            return slot
        }
    }
    bvm__build_fail("the VM has only 8 local slots for open pins and loops")
    return 0
}

function bvm__whole(value, what, high) {
    if (value !~ /^[0-9]+$/ || value + 0 > high) {
        bvm__build_fail(what " must be a whole number up to " high)
        return 0
    }
    return 1
}

# Returns a pin handle (a number from 1).
function bvm_gpio_open(number, mode,    code, slot, handle) {
    if (mode == "input") {
        code = 0
    } else if (mode == "output") {
        code = 1
    } else if (mode == "input_pullup") {
        code = 2
    } else if (mode == "input_pulldown") {
        code = 3
    } else {
        return bvm__build_fail("unknown pin mode '" mode "'")
    }
    if (!bvm__whole(number, "the pin", 65535)) {
        return ""
    }
    if (BVM__DEPTH > 0) {
        return bvm__build_fail("open pins before bvm_repeat, not inside it")
    }
    slot = bvm__take_slot()
    bvm__word((number + 0 < 256 ? "push_u8:" : "push_u16:") number)
    bvm__word("push_u8:" code)
    bvm__word("call:gpio_open")
    bvm__word("local_set:" slot)
    handle = slot + 1
    BVM__PIN_SLOT[handle] = slot
    return handle
}

# Push the pin's handle, ready for a value and `call:gpio_write`.
function bvm_pin_push(pin) {
    if (!(pin in BVM__PIN_SLOT)) {
        bvm__build_fail("'" pin "' is not an open pin")
        return 0
    }
    bvm__word("local_get:" BVM__PIN_SLOT[pin])
    return 1
}

function bvm__write(pin, level) {
    if (bvm_pin_push(pin)) {
        bvm__word(level)
        bvm__word("call:gpio_write")
    }
}

function bvm_high(pin) {
    bvm__write(pin, "push_true")
}

function bvm_low(pin) {
    bvm__write(pin, "push_false")
}

# Write 1 (high) or 0 (low).
function bvm_write(pin, level) {
    if (level !~ /^[01]$/) {
        bvm__build_fail("bvm_write takes 0 or 1")
        return
    }
    bvm__write(pin, level == 1 ? "push_true" : "push_false")
}

# Leaves the level on the VM's stack.
function bvm_read(pin) {
    if (bvm_pin_push(pin)) {
        bvm__word("call:gpio_read")
    }
}

function bvm_pin_close(pin) {
    if (BVM__DEPTH > 0) {
        bvm__build_fail("close a pin after bvm_end_repeat, not inside the loop")
        return
    }
    if (bvm_pin_push(pin)) {
        bvm__word("call:gpio_close")
        delete BVM__SLOT_USED[BVM__PIN_SLOT[pin]]
        delete BVM__PIN_SLOT[pin]
    }
}

function bvm_sleep_ms(ms) {
    if (bvm__whole(ms, "a sleep", 65535)) {
        bvm__word("push_u16:" ms)
        bvm__word("call:time_sleep_ms")
    }
}

# Leaves the board's millisecond clock on the VM's stack.
function bvm_time_now() {
    bvm__word("call:time_now_ms")
}

# Run what follows, up to bvm_end_repeat, `times` times (1..65535).
function bvm_repeat(times,    slot, label) {
    if (!bvm__whole(times, "a repeat count", 65535) || times + 0 < 1) {
        bvm__build_fail("a repeat count is at least 1")
        return
    }
    slot = bvm__take_slot()
    label = "loop" (++BVM__LABELS)
    bvm__word("push_u16:" times)
    bvm__word("local_set:" slot)
    bvm__word("label:" label)
    BVM__DEPTH++
    BVM__LOOP_SLOT[BVM__DEPTH] = slot
    BVM__LOOP_LABEL[BVM__DEPTH] = label
}

# Push the innermost loop's counter; it counts down from `times` to 1.
function bvm_loop_counter() {
    if (BVM__DEPTH < 1) {
        bvm__build_fail("bvm_loop_counter outside bvm_repeat")
        return
    }
    bvm__word("local_get:" BVM__LOOP_SLOT[BVM__DEPTH])
}

function bvm_end_repeat(    slot, get) {
    if (BVM__DEPTH < 1) {
        bvm__build_fail("bvm_end_repeat without bvm_repeat")
        return
    }
    slot = BVM__LOOP_SLOT[BVM__DEPTH]
    get = "local_get:" slot
    bvm__word(get)
    bvm__word("push_u8:1")
    bvm__word("sub_u32")
    bvm__word("local_set:" slot)
    bvm__word(get)
    bvm__word("nez_u32")
    bvm__word("jump_if_true:" BVM__LOOP_LABEL[BVM__DEPTH])
    delete BVM__SLOT_USED[slot]
    BVM__DEPTH--
}

function bvm_return_top() {
    bvm__word("return_top")
}

# Any other assembly word, such as "and_u32". One word only: a space would
# change the request line that carries it.
function bvm_emit(word) {
    if (word !~ /^[a-z0-9_]+(:-?[a-z0-9_]+)?$/) {
        bvm__build_fail("bvm_emit takes one assembly word, not '" word "'")
        return
    }
    bvm__word(word)
}

# The finished program as the session's `asm` words, or "" after a mistake.
function bvm_program_asm() {
    if (BVM__DEPTH > 0) {
        return bvm__build_fail("bvm_repeat without bvm_end_repeat")
    }
    if (BVM__BUILD_ERROR != "") {
        bvm__fail("usage", BVM__BUILD_ERROR)
        return ""
    }
    return BVM__WORDS (BVM__WORDS == "" ? "" : " ") "halt"
}

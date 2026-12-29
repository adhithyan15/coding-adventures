#!/bin/sh
# The test runner. AWK has no test framework, so this is it: each file in
# cases/ is run by the AWK under test with a deadline, and afterwards the temp
# directory must be empty and no process may be left.
#
#   run.sh <board-vm-session> [--coverage]
#
# AWK=... chooses the interpreter (default /usr/bin/awk if present, else awk).
# Every missing prerequisite is a failure, never a skip.
#
# Negative controls (2026-12-28, /usr/bin/awk 20200816): each was applied by
# hand to the code, the suite failed as noted, and the code was restored.
#   reply verb not checked ................. protocol: "refused: ok pong"
#   shell quoting removed .................. hostile: the session breaks
#   `err` replies treated as ok ............ protocol: "kind usage" and more
#   bvm__remove does nothing ............... config/protocol: files left
#   required fields not checked ............ protocol: short upload replies
#   watchdog never fires ................... watchdog: kind is not "watchdog"
#   no `exec cat` after the program ........ protocol: write after exit
#   extra lines not drained ................ protocol: "chatty goodbye"
#   watchdog ignores a dead AWK ............ killed: something left behind
#   watchdog sends TERM but never KILL ..... killed-stuck: session outlives
#   close's cleanup runs after a failed cd .. lost-dir: the victim is killed
#   workload count off by one .............. workloads: modules differ
#   iterate writes trace_ok=false .......... iterate: rows
# and with cargo test:
#   `foreground` ignored ................... board-vm-session tests/foreground.rs
#   console chunks matched by prefix only .. board-vm-serial tests/console.rs
set -u
here=$(cd "$(dirname "$0")" && pwd)
package=$(dirname "$here")
session=${1:?usage: run.sh <board-vm-session> [--coverage]}
[ -x "$session" ] || { echo "no program at $session" >&2; exit 1; }
if [ -z "${AWK:-}" ]; then
    if [ -x /usr/bin/awk ]; then AWK=/usr/bin/awk; else AWK=awk; fi
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/bvm-awk-test.XXXXXX") || exit 1
work=$(cd "$work" && pwd -P)
trap 'rm -rf "$work"' EXIT
mkdir "$work/tmp"
failed=0
ran=0
library=$package/src/bvm.awk

fail() {
    echo "FAIL: $*"
    failed=$((failed + 1))
}

# limit <seconds> <command...>: kill the command if it outlives the deadline.
limit() {
    seconds=$1
    shift
    "$@" &
    child=$!
    (
        i=0
        while [ $i -lt "$seconds" ]; do
            sleep 1
            kill -0 $child 2>/dev/null || exit 0
            i=$((i + 1))
        done
        echo "  deadline of ${seconds}s passed" >&2
        kill -9 $child 2>/dev/null
    ) &
    timer=$!
    wait $child
    status=$?
    wait $timer
    return $status
}

# Nothing of ours may still be running or lying around.
leftovers() {
    i=0
    while [ $i -lt 100 ]; do
        if [ -z "$(ls -A "$1")" ] && ! pgrep -f "$1" >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.1
        i=$((i + 1))
    done
    echo "  left behind in $1:"
    ls -A "$1"
    pgrep -fl "$1"
    pkill -9 -f "$1"
    rm -rf "${1:?}"/*
    return 1
}

# The instrumented copy reads this; every awk below inherits it.
BVM_COVFILE=$work/hit
export BVM_COVFILE
"$AWK" -f "$here/instrument.awk" "$library" >"$work/bvm_cov.awk" || exit 1

# Instrumentation must not change what a program exits with, and must not
# depend on anything a call site has to remember. (It once needed
# `-v covfile=`; a case that left it out failed with status 2.)
ran=$((ran + 1))
echo "case instrumented-status"
printf 'BEGIN { bvm_program_new(); exit 0 }\n' >"$work/plain.awk"
"$AWK" -f "$work/bvm_cov.awk" -f "$work/plain.awk" 2>"$work/plain.err" ||
    { fail "the instrumented library changed a successful exit"; cat "$work/plain.err"; }

if [ "${2:-}" = --coverage ]; then
    library=$work/bvm_cov.awk
fi

for case in "$here"/cases/*.awk; do
    name=$(basename "$case" .awk)
    ran=$((ran + 1))
    echo "case $name"
    mkdir "$work/$name"
    (cd "$work/$name" && limit 120 "$AWK" -v tmp="$work/tmp" -v work="$work/$name" \
        -v fake="$here/fake_session.sh" -v session="$session" \
        -f "$library" -f "$here/assert.awk" -f "$case" </dev/null 2>"$work/$name.stderr") ||
        { fail "$name"; sed 's/^/  stderr: /' "$work/$name.stderr" | tail -20; }
    leftovers "$work/tmp" || fail "$name left something behind"
done

# Lint: the library, the programs and the tests.
ran=$((ran + 1))
echo "case lint"
"$AWK" -f "$here/lint.awk" "$package/src/bvm.awk" "$package"/examples/*.awk \
    "$package"/experiments/workloads.awk "$package"/experiments/iterate.awk \
    "$package"/experiments/check_workloads.awk "$here"/assert.awk "$here"/cases/*.awk ||
    fail lint
# The lint must itself see what it claims to see.
printf 'BEGIN { if (0) { bvm_pingg(); print BVM_EROR } }\n' >"$work/typo.awk"
"$AWK" -f "$here/lint.awk" "$package/src/bvm.awk" "$work/typo.awk" >"$work/typo.out" 2>&1
[ $? -ne 0 ] && [ "$(wc -l <"$work/typo.out")" -eq 2 ] || fail "lint missed a typo"

# A misspelled function that is reached stops the program.
ran=$((ran + 1))
echo "case misspelled"
printf 'BEGIN { bvm_pingg(); print "carried on" }\n' >"$work/reached.awk"
out=$("$AWK" -f "$library" -f "$work/reached.awk" 2>&1)
[ $? -ne 0 ] && case $out in *"carried on"*) false ;; *bvm_pingg*) true ;; *) false ;; esac ||
    fail "a misspelled function did not stop the program"

# bvm_check stops at the first failure with its message.
ran=$((ran + 1))
echo "case check"
printf 'BEGIN { bvm_check(bvm_ping()); print "carried on" }\n' >"$work/check.awk"
out=$("$AWK" -f "$library" -f "$work/check.awk" 2>&1)
[ $? -eq 1 ] && [ "$out" = "bvm: closed: no usable session for ping" ] || fail "bvm_check: $out"

# Hostile paths: every value that reaches a shell is one word, whatever is in
# it. Each attack would create a file called `marker`.
ran=$((ran + 1))
echo "case hostile"
hostile="$work/h'; touch marker; \$(touch marker) \`touch marker\` \" &"
mkdir -p "$hostile/tmp"
cp "$here/fake_session.sh" "$hostile/fake';touch marker;'.sh"
echo 'ok session version=1 connection=f board=f runtime=f max_frame_payload=1' >"$hostile/s';touch marker;'\$(touch marker)"
cat >"$work/hostile.awk" <<'AWK'
BEGIN {
    config["command"] = ENVIRON["H"] "/fake';touch marker;'.sh"
    config["tmpdir"] = ENVIRON["H"] "/tmp"
    config["board"] = ENVIRON["H"] "/s';touch marker;'$(touch marker)"
    config["endpoint"] = "';touch marker;'`touch marker`"
    bvm_check(bvm_open(config))
    bvm_check(bvm_close())
}
AWK
(cd "$work" && H=$hostile limit 60 "$AWK" -f "$library" -f "$work/hostile.awk") ||
    fail "a hostile path broke the session"
[ -z "$(find "$work" . -name marker 2>/dev/null)" ] || fail "a shell ran something from a path"
[ -z "$(ls -A "$hostile/tmp")" ] || fail "hostile run left files"

# The program dies mid-session: the watchdog tidies up.
ran=$((ran + 1))
echo "case killed"
echo 'ok session version=1 connection=f board=f runtime=f max_frame_payload=1' >"$work/killed.script"
cat >"$work/killed.awk" <<'AWK'
BEGIN {
    config["command"] = fake
    config["tmpdir"] = tmp
    config["board"] = script
    bvm_check(bvm_open(config))
    system("kill -9 $PPID")
}
AWK
limit 60 "$AWK" -v fake="$here/fake_session.sh" -v tmp="$work/tmp" -v script="$work/killed.script" \
    -f "$library" -f "$work/killed.awk" 2>/dev/null
[ $? -ne 0 ] || fail "the program was meant to be killed"
leftovers "$work/tmp" || fail "a killed program left something behind"

# The same while the session is stuck and ignoring TERM: nobody is left to
# send KILL but the watchdog.
ran=$((ran + 1))
echo "case killed-stuck"
printf '%s\n@stubborn\n' 'ok session version=1 connection=f board=f runtime=f max_frame_payload=1' >"$work/stuck.script"
cat >"$work/stuck.awk" <<'AWK'
BEGIN {
    config["command"] = fake
    config["tmpdir"] = tmp
    config["board"] = script
    bvm_check(bvm_open(config))
    print "ping" > BVM__IN
    fflush(BVM__IN)
    system("sleep 1; kill -9 $PPID")
}
AWK
limit 60 "$AWK" -v fake="$here/fake_session.sh" -v tmp="$work/tmp" -v script="$work/stuck.script" \
    -f "$library" -f "$work/stuck.awk" 2>/dev/null
[ $? -ne 0 ] || fail "the stuck program was meant to be killed"
leftovers "$work/tmp" || fail "a stuck session outlived its killed program"

# Its private directory vanishes before close (a tmp cleaner): close must not
# read `pid` and `watchdog` files from the caller's directory and kill what
# they name. The victim stands for an unrelated process of the same user.
ran=$((ran + 1))
echo "case lost-dir"
mkdir "$work/caller"
sleep 60 &
victim=$!
echo "$victim" >"$work/caller/pid"
echo "$victim" >"$work/caller/watchdog"
cat >"$work/lost.awk" <<'AWK'
BEGIN {
    config["command"] = fake
    config["tmpdir"] = tmp
    config["board"] = script
    bvm_check(bvm_open(config))
    # A reply that matches no request loses the session; a lost session's
    # close skips the exchange and goes straight to the shell cleanup.
    if (bvm_ping() || BVM_ERROR_KIND != "bad_response") exit 3
    system("rm -rf " bvm__quote(BVM__DIR))
    bvm_close()
}
AWK
printf '%s\n%s\n' 'ok session version=1 connection=f board=f runtime=f max_frame_payload=1' 'garbage' >"$work/lost.script"
(cd "$work/caller" && limit 60 "$AWK" -v fake="$here/fake_session.sh" -v tmp="$work/tmp" \
    -v script="$work/lost.script" -v covfile="$work/hit" -f "$library" -f "$work/lost.awk" >"$work/lost.out" 2>&1)
status=$?
# Exit 0 only: anything else (open failed, the reply did not lose the
# session, a timeout) means the cleanup under test never ran. The output is
# mostly the shells' expected complaints about the missing directory; it is
# shown on failure because it is where the reason will be.
[ $status -eq 0 ] ||
    { fail "lost-dir: the case did not reach close (status $status)"; sed 's/^/  output: /' "$work/lost.out" | tail -20; }
kill -0 "$victim" 2>/dev/null || fail "close killed a process named in the caller's directory"
kill "$victim" 2>/dev/null
wait "$victim" 2>/dev/null

# The experiment, against the simulator.
ran=$((ran + 1))
echo "case iterate"
iterate() {
    limit 120 "$AWK" -v bvm_command="$session" -v bvm_tmpdir="$work/tmp" -v bvm_endpoint=sim:// \
        -v out="$work/iterate-live.csv" "$@" -f "$library" \
        -f "$package/experiments/workloads.awk" -f "$package/experiments/iterate.awk"
}
iterate >/dev/null || fail "iterate"
[ "$(sed -n 1p "$work/iterate-live.csv")" = "edit,module_bytes,assemble_us,upload_us,run_us,total_us,trace_ok" ] ||
    fail "iterate columns"
[ "$(grep -c ',true$' "$work/iterate-live.csv")" -eq 10 ] || fail "iterate rows"
cp "$work/iterate-live.csv" "$work/kept.csv"
iterate 2>/dev/null && fail "iterate overwrote a result"
cmp -s "$work/kept.csv" "$work/iterate-live.csv" || fail "iterate changed a result"
leftovers "$work/tmp" || fail "iterate left something behind"

# The AWK modules are the Rust workloads' modules (needs the bench host).
ran=$((ran + 1))
echo "case workloads"
AWK=$AWK sh "$package/experiments/check_workloads.sh" "$session" "$work/check" >"$work/check.out" ||
    fail "workloads differ"
[ "$(grep -c ': same$' "$work/check.out")" -eq 10 ] || fail "workload count"
# ... and the check can tell when they are not.
"$AWK" -v bvm_command="$session" -v bvm_tmpdir="$work/tmp" -v dir="$work/check/modules" -v skew=1 \
    -f "$library" -f "$package/experiments/workloads.awk" \
    -f "$package/experiments/check_workloads.awk" >/dev/null 2>"$work/skew.err" &&
    fail "a different module passed the check"
grep -q 'module differs' "$work/skew.err" || fail "the check failed for another reason"

# The example.
ran=$((ran + 1))
echo "case blink"
out=$(limit 60 "$AWK" -v bvm_command="$session" -v bvm_tmpdir="$work/tmp" -v bvm_endpoint=sim:// \
    -f "$library" -f "$package/examples/blink.awk")
[ "$out" = "status=halted instructions=94" ] || fail "blink: $out"
leftovers "$work/tmp" || fail "blink left something behind"

if [ "${2:-}" = --coverage ]; then
    "$AWK" 'FILENAME ~ /all$/ { for (i = 1; i <= NF; i++) all[$i] = 1; next } { hit[$1] = 1 }
        END { for (n in all) { total++; if (n in hit) got++; else missed = missed " " n }
              printf "line coverage of src/bvm.awk: %d of %d (%.1f%%)\n", got, total, 100 * got / total
              print "lines not reached:" missed }' "$work/hit.all" "$work/hit"
fi
echo "$ran cases, $failed failed ($AWK)"
[ "$failed" -eq 0 ]

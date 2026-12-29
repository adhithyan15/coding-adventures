#!/bin/sh
# A scripted stand-in for board-vm-session that misbehaves on purpose.
#
# The test passes the script file as `--board <file>`, the one option the
# client forwards that can name a file. Line 1 is the start-up line; line n+1
# answers the n-th request. A line is printed as it is, unless it starts with
#   @esc TEXT     print TEXT, expanding \n (two replies, say)
#   @cut TEXT     print TEXT with no newline, then exit
#   @hang         answer nothing, for a long time
#   @stubborn     the same, ignoring TERM
#   @exit N       exit with status N
#   @echo         print the request back, as a looped-back line would
# Every request received is appended to <file>.log. Past the end of the
# script, `quit` is answered properly.
script=
while [ $# -gt 0 ]; do
    [ "$1" = --board ] && script=$2
    shift
done
line_number=1
act() {
    case $1 in
    '@hang') exec sleep 60 ;;
    '@echo') printf '%s\n' "$request" ;;
    '@stubborn')
        trap '' TERM
        i=0
        while [ $i -lt 60 ]; do sleep 1; i=$((i + 1)); done
        exit 0
        ;;
    '@exit '*) exit "${1#@exit }" ;;
    '@cut '*) printf '%s' "${1#@cut }"; exit 0 ;;
    '@esc '*) printf '%b\n' "${1#@esc }" ;;
    *) printf '%s\n' "$1" ;;
    esac
}
act "$(sed -n 1p "$script")"
while IFS= read -r request; do
    printf '%s\n' "$request" >>"$script.log"
    line_number=$((line_number + 1))
    reply=$(sed -n "${line_number}p" "$script")
    if [ -z "$reply" ]; then
        [ "$request" = quit ] && { echo 'ok quit'; exit 0; }
        exit 9
    fi
    act "$reply"
    [ "$reply" = 'ok quit' ] && exit 0
done

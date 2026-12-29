#!/bin/sh
# Opt-in local benchmark. CSV on stdout; checks on stderr.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
CXX=${CXX:-g++}
FLAGS='-std=c++17 -O2 -Wall -Wextra -Werror -pedantic-errors -pthread'
"$CXX" -std=c++17 -O2 -Wall -Wextra -Werror -pedantic-errors -pthread \
    -I "$SELF/include" "$SELF/verification/concurrent_measure/benchmark.cpp" \
    -o "$TMP/benchmark"
if [ "$#" -eq 1 ] && { [ "$1" = --self-check ] || [ "$1" = --negative-control ]; }; then
    "$TMP/benchmark" "$@"
    exit
fi
"$TMP/benchmark" --self-check >&2
"$TMP/benchmark" --negative-control >&2
printf '# compiler=%s\n' "$("$CXX" --version | sed -n '1p')"
printf '# flags=%s\n' "$FLAGS"
printf '# os=%s\n' "$(uname -srm)"
if [ -r /proc/cpuinfo ]; then
    printf '# cpu_model=%s\n' "$(sed -n 's/^model name[[:space:]]*:[[:space:]]*//p' /proc/cpuinfo | sed -n '1p')"
else
    printf '# cpu_model=unavailable\n'
fi
printf '# clock=std::chrono::steady_clock; seed=12639810; samples=11; warmups=3; ops=100; owner_setup=once_per_fixture_repr_outside_clock; write_reset=outside_clock\n'
if [ "$#" -eq 0 ]; then
    "$TMP/benchmark" --measure
else
    "$TMP/benchmark" "$@"
fi

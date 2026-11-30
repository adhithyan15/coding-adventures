#!/usr/bin/env bash

set -euo pipefail

tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/kiln-time-contract.XXXXXX")"
trap 'rm -rf "$tmp_dir"' EXIT

run_capture() {
  local name="$1"
  shift
  local status=0
  if "$@" >"$tmp_dir/$name.stdout" 2>"$tmp_dir/$name.stderr"; then
    status=0
  else
    status=$?
  fi
  printf '%s\n' "$status" >"$tmp_dir/$name.status"
}

assert_equal() {
  local left="$1"
  local right="$2"
  if ! cmp -s "$left" "$right"; then
    printf 'timing shell contract mismatch: %s != %s\n' "$left" "$right" >&2
    exit 1
  fi
}

cat >"$tmp_dir/success-untimed.sh" <<'SH'
set -euo pipefail
cd "$KILN_TIMING_TEST_CWD"
printf '<%s>|<%s>|<%s>\n' "$PWD" "$KILN_TIMING_TEST_ENV" "$1"
printf 'success-diagnostic\n' >&2
SH
cat >"$tmp_dir/success-timed.sh" <<'SH'
set -euo pipefail
cd "$KILN_TIMING_TEST_CWD"
TIMEFORMAT='KILN_TIMING phase=contract_success real_s=%R user_s=%U sys_s=%S'
time printf '<%s>|<%s>|<%s>\n' "$PWD" "$KILN_TIMING_TEST_ENV" "$1"
printf 'success-diagnostic\n' >&2
SH

export KILN_TIMING_TEST_CWD="$tmp_dir"
export KILN_TIMING_TEST_ENV='controlled value'
run_capture success-untimed /bin/bash "$tmp_dir/success-untimed.sh" 'argv value'
run_capture success-timed /bin/bash "$tmp_dir/success-timed.sh" 'argv value'
assert_equal "$tmp_dir/success-untimed.status" "$tmp_dir/success-timed.status"
test "$(cat "$tmp_dir/success-timed.status")" = 0
assert_equal "$tmp_dir/success-untimed.stdout" "$tmp_dir/success-timed.stdout"
grep -v '^KILN_TIMING phase=contract_success ' "$tmp_dir/success-timed.stderr" >"$tmp_dir/success-timed.stderr.without-time"
assert_equal "$tmp_dir/success-untimed.stderr" "$tmp_dir/success-timed.stderr.without-time"
grep -q '^KILN_TIMING phase=contract_success real_s=' "$tmp_dir/success-timed.stderr"

cat >"$tmp_dir/env-untimed.sh" <<'SH'
set -euo pipefail
env -u KILN_TIMING_TEST_UNSET KILN_TIMING_TEST_ENV='env override' \
  /bin/bash -c 'printf "<%s>|<%s>\\n" "${KILN_TIMING_TEST_UNSET-unset}" "$KILN_TIMING_TEST_ENV"'
SH
cat >"$tmp_dir/env-timed.sh" <<'SH'
set -euo pipefail
TIMEFORMAT='KILN_TIMING phase=contract_env real_s=%R user_s=%U sys_s=%S'
time env -u KILN_TIMING_TEST_UNSET KILN_TIMING_TEST_ENV='env override' \
  /bin/bash -c 'printf "<%s>|<%s>\\n" "${KILN_TIMING_TEST_UNSET-unset}" "$KILN_TIMING_TEST_ENV"'
SH

export KILN_TIMING_TEST_UNSET='must be removed'
run_capture env-untimed /bin/bash "$tmp_dir/env-untimed.sh"
run_capture env-timed /bin/bash "$tmp_dir/env-timed.sh"
assert_equal "$tmp_dir/env-untimed.status" "$tmp_dir/env-timed.status"
test "$(cat "$tmp_dir/env-timed.status")" = 0
assert_equal "$tmp_dir/env-untimed.stdout" "$tmp_dir/env-timed.stdout"
sed '/^KILN_TIMING phase=contract_env /d' "$tmp_dir/env-timed.stderr" >"$tmp_dir/env-timed.stderr.without-time"
assert_equal "$tmp_dir/env-untimed.stderr" "$tmp_dir/env-timed.stderr.without-time"
grep -q '^KILN_TIMING phase=contract_env real_s=' "$tmp_dir/env-timed.stderr"

cat >"$tmp_dir/failure-untimed.sh" <<'SH'
set -euo pipefail
bash -c 'exit 41'
printf 'unexpected-following-marker\n' >"$KILN_TIMING_TEST_MARKER"
SH
cat >"$tmp_dir/failure-timed.sh" <<'SH'
set -euo pipefail
TIMEFORMAT='KILN_TIMING phase=contract_failure real_s=%R user_s=%U sys_s=%S'
time bash -c 'exit 41'
printf 'unexpected-following-marker\n' >"$KILN_TIMING_TEST_MARKER"
SH

export KILN_TIMING_TEST_MARKER="$tmp_dir/failure.marker"
run_capture failure-untimed /bin/bash "$tmp_dir/failure-untimed.sh"
run_capture failure-timed /bin/bash "$tmp_dir/failure-timed.sh"
assert_equal "$tmp_dir/failure-untimed.status" "$tmp_dir/failure-timed.status"
test "$(cat "$tmp_dir/failure-timed.status")" = 41
test ! -e "$KILN_TIMING_TEST_MARKER"
test ! -s "$tmp_dir/failure-untimed.stderr"
if grep -q '^KILN_TIMING phase=contract_failure ' "$tmp_dir/failure-timed.stderr"; then
  test "$(grep -c '^KILN_TIMING phase=contract_failure real_s=' "$tmp_dir/failure-timed.stderr")" = 1
fi

cat >"$tmp_dir/pipeline-success-untimed.sh" <<'SH'
set -euo pipefail
bash -c 'printf "payload\\n"; printf "diagnostic\\n" >&2' 2>&1 | tee "$KILN_TIMING_TEST_TEE"
SH
cat >"$tmp_dir/pipeline-success-timed.sh" <<'SH'
set -euo pipefail
TIMEFORMAT='KILN_TIMING phase=contract_pipeline_success real_s=%R user_s=%U sys_s=%S'
time bash -c 'printf "payload\\n"; printf "diagnostic\\n" >&2' 2>&1 | tee "$KILN_TIMING_TEST_TEE"
SH

export KILN_TIMING_TEST_TEE="$tmp_dir/pipeline.tee"
run_capture pipeline-success-untimed /bin/bash "$tmp_dir/pipeline-success-untimed.sh"
cp "$tmp_dir/pipeline.tee" "$tmp_dir/pipeline-success-untimed.tee"
run_capture pipeline-success-timed /bin/bash "$tmp_dir/pipeline-success-timed.sh"
cp "$tmp_dir/pipeline.tee" "$tmp_dir/pipeline-success-timed.tee"
assert_equal "$tmp_dir/pipeline-success-untimed.status" "$tmp_dir/pipeline-success-timed.status"
test "$(cat "$tmp_dir/pipeline-success-timed.status")" = 0
assert_equal "$tmp_dir/pipeline-success-untimed.stdout" "$tmp_dir/pipeline-success-timed.stdout"
assert_equal "$tmp_dir/pipeline-success-untimed.tee" "$tmp_dir/pipeline-success-timed.tee"
assert_equal "$tmp_dir/pipeline-success-timed.stdout" "$tmp_dir/pipeline-success-timed.tee"
grep -q '^KILN_TIMING phase=contract_pipeline_success real_s=' "$tmp_dir/pipeline-success-timed.stderr"
test ! -s "$tmp_dir/pipeline-success-untimed.stderr"
if grep -q 'KILN_TIMING' "$tmp_dir/pipeline-success-timed.tee"; then
  printf 'timing record leaked into successful tee output\n' >&2
  exit 1
fi

cat >"$tmp_dir/pipeline-untimed.sh" <<'SH'
set -euo pipefail
bash -c 'printf "payload\\n"; printf "diagnostic\\n" >&2; exit 41' 2>&1 | tee "$KILN_TIMING_TEST_TEE"
printf 'unexpected-following-marker\n' >"$KILN_TIMING_TEST_MARKER"
SH
cat >"$tmp_dir/pipeline-timed.sh" <<'SH'
set -euo pipefail
TIMEFORMAT='KILN_TIMING phase=contract_pipeline real_s=%R user_s=%U sys_s=%S'
time bash -c 'printf "payload\\n"; printf "diagnostic\\n" >&2; exit 41' 2>&1 | tee "$KILN_TIMING_TEST_TEE"
printf 'unexpected-following-marker\n' >"$KILN_TIMING_TEST_MARKER"
SH

run_capture pipeline-untimed /bin/bash "$tmp_dir/pipeline-untimed.sh"
cp "$tmp_dir/pipeline.tee" "$tmp_dir/pipeline-untimed.tee"
run_capture pipeline-timed /bin/bash "$tmp_dir/pipeline-timed.sh"
cp "$tmp_dir/pipeline.tee" "$tmp_dir/pipeline-timed.tee"
assert_equal "$tmp_dir/pipeline-untimed.status" "$tmp_dir/pipeline-timed.status"
test "$(cat "$tmp_dir/pipeline-timed.status")" = 41
assert_equal "$tmp_dir/pipeline-untimed.stdout" "$tmp_dir/pipeline-timed.stdout"
assert_equal "$tmp_dir/pipeline-untimed.tee" "$tmp_dir/pipeline-timed.tee"
assert_equal "$tmp_dir/pipeline-timed.stdout" "$tmp_dir/pipeline-timed.tee"
test ! -e "$KILN_TIMING_TEST_MARKER"
if grep -q 'KILN_TIMING' "$tmp_dir/pipeline-timed.tee"; then
  printf 'timing record leaked into tee output\n' >&2
  exit 1
fi
test ! -s "$tmp_dir/pipeline-untimed.stderr"
if grep -q '^KILN_TIMING phase=contract_pipeline ' "$tmp_dir/pipeline-timed.stderr"; then
  test "$(grep -c '^KILN_TIMING phase=contract_pipeline real_s=' "$tmp_dir/pipeline-timed.stderr")" = 1
fi

cat >"$tmp_dir/substitution-success-untimed.sh" <<'SH'
set -euo pipefail
value="$(printf 'assigned value')"
printf '%s\n' "$value"
SH
cat >"$tmp_dir/substitution-success-timed.sh" <<'SH'
set -euo pipefail
TIMEFORMAT='KILN_TIMING phase=contract_substitution_success real_s=%R user_s=%U sys_s=%S'
value="$(time printf 'assigned value')"
printf '%s\n' "$value"
SH
run_capture substitution-success-untimed /bin/bash "$tmp_dir/substitution-success-untimed.sh"
run_capture substitution-success-timed /bin/bash "$tmp_dir/substitution-success-timed.sh"
assert_equal "$tmp_dir/substitution-success-untimed.status" "$tmp_dir/substitution-success-timed.status"
test "$(cat "$tmp_dir/substitution-success-timed.status")" = 0
assert_equal "$tmp_dir/substitution-success-untimed.stdout" "$tmp_dir/substitution-success-timed.stdout"
grep -q '^KILN_TIMING phase=contract_substitution_success real_s=' "$tmp_dir/substitution-success-timed.stderr"
test ! -s "$tmp_dir/substitution-success-untimed.stderr"

cat >"$tmp_dir/substitution-failure-untimed.sh" <<'SH'
set -euo pipefail
value="$(bash -c 'printf "captured value"; exit 41')"
printf 'unexpected-following-marker\n' >"$KILN_TIMING_TEST_MARKER"
SH
cat >"$tmp_dir/substitution-failure-timed.sh" <<'SH'
set -euo pipefail
TIMEFORMAT='KILN_TIMING phase=contract_substitution_failure real_s=%R user_s=%U sys_s=%S'
value="$(time bash -c 'printf "captured value"; exit 41')"
printf 'unexpected-following-marker\n' >"$KILN_TIMING_TEST_MARKER"
SH
run_capture substitution-failure-untimed /bin/bash "$tmp_dir/substitution-failure-untimed.sh"
run_capture substitution-failure-timed /bin/bash "$tmp_dir/substitution-failure-timed.sh"
assert_equal "$tmp_dir/substitution-failure-untimed.status" "$tmp_dir/substitution-failure-timed.status"
test "$(cat "$tmp_dir/substitution-failure-timed.status")" = 41
test ! -e "$KILN_TIMING_TEST_MARKER"
test ! -s "$tmp_dir/substitution-failure-untimed.stderr"
if grep -q '^KILN_TIMING phase=contract_substitution_failure ' "$tmp_dir/substitution-failure-timed.stderr"; then
  test "$(grep -c '^KILN_TIMING phase=contract_substitution_failure real_s=' "$tmp_dir/substitution-failure-timed.stderr")" = 1
fi

cat >"$tmp_dir/substitution-observe-untimed.sh" <<'SH'
set -euo pipefail
status=0
if value="$(bash -c 'printf "captured value"; exit 41')"; then
  status=0
else
  status=$?
fi
printf '%s|%s\n' "$value" "$status"
SH
cat >"$tmp_dir/substitution-observe-timed.sh" <<'SH'
set -euo pipefail
TIMEFORMAT='KILN_TIMING phase=contract_substitution_observed real_s=%R user_s=%U sys_s=%S'
status=0
if value="$(time bash -c 'printf "captured value"; exit 41')"; then
  status=0
else
  status=$?
fi
printf '%s|%s\n' "$value" "$status"
SH
run_capture substitution-observe-untimed /bin/bash "$tmp_dir/substitution-observe-untimed.sh"
run_capture substitution-observe-timed /bin/bash "$tmp_dir/substitution-observe-timed.sh"
assert_equal "$tmp_dir/substitution-observe-untimed.status" "$tmp_dir/substitution-observe-timed.status"
assert_equal "$tmp_dir/substitution-observe-untimed.stdout" "$tmp_dir/substitution-observe-timed.stdout"
sed '/^KILN_TIMING phase=contract_substitution_observed /d' "$tmp_dir/substitution-observe-timed.stderr" >"$tmp_dir/substitution-observe-timed.stderr.without-time"
assert_equal "$tmp_dir/substitution-observe-untimed.stderr" "$tmp_dir/substitution-observe-timed.stderr.without-time"
if grep -q '^KILN_TIMING phase=contract_substitution_observed ' "$tmp_dir/substitution-observe-timed.stderr"; then
  test "$(grep -c '^KILN_TIMING phase=contract_substitution_observed real_s=' "$tmp_dir/substitution-observe-timed.stderr")" = 1
fi

cat >"$tmp_dir/signal-untimed.sh" <<'SH'
set -euo pipefail
printf 'before\n' >"$KILN_TIMING_TEST_MARKER"
/bin/bash -c 'printf "signal-child\n"; printf "signal-sentinel\n" >&2; kill -TERM "$$"; printf "unexpected-child-marker\n"'
printf 'unexpected-following-marker\n' >>"$KILN_TIMING_TEST_MARKER"
SH
cat >"$tmp_dir/signal-timed.sh" <<'SH'
set -euo pipefail
TIMEFORMAT='KILN_TIMING phase=contract_signal real_s=%R user_s=%U sys_s=%S'
printf 'before\n' >"$KILN_TIMING_TEST_MARKER"
time /bin/bash -c 'printf "signal-child\n"; printf "signal-sentinel\n" >&2; kill -TERM "$$"; printf "unexpected-child-marker\n"'
printf 'unexpected-following-marker\n' >>"$KILN_TIMING_TEST_MARKER"
SH
run_capture signal-untimed /bin/bash "$tmp_dir/signal-untimed.sh"
cp "$tmp_dir/failure.marker" "$tmp_dir/signal-untimed.marker"
rm -f "$tmp_dir/failure.marker"
run_capture signal-timed /bin/bash "$tmp_dir/signal-timed.sh"
cp "$tmp_dir/failure.marker" "$tmp_dir/signal-timed.marker"
assert_equal "$tmp_dir/signal-untimed.status" "$tmp_dir/signal-timed.status"
test "$(cat "$tmp_dir/signal-timed.status")" = 143
printf 'before\n' >"$tmp_dir/expected-signal.marker"
assert_equal "$tmp_dir/expected-signal.marker" "$tmp_dir/signal-timed.marker"
assert_equal "$tmp_dir/signal-timed.marker" "$tmp_dir/signal-untimed.marker"
assert_equal "$tmp_dir/signal-untimed.stdout" "$tmp_dir/signal-timed.stdout"
test "$(grep -c '^signal-sentinel$' "$tmp_dir/signal-untimed.stderr")" = 1
test "$(grep -c '^signal-sentinel$' "$tmp_dir/signal-timed.stderr")" = 1
if grep -q '^KILN_TIMING phase=contract_signal ' "$tmp_dir/signal-timed.stderr"; then
  test "$(grep -c '^KILN_TIMING phase=contract_signal real_s=' "$tmp_dir/signal-timed.stderr")" = 1
fi
if grep -q '^KILN_TIMING phase=contract_signal ' "$tmp_dir/signal-untimed.stderr"; then
  printf 'untimed signal case emitted timing output\n' >&2
  exit 1
fi

repository_root="$(cd "$(dirname "$0")/../../.." && pwd)"
python3 - "$repository_root/.github/workflows/ci.yml" <<'PY'
import sys
from pathlib import Path

lines = Path(sys.argv[1]).read_text().splitlines()


def step_lines(name):
    heading = f"      - name: {name}"
    start = next(index for index, line in enumerate(lines) if line == heading)
    end = next(
        (index for index in range(start + 1, len(lines)) if lines[index].startswith("      - name: ")),
        len(lines),
    )
    return lines[start:end]


swift = step_lines("Round-trip Rust engine through standard SwiftUI binding")
flutter = step_lines("Build Trestle, Journal and Engram for iOS with Flutter (UI89 §7)")
assert sum(line.strip().startswith("TIMEFORMAT='KILN_TIMING ") for line in swift) == 44
assert sum(line.strip().startswith("time ") for line in swift) == 42
assert sum('$(time swift build ' in line for line in swift) == 2
assert sum(line.strip().startswith("TIMEFORMAT=\"KILN_TIMING phase=flutter_") for line in flutter) == 3
assert sum(line.strip().startswith("time bash code/scripts/") for line in flutter) == 3

for index, line in enumerate(swift):
    if not line.strip().startswith("TIMEFORMAT='KILN_TIMING swift_run case="):
        continue
    if "platform_effects" in line:
        assert swift[index + 1].strip().startswith("time swift run ")
        continue
    assert swift[index + 1].strip().startswith("time env -u MOSAIC_APP_LIBRARY ")
    assert swift[index + 1].rstrip().endswith("\\")
    continuation = []
    cursor = index + 1
    while swift[cursor].rstrip().endswith("\\"):
        continuation.append(swift[cursor].rstrip()[:-1])
        cursor += 1
    continuation.append(swift[cursor].strip())
    assert continuation[-1].startswith("swift run ")

for line in swift:
    if line.strip().startswith("time xcodebuild test "):
        assert "2>&1 | tee " in line
PY

printf 'Bash timing shell contract passed\n'

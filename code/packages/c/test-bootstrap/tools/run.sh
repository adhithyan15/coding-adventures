#!/bin/sh
# Build and run the test-bootstrap tests (TF01 L0/L1, VER05i PBT, VER06j Fuzz)
# under EVERY available C compiler (pure ISO), via the shared iso-harness
# (code/packages/c/iso-harness), then once more under AddressSanitizer +
# UndefinedBehaviorSanitizer when a compiler can link it.
set -e
SELF=$(cd "$(dirname "$0")/.." && pwd)
cd "$SELF"

# Locate the iso-harness by walking up to the repo dir that contains it.
d="$SELF"
while [ "$d" != "/" ] && [ ! -d "$d/code/packages/c/iso-harness" ]; do
    d=$(dirname "$d")
done
HARNESS="$d/code/packages/c/iso-harness"
if [ ! -f "$HARNESS/lib/iso-lib.sh" ]; then
    echo "iso-harness not found (searched upward from $SELF)" >&2
    exit 1
fi

ISO_INCLUDE="include src tests $HARNESS/include"
export ISO_INCLUDE

if [ "${CI:-}" = "true" ] && [ "$(uname)" = "Linux" ]; then
    ISO_REQUIRE="gcc clang"
    export ISO_REQUIRE
fi

. "$HARNESS/lib/iso-lib.sh"

TF_SRCS="src/tf_types.c src/tf_verdict.c src/tf_tfv.c src/tf_prng.c src/tf_harness.c src/tf_corpus.c src/tf_assert.c"
PBT_SRCS="src/pbt_big.c src/pbt_prng.c src/pbt_val.c src/pbt_budget.c src/pbt_shrink.c src/pbt_gen.c src/pbt_runner.c src/pbt_json.c src/pbt_tfv.c src/pbt_corpus.c src/pbt_hooks.c"
FUZZ_SRCS="src/fuzz_hooks.c src/fuzz_mutate.c src/fuzz_bitmap.c src/fuzz_sig.c src/fuzz_engine.c src/fuzz_corpus.c"
LIB_SRCS="$TF_SRCS $PBT_SRCS $FUZZ_SRCS"

TF_TESTS="test_tf_tfv test_tf_verdict test_tf_harness test_tf_assert test_tf_corpus"
PBT_FUZZ_TESTS="test_big test_prng test_json_tfv test_val test_budget test_engine test_oom test_corpus test_fuzz_corpus test_fuzz_vectors test_fuzz_pinned test_fuzz_engine test_fuzz_oom"
LIBS="-lm"

for t in $TF_TESTS; do
    echo "== $t"
    # shellcheck disable=SC2086
    iso_build_and_run c "tf-$t" "tests/$t.c" $TF_SRCS
done

for t in $PBT_FUZZ_TESTS; do
    echo "== $t"
    # shellcheck disable=SC2086
    iso_build_and_run c "pbt-$t" "tests/$t.c" tests/test_util.c $LIB_SRCS $LIBS
done

# ---- Standalone TF01 self_corpus_runner + warrant_negctl.py (TF01j) --------
inc=""
for dir in $ISO_INCLUDE; do inc="$inc -I$dir"; done
mkdir -p "$ISO_BUILD_DIR"

for cc in $(iso_compilers c); do
    runner="$ISO_BUILD_DIR/${cc}-self_corpus_runner"
    echo "iso-harness: [$cc] compiling self_corpus_runner"
    # shellcheck disable=SC2086
    "$cc" -std="$ISO_CSTD" -pedantic-errors -Wall -Wextra -Werror $inc tools/self_corpus_runner.c $TF_SRCS -o "$runner"
    echo "iso-harness: [$cc] running self_corpus_runner"
    "$runner"
    echo "iso-harness: [$cc] running warrant_negctl.py on self_corpus_runner --sabotage always-pass"
    PY=python3
    if ! command -v python3 >/dev/null 2>&1; then PY=python; fi
    "$PY" ../../../scripts/warrant_negctl.py -- "$runner" --sabotage always-pass
done

# ---- ASan + UBSan pass ------------------------------------------------------
san_flags="-fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer -g"
printf 'int main(void){return 0;}\n' > "$ISO_BUILD_DIR/san_probe.c"
san_ran=0
for cc in $(iso_compilers c); do
    # shellcheck disable=SC2086
    if "$cc" $san_flags "$ISO_BUILD_DIR/san_probe.c" -o "$ISO_BUILD_DIR/san_probe" >/dev/null 2>&1 && "$ISO_BUILD_DIR/san_probe" >/dev/null 2>&1; then
        for t in $TF_TESTS; do
            echo "iso-harness: [$cc +asan+ubsan] $t"
            # shellcheck disable=SC2086
            "$cc" -std="$ISO_CSTD" -pedantic-errors -Wall -Wextra -Werror $san_flags $inc "tests/$t.c" $TF_SRCS -o "$ISO_BUILD_DIR/san-$cc-$t"
            "$ISO_BUILD_DIR/san-$cc-$t"
        done
        echo "iso-harness: [$cc +asan+ubsan] self_corpus_runner"
        # shellcheck disable=SC2086
        "$cc" -std="$ISO_CSTD" -pedantic-errors -Wall -Wextra -Werror $san_flags $inc tools/self_corpus_runner.c $TF_SRCS -o "$ISO_BUILD_DIR/san-$cc-runner"
        "$ISO_BUILD_DIR/san-$cc-runner"
        for t in $PBT_FUZZ_TESTS; do
            echo "iso-harness: [$cc +asan+ubsan] $t"
            # shellcheck disable=SC2086
            "$cc" -std="$ISO_CSTD" -pedantic-errors -Wall -Wextra -Werror $san_flags $inc "tests/$t.c" tests/test_util.c $LIB_SRCS $LIBS -o "$ISO_BUILD_DIR/san-$cc-$t"
            "$ISO_BUILD_DIR/san-$cc-$t"
        done
        san_ran=1
    else
        echo "iso-harness: [$cc] cannot link the sanitizer runtime; skipping the ASan+UBSan pass for it"
    fi
done
if [ "$san_ran" = "0" ]; then
    echo "iso-harness: WARNING no compiler could run the ASan+UBSan pass" >&2
fi

# ---- optional sanitizer-coverage step (VER06j section 4.3) ------------------
sancov_ran=0
for cc in $(iso_compilers c); do
    printf 'int f(int x){return x?1:2;}\nint main(void){return f(0)-2;}\n' > "$ISO_BUILD_DIR/sancov_probe.c"
    if "$cc" -fsanitize-coverage=trace-pc-guard "$ISO_BUILD_DIR/sancov_probe.c" -o "$ISO_BUILD_DIR/sancov_probe" >/dev/null 2>&1; then
        echo "iso-harness: [$cc +sancov] test_fuzz_sancov"
        # shellcheck disable=SC2086
        "$cc" -std="$ISO_CSTD" -pedantic-errors -Wall -Wextra -Werror -fsanitize-coverage=trace-pc-guard $inc -c tests/sancov_target.c -o "$ISO_BUILD_DIR/sancov-$cc-target.o"
        # shellcheck disable=SC2086
        "$cc" -std="$ISO_CSTD" -pedantic-errors -Wall -Wextra -Werror $inc tests/test_fuzz_sancov.c "$ISO_BUILD_DIR/sancov-$cc-target.o" src/fuzz_sancov.c $LIB_SRCS $LIBS -o "$ISO_BUILD_DIR/sancov-$cc-test"
        "$ISO_BUILD_DIR/sancov-$cc-test"
        sancov_ran=1
    else
        echo "iso-harness: [$cc] does not support -fsanitize-coverage=trace-pc-guard; skipping the sancov test for it"
    fi
done
if [ "$sancov_ran" = "0" ]; then
    echo "iso-harness: note: no compiler could run the optional sancov test"
fi

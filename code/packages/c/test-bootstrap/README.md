# test-bootstrap (C)

The C bootstrap testing suite, containing three self-contained pure ISO C layers:

1. **Level 0 Bootstrap Harness & Level 1 Assertions (`test_bootstrap.h`, `tf_*.h`)** —
   TFV v1 parser/encoder, bit-exact IEEE-754 deep equality, SplitMix64 shuffle &
   sub-seeds, closed 15-ID failure vocabulary, `setjmp`/`longjmp` panic/assertion
   containment with `tf_ctx_defer` cleanup, TAP v14 reporter, `TF_EXPECT_*` Level 1
   assertions, and the 85-case `test-bootstrap-v1` self-corpus evaluator +
   `tools/self_corpus_runner.c`. Spec: `code/specs/TF01j-c-test-bootstrap.md`.
2. **Level 2 Property-Based Testing Engine (`pbt.h`)** — conforms to the shared
   `pbt-v1` corpus (`code/specs/fixtures/pbt-v1`, 25 cases) with exact generator
   outputs, exact shrink minimals **and step counts**. Spec:
   `code/specs/VER05i-c-pbt-engine.md`.
3. **Level 3 Coverage-Guided Fuzz Engine (`fuzz.h`)** — conforms to the shared
   `fuzz-v1` corpus (`code/specs/fixtures/fuzz-v1`, 25 cases) and to the 820
   oracle vectors of the Go lane. Spec: `code/specs/VER06j-c-fuzz-engine.md`.

Pure ISO C11/C17, libc only, no extensions and no third-party code. Compiles under
GCC, Clang, and MSVC through the shared [`iso-harness`](../iso-harness/) with
`-std=c17 -pedantic-errors -Wall -Wextra -Werror` (`/permissive- /W4 /WX`).

## Level 0 & Level 1 Quick Example (`test_bootstrap.h`)

```c
#include "test_bootstrap.h"

static tf_verdict_t test_add(tf_ctx_t *ctx, void *user)
{
    (void)ctx;
    (void)user;
    TF_EXPECT_EQ_INT(2 + 2, 4);
    TF_EXPECT_NE_F64_EXACT(0.0, -0.0);
    return tf_verdict_pass();
}

int main(int argc, const char *const *argv)
{
    tf_suite_t suite;
    int rc;
    tf_suite_init(&suite);
    tf_suite_add(&suite, "math/add", test_add, NULL);
    rc = tf_run_main(&suite, argc, argv, stdout, stderr);
    tf_suite_free(&suite);
    return rc;
}
```

Standalone 85-case self-corpus CLI:

```sh
# Normal run (exits 0, TAP v14 1..85)
./_build/gcc-self_corpus_runner

# Sabotage negative-control proof (exits 1, checked by warrant_negctl.py)
python3 ../../../scripts/warrant_negctl.py -- ./_build/gcc-self_corpus_runner --sabotage always-pass
```

## What the PBT engine does

A property-based test checks a *claim about every input a generator can
produce*, not one example. The engine:

1. **generates** candidates from a deterministic SplitMix64 stream (same seed,
   same candidates, in every language lane);
2. **shrinks** a failing candidate to a witness a human can read
   (`[913,-4,77,0,2]` becomes `[8,5,8]`), keeping every generator's bounds;
3. **judges honestly**: zero cases run is never a pass, the reported witness is
   re-verified, a refused or starved check is never a pass, and in CI mode the
   verdict carries no seed and no witness.

## Where it sits

```text
 pbt_check(parent, seed, gen, prop, opts)        pbt_corpus_evaluate(json)
        |                                               |
   pbt_gen: sample + shrink function pointers  <--------+
        |   map filter flat_map one_of frequency list tuple custom
   integrated shrinkers (integer walk, in-place sequence shrinker)
        |
   pbt_budget tree  /  pbt_rng (SplitMix64, FNV-1a)  /  pbt_big (bignum)
```

It sits at L2 of the VER testing pyramid (runtime generative testing), above the
L0/L1 harness (`tf_harness.h`, `tf_assert.h`) and below the prover.

## Example (PBT)

```c
#include <stdio.h>
#include <stdlib.h>

#include "pbt.h"

/* 1 = the property holds, 0 = it fails, negative = the property itself errored. */
static int sum_is_small(void *user, pbt_budget *scope, const pbt_val *v)
{
    long sum = 0;
    size_t i;
    (void)user; (void)scope;
    for (i = 0; i < v->u.list.n; i++) {
        sum += (long)pbt_big_to_i64(&v->u.list.items[i].u.i);
    }
    return sum <= 20;
}

int main(void)
{
    pbt_gen *u8 = pbt_gen_u8();
    pbt_gen *list = pbt_gen_list(u8, 0, 8);       /* constructors borrow: release yours */
    pbt_options o = pbt_options_default();
    pbt_prop prop = { sum_is_small, NULL };
    pbt_verdict v;
    int ok;

    pbt_gen_release(u8);
    o.ci = pbt_ci_from_value(getenv("CI")) ? PBT_CI_ON : PBT_CI_OFF;  /* the caller reads the environment */
    (void)pbt_check(NULL, 42, list, prop, &o, NULL, &v);
    if (!v.passed) {
        puts(v.message);   /* local mode: seed, initial and minimal witness; CI mode: only a digest */
    }
    ok = v.passed;
    pbt_verdict_free(&v);
    pbt_gen_release(list);
    return ok ? 0 : 1;
}
```

## Things worth knowing

- **Integers** are `pbt_big` (a fixed-limb bignum, up to 1000 bits) in the PBT engine, and canonical decimal strings up to 1000 digits in the TFV v1 L0 AST (`tf_value_t`).
- **Single-threaded.** There is no lock and no global state besides the test seams in `pbt_hooks.h` and active-context tracking during `tf_suite_run`. The shrink budget is an explicit `pbt_budget *` parameter.
- **Properties are `const`.** They must not mutate or free the value: the shrinkers hand them views into the working array rather than copies.
- **Errors are values.** Constructors return `NULL`, entry points return a `PBT_E_*` status (or `-1` / `tf_verdict_fail` in L0), and a refused call yields a *failing* verdict, never a pass.
- **No timeout.** A property or L0 test that never returns hangs the run (`property-timeout` is registered but never produced, as in every lane).
- A fixed `CI` redaction caveat applies: `repro-fnv` is a correlation id, not a secret; it can be brute-forced over a small witness space.

## Fuzzing

A fuzzer feeds mutated inputs to a *target* and keeps the ones that reach new
program points ("edges"), so it climbs through nested checks that blind mutation
never would. The whole API is `include/fuzz.h` (prefix `fz_`).

```c
#include "fuzz.h"

/* returns 0 for a pass, nonzero for a crash it DECLARES */
static int target(const uint8_t *d, size_t n, fz_handle *h, fz_crash *out)
{
    fz_edge(h, 1);                          /* report the program points you want guided */
    if (n > 0 && d[0] == 0xFF) {
        fz_edge(h, 2);
        if (n > 1 && d[1] == 0x80) {
            fz_crash_set(out, "bad-header"); /* a short kind ...                */
            fz_crash_push(out, "parse");     /* ... and frame labels, innermost first */
            return 1;
        }
    }
    if (fz_tick(h)) { return 0; }           /* nonzero = step budget gone (timeout) */
    return 0;
}

int main(void)
{
    fz_options o = fz_options_default();     /* seed 42, 1000 iterations */
    fz_report r;
    char line[256];
    int clean;
    if (fz_run(NULL, 0, &o, target, &r) != FZ_OK) { return 2; }
    clean = fz_report_is_clean(&r);
    if (!clean && fz_tap_failure_line(&r, 0, "my_target", 1, line, sizeof line) == FZ_OK) {
        puts(line);                          /* not ok 1 - my_target [fuzz-crash:3a8f19b2] */
    }
    fz_report_free(&r);
    return clean ? 0 : 1;
}
```

- **Coverage source.** The default is *caller-reported edges* (`fz_edge`); a run
  that reported none is labelled `black-box-uninstrumented`, never "guided". An
  optional, **non-ISO** unit `src/fuzz_sancov.c` feeds real compiler edges
  (`-fsanitize-coverage=trace-pc-guard`, label `sancov-trace-pc-guard`).
- **Crashes are declared, not caught.** In-process SIGSEGV/SIGABRT handling is
  out of scope in pure ISO C; L0 tests use `setjmp`/`longjmp` via `tf_ctx_panic`
  and `TF_EXPECT_*` assertions.
- **Budgets are sticky.** `fz_tick(h)` / `fz_reserve(h, n)` return nonzero when
  exhausted and keep doing so.
- **One handle per execution**, retired after the target returns.
- **Private output.** No input byte or seed ever appears in a report string.
- Linux links `-lm` for the fuzz energy schedule (`tf_*.c` requires no `-lm`).

## Building and testing

```sh
sh BUILD              # every compiler found, strict ISO, ASan+UBSan, self_corpus_runner + negctl
sh tools/coverage.sh  # on-demand llvm-cov report (not a gate)
```

# Manchester Baby bounded-run recovery validation

## Purpose

This slice adds an executable proof for the gate-level Manchester Baby's
stateful run boundary. It checks what a caller can observe when a bounded run
stops after a committed store write, and that the caller can safely reject a
bad load, resume, halt, and replay from reset.

## Scenario

Use a 32-word program whose line 0 loads the negative of word 28, line 1
stores the accumulator into word 29, and line 2 stops. Word 28 starts as 42
and word 29 starts as 99.

1. Load the image into the gate-level simulator and functional reference.
2. Run each with a two-step budget. Both return the typed
   `MaxStepsExceeded { max_steps: 2 }` error. The retired LDN and STO remain
   committed: CI is 1, the accumulator is `0xffff_ffd6`, and word 29 contains
   that same value. A bounded `run` is not transactional.
3. Attempt a load at origin 32. Both reject it with `InvalidOrigin`; the full
   state remains equal to the committed post-STO state.
4. Continue each machine with a one-step run. Both halt on line 2 and report a
   one-step trace with the exact instruction and pre/post CI values.
5. A further step returns `Halted` and changes no state.
6. Reset and reload the image, then run with budget 3. The complete result,
   final store, accumulator, CI, halt flag, and all three trace records match
   independently specified values and the functional reference.

The test must verify trace cardinality equals retired steps on each successful
run. It must assert the intermediate architectural state directly rather than
infer it from the reference alone.

## Acceptance

- The focused test covers the error boundary, preserved committed prefix,
  invalid-load atomicity, continuation, halted-step behavior, and deterministic
  reset/replay.
- Exact trace fields include `pc_before`, `pc_after`, instruction word,
  mnemonic, and description for the resumed halt and full replay.
- Existing public simulator APIs and hardware behavior remain unchanged.
- The gate-level crate's BUILD test, Clippy, and rustdoc commands pass in debug
  and release test profiles.

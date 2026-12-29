## Unreleased — P10 widened; the three surviving mutations are killed

- P10 (`tests/release_p10.rs`), from the Fable review:
  - The menu of steps gains GPIO 7 and 8 (one handle dropped from the
    stack), PWM on 15 and DAC on 16 (either side of a byte boundary), PWM
    and DAC on one pin (20), TCP and UDP sockets, and a DNS exchange. The
    HAL models sockets and records each pin's outputs as a set, so one pin
    can carry PWM and DAC at once. Programs run with a constant pool (the
    DNS hostname) through `run_admitted_module_slice`; the runtime has 12
    handle slots.
  - A fifth injected failure: an open whose undoing fails as well, after
    which the port's own fault-stop hook has run and the tokens it stopped
    close with `Ok`.
  - Every case checks the cursor (gone after a fault or a foreground budget
    stop, kept by a background pause) and that a `CleanupFailed` carries
    the offset where the run stopped, taken from the same program's run
    with nothing injected.
  - BVM22's release contract: the whole sweep again on a board whose
    failing writes fail before driving, so releasing what was never driven
    must be `Ok`; and a control HAL that refuses such a release, which
    leaves the board release-pending for good.
- Killed by P10 alone: a foreground budget stop that keeps its cursor; a
  `CleanupFailed` after a halt or budget stop reporting offset 0;
  `dac_release` skipped when the pin's PWM bit is set (as an `else if`, and
  as a guard on the PWM bit); a UDP handle not closed; the pending DNS socket
  forgotten; one DAC bit dropped without a release.

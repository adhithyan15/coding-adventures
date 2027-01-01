## Unreleased — a halted run closes its pin

- The simulated blink test expects the closing `gpio_close:13`: a run that
  halts releases its handles (BVM22).

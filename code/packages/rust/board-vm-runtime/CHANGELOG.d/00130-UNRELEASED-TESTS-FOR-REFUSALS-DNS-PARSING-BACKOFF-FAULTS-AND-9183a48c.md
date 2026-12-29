## Unreleased — tests for refusals, DNS parsing, backoff faults and HAL defaults

- No behaviour change. Eleven unit tests for paths that had none:
  - a read length above `MAX_BYTE_BUFFER_LEN` is refused before the board is
    asked, for I2C read and transfer, SPI transfer and storage read, with the
    limit itself as the boundary case;
  - a `PUSH_BYTES` range longer than a byte buffer is refused;
  - every kind of `Value` survives its slot;
  - the DNS response parser against truncation at every length, a foreign
    transaction id, a query, an error response, missing or non-address
    answers, bad compression pointers and bad labels, and the name forms it
    must accept;
  - DNS exchanges with impossible arguments open no socket;
  - the fallback resolver is not contacted when the primary answers;
  - a backoff sleep that fails ends the exchange, with recovery afterwards
    (the test board can now fail sleeps);
  - a fallback exchange stops at a socket it cannot close, and a reset that
    fails to close it keeps it for the next reset;
  - a closed handle closes nothing, including the slot's next occupant;
  - a board that implements only the required methods refuses the rest.
- `tests/budget_horizon.rs`: the three tests whose programs loop without a
  board call run under a second watchdog (`must_finish`), so that a runtime
  without the backward-jump check fails all seven tests instead of hanging
  the run.
- Lines executed by at least one test: 99.34% (default) and 99.42%
  (`meter-in-memory`) of `src/lib.rs`. `llvm-cov`'s summary reports 94.86%
  and 94.94%, because it counts a generic function by its single best
  instantiation and the tests instantiate the runtime 26 ways; BVM03 has the
  figures and the reconciliation.

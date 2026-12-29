## Unreleased — one capability call sleeps at most 65.535 seconds

- **Behaviour change.** `network.dns.exchange_udp_retry` and
  `network.dns.exchange_udp_fallback` loop and sleep inside one call, with
  the attempt count (`u8`) and the backoff (`u16`) taken from the program's
  stack. A security re-review found that one call could therefore ask for
  255 attempts 65,535 ms apart, 4.6 hours (9.3 with a fallback resolver), on
  any network where the resolver does not answer, which made the stated
  bound "a slice makes at most one waiting call" bound nothing.
- Both calls are now refused with `InvalidBytecode`, before any socket is
  opened and before anything sleeps, when `attempts` is 0 (as before), when
  the call would make more than 8 exchanges (`MAX_DNS_EXCHANGES_PER_CALL`;
  attempts times one resolver, or two with fallback), or when its sleeps
  (one between any two exchanges) add up to more than 65,535 ms
  (`MAX_CALL_SLEEP_MS`, what one `time.sleep_ms` can sleep). The fallback
  call is counted whole, not per resolver. Both constants are public.
- No other capability loops, sleeps or passes a timeout from the program:
  the dispatcher was audited arm by arm and BVM03 ("The wall-time bound")
  lists, per capability, how many HAL calls it makes and what the HAL may
  wait for. The resulting bound is stated there: one capability call takes
  at most 65.535 s plus 32 HAL calls, whose timeouts the board owns.
- `board-vm-host`'s program writers still accept any non-zero attempt count;
  a program they emit beyond the caps is refused by the runtime when it
  runs.
- Tests: the rule against 64-bit arithmetic for every argument; the caps at
  their exact boundaries through the interpreter on a network where no read
  succeeds (at the cap: every attempt used, at most 65,535 ms slept; one
  over: refused with no board event); a sweep asserting no accepted call
  sleeps more than 65,535 ms or opens more than 8 sockets. Negative
  controls are recorded in BVM03.
- Coverage (`cargo llvm-cov` 0.9.0): 4,296 of 4,320 lines of `src/lib.rs`
  are run by at least one test (99.44%; 99.51% under `meter-in-memory`).

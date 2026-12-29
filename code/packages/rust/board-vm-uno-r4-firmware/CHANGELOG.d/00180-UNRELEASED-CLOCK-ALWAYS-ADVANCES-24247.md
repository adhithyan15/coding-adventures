## Unreleased: the clock always advances; one PFS unlock path (#24247)

- `micros()` and `millis()` move on every call even if the cycle counter is
  absent or stopped, so `Wire`'s timeout loop always ends, and update their
  total with interrupts masked.
- The status LED and the LED matrix write pin function registers through the
  same masked `write_pfs` as GPIO.
- BVM26's hardware check times a sleep against the host.

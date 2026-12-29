## [Unreleased] - `boot_timer` follows the manual's AGT rules (#24266)

- Changed: `boot_timer` replaces the order rules it had from memory with the
  RA4M1 hardware manual's (R01UH0887EJ0110 Rev.1.10, cited in the module):
  wait for `TCSTF` after a start and a stop (§23.4.1), `CKS` = 000b and a
  count-source cycle around a `TCK` change (§23.2.6), flags written 0 before
  the start (§23.4.3), leave low-power mode first (§23.2.6), and `MSTPD3` set
  between accesses (§23.4.10). `AgtRegisters` covers every register written.
- Changed: the stop is `TSTART` = 0; `TSTOP`, which clears no status flag, is
  only the fallback for a count that does not follow.
- Docs: the oscillator accuracies and LOCO's stabilisation time are cited
  (Table 48.22) instead of marked "from memory".

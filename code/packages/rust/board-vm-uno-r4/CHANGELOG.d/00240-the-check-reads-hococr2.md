## [Unreleased] - the boot clock check reads the HOCO frequency in force (#24266)

- Fixed: the check read only `OFS1.HOCOFRQ1`, the frequency reset loads.
  `HOCOCR2.HCFRQ1` sets the HOCO's frequency and software can change it
  (RA4M1 hardware manual §8.2.10 p.142), so a 64 MHz HOCO could pass both the
  selection and, with a fast LOCO, the measurement (55.7 MHz). `HOCOCR2` must
  now be 48 MHz; `OFS1` is kept as a cross-check, and a disagreement names
  both.
- Changed: `ClockRegisters` has `hococr2`, `ClockField` gains
  `HocoResetFrequency` (`HocoFrequency` is now `HOCOCR2`'s), and
  `BootClockFault` gains `HocoDisagreement`. The clock report carries
  `HOCOCR2`.

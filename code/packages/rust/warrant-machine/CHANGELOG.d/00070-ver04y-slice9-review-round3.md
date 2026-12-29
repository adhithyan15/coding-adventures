### Changed (VER04y slice 9 review round 3, #21625)

- `discharge::CertificateHook<'h>` has a lifetime, so a hook may borrow a local. It sees the
  `refine` obligation's main solve only, and its documentation now says that.
- Rows for claims of 5 and 8 clocks: a phase-counter adder discharges at rung `checked` with both
  `steps` limits (and the conflict budget) raised, its sabotaged twin is W0818, raising only the
  checker's limit is W0819 and only the driver's is W0816.

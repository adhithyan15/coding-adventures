# load-any

Oracle-driven loader ([VOS-C18](https://github.com/adhithyan15/coding-adventures/issues/23492),
the `-any`): every contract-legal outcome class on demand, for the
section 5.2 fuzz target and X3 evidence. Not shippable (like
`vos-pool-any`).

## Class

**C** (`any` kind, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are values); no `unsafe`, no heap, no floats.

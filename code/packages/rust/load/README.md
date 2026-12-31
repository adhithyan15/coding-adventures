# load

Streaming image-decoder contract ([VOS-C18](https://github.com/adhithyan15/coding-adventures/issues/23492)):
`step(state, byte)` classifies one input byte. Formats (`load-flat`,
`load-elf32`, rung-local EDSAC orders) implement `Loader`; the fuzz
corpus of VOS04 section 5.2 line 8 exercises them.

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are values); no `unsafe`, no heap, no floats.

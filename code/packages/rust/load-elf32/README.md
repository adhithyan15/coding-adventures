# load-elf32

ELF32 image decoder ([VOS-C18](https://github.com/adhithyan15/coding-adventures/issues/23492),
implementation `i2`): validates the header, walks up to 4 program
headers, and streams `PT_LOAD` segment bytes as `Data`. Implements the
`load` contract's `Loader` trait.

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are values); no `unsafe`, no heap, no floats.

# load-orders

Rung-local EDSAC orders ([VOS-C18](https://github.com/adhithyan15/coding-adventures/issues/23492),
[VOS-007](https://github.com/adhithyan15/coding-adventures/issues/23438)):
5-bit tape rows decoding to a byte image. Implements the `load`
contract's `Loader` trait.

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are values); no `unsafe`, no heap, no floats.

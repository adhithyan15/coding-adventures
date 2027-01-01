---
category: Native extensions & FFI
---

# A floating literal in a shared C header changes value under -fsingle-precision-constant

MicroPython's renesas-ra port compiles with `-fsingle-precision-constant`, so in
a header it includes, `4294967295.0` is the float 4294967296.0: a range test
`v <= 4294967295.0` accepted 2^32, and converting that to `uint32_t` is
undefined. A host test with the host compiler cannot see this. Fix: write
bounds as integers cast to `double` (`(double)(UINT64_C(1) << 32)`, tested
with `<`). Build a shared C header with every port that includes it; the
port's `-Werror=double-promotion` was what caught it.

---
category: Rust
---

# A rotation or slot-shift bug is invisible in a straight-line shader, so a teeth test must change a byte whose effect the picture shows

**What went wrong.** The first teeth test for the ROM rotation loaded all eight goldens **unrotated**
and expected at least one to fail the closed form on a seeked line. None did: the goldens are
straight-line programs, so running every instruction one slot late gives the same colours. The test
failed although the comparison was sound.

**The fix.** A teeth test must change something the picture can show. The renderer's test changes
one byte of S1 (`LDI r0,3` to `LDI r0,1`, `0x83` to `0x81`); the colour becomes 16 instead of 48,
and the seeked line must fail. Choose the mutation by its effect on the output, and check that the
mutant fails before you rely on it.

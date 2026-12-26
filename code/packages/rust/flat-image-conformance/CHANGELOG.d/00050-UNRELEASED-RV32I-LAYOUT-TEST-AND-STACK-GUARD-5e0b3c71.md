## Unreleased — the RV32I layout test skips the stack guard constant (#23340)

`main` now checks on entry that its frame does not reach into the image, and
the end address in that check depends on the image length.

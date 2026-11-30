# ftl-checkpoint-lead-erase-intent-slot (Go)

This package places one FTLR checkpoint-lead erase intent frame and the shared
terminal marker on one NAND page. `Program` applies the common deterministic
page-program cut model, and `Inspect` classifies the physical envelope before
it decodes a committed frame.

The slot is 53 bytes: the canonical 52-byte FTLR frame followed by marker
`00`. A cut before acceptance leaves the slot erased. Any accepted prefix,
even an empty prefix, consumes the page opportunity while leaving the terminal
marker erased. Only a complete media image is committed; only `Complete`
reports an acknowledgement.

Run the native package checks with `BUILD`; `BUILD_windows` contains the same
portable Go command list. `tools/check_mutations.py` runs isolated controls for
the terminal marker, envelope-first inspection, and acknowledgement boundary.

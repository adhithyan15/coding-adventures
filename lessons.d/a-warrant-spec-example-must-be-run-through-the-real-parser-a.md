---
category: Testing & coverage
---

# A Warrant spec example must be run through the real parser: a model body cannot start on the line after its equals sign

**What went wrong.** VER04w section 3.1 showed `model add_c(..) -> Bits<5> =` with its
body on the next, indented line. The existing Warrant parser requires a `model` body
to start on the line of its `=`, so the specification's own headline example was W0001.
Nobody had parsed it: slice 2 had no checker to run it through.

**The fix.** Slice 3 turned the example into the fixture `pos-nibble-alu.warrant` and
ran it through `parse_hardware_document` and `check_hardware`; the failure showed the
layout rule. The specification now writes the body on one line.

**Do differently.** When a specification quotes a complete document, put that exact
text in a fixture the same slice that makes it checkable, and keep the text in the spec
byte-for-byte equal to the fixture. A snippet that no tool has read is a guess.

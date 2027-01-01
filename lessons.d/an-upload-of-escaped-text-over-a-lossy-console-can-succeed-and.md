---
category: Testing & coverage
---

# An upload of escaped text over a lossy console can succeed and be wrong: read back a checksum

`bvm-bench espruino-put` writes files by sending JavaScript with the bytes as
`\xNN` escapes. Every statement got its success reply, so the first version
treated that as proof. One upload then failed with "Invalid escape
sequence": input had been damaged on the way in (Espruino 2v29 guards its
input buffer with an empty `jshInterruptOff`, the likely cause). A loss that
removes a whole `\xNN` group instead would still parse, write, and report
success, leaving a wrong program on the board to be measured.

The fix: after writing, compare the board's `E.CRC32` of each file with the
host's, retry the whole upload a bounded number of times, and report how many
attempts it took. A fake console fault that silently drops one group proves
the check is what catches it.

Do differently: when the receiver parses what you send, a success reply shows
that something was accepted, not that it was what you sent. Read it back.

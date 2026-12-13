---
category: Cross-platform & Windows BUILD_windows
---

# A test that writes a file whose name holds control characters fails on Windows, which forbids them

**What went wrong.** `ingot4-proofs`'s `a_receipt_path_with_control_characters_is_escaped_in_the_report` asked `gen-cpu` to write a receipt at `r\nconflicts 0 OK\x1b[2J.txt` and expected success, then checked that the report line escaped the path. Windows forbids characters 1–31 in file names, so on `build (windows-2025)` the write failed ("invalid filename"), exit 2, and the test's `(0, true)` assertion failed. Linux accepts the name, so every local run passed.

**The fix.** On Windows (`cfg!(windows)`), the test asserts the refusal instead: a non-zero exit, no raw control character in either stream, and the path's `\n` escaped in the error line. The success-line check still runs on every other OS.

**What to do differently.** A hostile file name test is only portable where the name is legal. Branch on the platform and check the error path's escaping there, rather than assuming the write succeeds. Remember too that `\ / : * ? " < > |` are also forbidden on Windows.


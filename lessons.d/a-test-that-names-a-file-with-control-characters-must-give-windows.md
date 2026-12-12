---
category: Cross-platform & Windows BUILD_windows
---

# A test that names a file with control characters must give Windows a name it accepts

**What went wrong.** `ingot4-proofs` added a test proving that the receipt path
is escaped on stdout. It wrote a receipt named `"odd\nname\e[31m\u{202e}.txt"`.
Linux and macOS accept that name. Windows refuses any file name containing
characters 0x00-0x1F, as well as `<>:"/\|?*`. So `gen` failed with "cannot
create the temporary file" and the test failed on `build (windows-2025)` only
(PR #21124).

**Fix.** The test runs a list of cases. On every OS it uses a name that is
legal everywhere but still needs escaping: a bidi override `\u{202e}` and a
zero-width space `\u{200b}`, both of which `escape_debug` escapes. On Unix it
also keeps the newline and ESC name. Mutating the fix away still fails the test
on both name sets.

**Do differently.** When a hostile-input test creates a file whose name carries
the hostile bytes, use invisible Unicode characters that are legal on every OS,
and add the control-character case only under `cfg!(windows) == false`. Do not
drop the escaping check on Windows.

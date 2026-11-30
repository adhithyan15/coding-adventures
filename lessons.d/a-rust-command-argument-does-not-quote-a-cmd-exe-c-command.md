---
category: Cross-platform & Windows BUILD_windows
---

# A Rust Command argument does not quote a cmd.exe /C command tail

`Command::args` uses Windows process argument quoting, but `cmd.exe /C` then
parses its command tail again using shell rules. A junction test that passes a
path as an argument can therefore fail on Windows or accidentally test a
different path, especially when the temporary directory contains spaces or
shell metacharacters.

For a fixed `mklink /J` test command, pass paths as typed `OsStr` environment
values and use a fixed raw command tail with `/D /V:OFF /S /C`. Do not interpolate
path text into the tail. Normalize only recognized verbatim drive-rooted and
UNC prefixes, and reject unexpected namespaces, quotes, and control characters
at the boundary. Capture and report the process status, stdout, and stderr, then
inspect the created entry with `symlink_metadata` and assert that it is actually
a reparse point before testing the path-safety behavior.

Use a test directory containing spaces, `&`, `!`, and a literal `%NAME%` to
exercise one-pass environment expansion. Keep the security assertions on the
external target data as well as the command-success assertion; a successful
`mklink` call by itself does not show that the intended junction was created.
When checking the `/S` wrapper bytes, strip only its leading and final outer
quote; the target operand's closing quote is the byte immediately before that
final wrapper quote and must remain in the checked command.

When isolating a library unit test in a package that also has custom test
binaries, select `cargo test --lib <filter>` (or a specific `--test` target).
A package-wide filter can be forwarded to a custom binary's argument parser and
fail before the intended test runs.

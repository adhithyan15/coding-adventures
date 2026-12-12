---
category: Repo policy / workflow reminders
---

# Preserve an addition prefix on every multiline patch source line

The first compiler-selftest file patch embedded a shell loop in a Python
multiline string. One newline was followed by a bare done line instead of an
addition-prefixed line, so apply_patch rejected the entire file before writing.
Use a raw JavaScript template for patch text and preserve the patch marker on
every physical source line. Inspect the actual patch result before running
commands that depend on the new file; a rejected patch is not an implementation.

Raw templates still have delimiters: a later documentation patch containing
literal Markdown backticks broke the JavaScript call before execution. Keep
template delimiters escaped or use a representation without those delimiters
(such as indented code examples). Verify the whole tool script parses.

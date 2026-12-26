---
category: Rust
---

# A test that removes temporary paths from output must also remove their escaped Windows spellings

A path quoted inside a message that is then JSON-encoded has its backslashes
doubled twice. PR #22891's annotation deletion check replaced only the plain
spelling of each temporary root, passed on macOS and failed on Windows for twelve
programs. Replace the escaped spellings too, and test them with a literal Windows
path so every platform runs the case.

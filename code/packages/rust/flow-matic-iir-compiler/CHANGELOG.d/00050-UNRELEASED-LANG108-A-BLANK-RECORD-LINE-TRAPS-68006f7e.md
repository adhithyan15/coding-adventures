## Unreleased — 2026-12-26 — LANG108: a blank record line traps

Since the I/O cutover, integer input parses each record field in the core prelude, which refuses a line with no digits. A blank record line now traps where the old builtin read it as a value.


---
category: Rust
---

# Tests under src/ count towards a crate's capability manifest; keep tests that start threads or touch the host under tests/

The capability analyzer scans `src/` including `#[cfg(test)]` modules, and does
not scan `tests/`. Moving `board-vm-session`'s serial unit tests into `src/` of
another crate moved their `thread::spawn` and channel waits into that crate's
detected capabilities (and they had been failing the session's analyzer step
unnoticed). Separately, `board-vm-serial`'s manifest had prose such as "serial
device paths such as ..." as a target, which the analyzer rejects, and nothing
ran the analyzer on it.

What to do differently:

- Put tests that start threads, sleep or open devices under `tests/`; give them
  what they need through the public API. Do not declare a capability for a test.
- After moving code or tests between crates, run the analyzer on both crates.
- A manifest target is one path or glob (`/dev/tty*`), one entry each.

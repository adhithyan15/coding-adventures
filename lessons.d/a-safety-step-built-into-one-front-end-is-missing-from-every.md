---
category: Rust
---

# A safety step built into one front end is missing from every other one, so put it below all of them

Start-up synchronisation (`00`, HELLO with a fresh nonce) was written in
`board-vm-session`. `board-vm-cli` sits below the session and opened the same
serial ports without it, so a half frame in the board's decoder failed the
CLI's first command. It could not call up: that would be a dependency cycle.

The fix moved the code to `board-vm-serial`, under both. When a step is needed
by every user of a resource, put it in the crate that owns the resource, and
list the other openers of that resource to check each one.

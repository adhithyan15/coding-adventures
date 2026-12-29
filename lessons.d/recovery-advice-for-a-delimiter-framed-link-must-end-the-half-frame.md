---
category: Rust
---

# Recovery advice for a delimiter-framed link must end the half frame before asking again, and say what it cannot cancel

`board-vm-serial` told callers to recover from a failed send by sending
`HELLO` with a fresh nonce. A send that timed out can leave the front of a
frame in the board's decoder, so that `HELLO` is glued to it and rejected.
`board-vm-session` already sent a `00` first; the lower crate's advice did not.

Write recovery as a recipe (clear queued output, lone delimiter, then the
probe), test the recipe against a pty holding half a frame, and state what it
leaves running: a probe cancels nothing the far end already received.

The same review found `set_break`'s "drain, then break" two steps unlocked
against clones. When a guarantee depends on the caller not doing something,
write that on the method.

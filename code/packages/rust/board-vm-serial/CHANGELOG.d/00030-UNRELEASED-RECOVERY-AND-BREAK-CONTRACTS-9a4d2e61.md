## Unreleased — recovery after a failed send, and the `set_break` contract

- Documentation only; no behaviour changes. The recovery advice said to send
  `HELLO` with a fresh nonce. After a truncated write that `HELLO` is glued to
  the half frame and rejected: the recipe is now clear the output buffer,
  write a lone `00`, then `HELLO`. It also says that none of this cancels what
  the board already received, and that `HELLO` stops no background program.
  `board-vm-session` already sends the `00` before every start-up `HELLO`.
- `set_break` now documents that no clone may write while it runs.
- New pty test `a_lone_delimiter_ends_a_half_frame_before_the_next_one`.

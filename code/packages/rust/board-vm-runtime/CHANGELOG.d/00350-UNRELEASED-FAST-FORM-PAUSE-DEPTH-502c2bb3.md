## Unreleased: a pause reads its depth from the word

- Check-point words record the operand stack's depth, so a paused fast run
  replays nothing. A backward conditional jump's condition is made home
  first, one `MOV` more in a counted loop.

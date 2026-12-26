## 0.5.3 — panic signatures keep distinct defects apart and leak nothing private

- A message with an unbalanced bracket or quote keeps its text (digit runs
  only are replaced) instead of losing everything after the opener.
- A message cut at 4 KiB now has the same signature as its uncut form, so an
  input echoed into a long panic message is minimized all the way.
- Non-string payloads have the frame `msg-nonstring`, apart from a string that
  spells the placeholder.
- A private campaign's frame is the constant `msg-private`, not a hash of the
  message.
- Documented: targets must be restartable after a panic, and a destructor
  looping on `tick()` during unwinding is not stopped.

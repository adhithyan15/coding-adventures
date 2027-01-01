---
category: Repo policy / workflow reminders
---

# Never paste a bench board's hardware identifiers into fixtures; use an obviously made-up value of the same shape

Upload-tool output captured from a real board was pasted into Rust test
fixtures, port name and all. That name carries the board's USB serial number,
which identifies one physical device and was committed to a public repository,
where it stays in the history even after the fixture is fixed.

What to do differently:

- Before committing captured tool output, replace serial numbers, MAC
  addresses and similar identifiers with values that are visibly invented,
  such as `/dev/cu.usbmodemFAKE0000000001`. Keep the shape the parser needs.
- `git grep -E "usbmodem[0-9A-F]{8,}|usbserial-[0-9A-F]{6,}"` before pushing
  a change that adds captured output.

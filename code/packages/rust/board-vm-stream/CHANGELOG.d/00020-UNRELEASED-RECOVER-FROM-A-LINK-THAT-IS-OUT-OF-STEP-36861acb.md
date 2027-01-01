## Unreleased — Recover from a link that is out of step

- Fixed: after a timeout, a late or duplicated reply left every later exchange reading the previous one's answer. Replies to already-sent request ids are now skipped.
- Fixed: the tail of an oversized frame was read as the next reply. It is now discarded up to its delimiter.
- Fixed: a half-written request was glued to the next one. A delimiter is now sent first.
- Lone delimiters are ignored; `Interrupted` is retried a bounded number of times. Every skip and discard loop has a fixed bound.
- Added fault, property and fuzz tests over `board-vm-link-faults`, each with a recorded negative control.

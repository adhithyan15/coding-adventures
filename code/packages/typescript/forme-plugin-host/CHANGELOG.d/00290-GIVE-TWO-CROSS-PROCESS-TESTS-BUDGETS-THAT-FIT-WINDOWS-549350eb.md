- Give two cross-process `tests/host.test.ts` cases budgets that fit loaded
  `windows-2025` runners (#22690). The SDK end-to-end test copies 104 built
  files and starts a fresh Node child: about 130 ms on Linux, cut off at
  Vitest's 5000 ms default on Windows, where a file-heavy test here ran about
  67 times slower. It now has a 30 s budget and a 15 s handshake deadline.
  The capability-stream cap test makes 65 round trips in one `stage.run`, and
  now has a 10 s request deadline; every other test keeps 1000 ms. Not a
  regression: neither child imports the packages changed since, and Linux
  timings are unchanged with them reverted. No source change.


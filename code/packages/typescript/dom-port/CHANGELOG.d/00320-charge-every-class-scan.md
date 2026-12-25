## Unreleased

- Security (CWE-770, CWE-400): a `class` scan was charged
  `floor(length / 64)` steps, so values under 64 characters were scanned free:
  3 million scans ran under a budget of 100,000. Each scan now costs one step
  more.

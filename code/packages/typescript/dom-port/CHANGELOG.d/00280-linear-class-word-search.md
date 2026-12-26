## Unreleased

- Security (CWE-407): matching a class name with `indexOf` and an edge check
  was quadratic when the name overlapped itself in a long value (about 0.5 s
  for one element, charged as 16k steps). The value is now walked word by word.

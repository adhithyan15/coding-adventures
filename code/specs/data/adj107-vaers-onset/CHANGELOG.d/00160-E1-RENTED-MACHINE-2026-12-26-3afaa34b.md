## E1: where E trains and where the single test run happens (2026-12-26)

- Dated amendment (README 19.20, owner decision): arm E trains on a rented x86 Linux
  machine, and the single test run happens there, with every arm scored in one place.
  Torch is never installed on the owner's Mac. 19.18 and the 19 status point to it.
- Cost is reported per hardware.
- Recorded as open, not decided: A-arm results can differ between arm64 and x86; the
  Mac's JAX (0.12.1, Python 3.12) cannot share an interpreter with arm E's pins (Python
  3.10); and the adjudication files must leave the machine before it is wiped.
- No code, bar, criterion, model or budget changed.

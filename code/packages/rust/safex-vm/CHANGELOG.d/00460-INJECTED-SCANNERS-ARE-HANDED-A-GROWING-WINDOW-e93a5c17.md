### Injected scanners are handed a growing window

- Cutting the text at the budget bounded one call. A scanner that stops early
  is asked again, and one that reads all it is given could read the remaining
  budget once per character: a text alone could drive about 5 x 10^11 unmetered
  reads, half the square of the largest input. An injected scanner is now handed 64 bytes at first,
  twice as many after it used them all, and otherwise twice what it passed. The
  total is linear. Answers, `Usage` and errors do not change, and the built-in
  scan is handed what it was.
- Tests: the total on a text of near misses and on one with none, with the
  budget's cut alone as the control; the cap check on its own again, since the
  cut had left a landing past it outside the text.

### An injected scanner is handed the text from the offset only

- The growing window bounded reading from the offset on, but all the text before
  it was still handed over, so a scanner that read the whole of it did
  quadratic work. It is now given the bytes from the offset to the cut, with 0
  as its offset. Answers, `Usage` and errors do not change, and the
  `StartScan` signature is the same.
- Tests: the offset and length of every recorded call; the landing-before-the-
  offset check asked directly, since the VM's offset is now 0; starts that look
  back ask no scanner.

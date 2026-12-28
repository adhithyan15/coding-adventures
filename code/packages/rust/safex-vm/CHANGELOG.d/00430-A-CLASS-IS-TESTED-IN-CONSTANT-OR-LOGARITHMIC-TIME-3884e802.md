### A class is tested in constant or logarithmic time

- A class test no longer compares every range. An ASCII character is one bit
  of a map made at compile; any other is a binary search of the sorted ranges.
- The charge is unchanged: 1 plus the class's ranges, before the test. The
  maps (16 bytes a class) are not counted in the program's bytes or compile
  steps, so no budget edge and no `Usage` moves (SAFEX21 §12.1).
- Tests: against the linear scan on generated classes and on Unicode `\d` and
  `\w`, with four wrong edges as controls; the charge in a step and in a
  window.

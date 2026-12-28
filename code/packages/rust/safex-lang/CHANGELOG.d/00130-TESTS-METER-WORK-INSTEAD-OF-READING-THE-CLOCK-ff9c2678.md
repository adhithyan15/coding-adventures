## Tests meter work instead of reading the clock

- No test judges wall-clock time any more. A time limit failed on a loaded
  machine for no defect, and under `sh -e` that skipped every later test
  binary.
- A stop list is checked once however often it is used: the language rules
  count the pairs of stops compared, and `observe::stop_comparisons` (behind
  the test-only `observe` feature) reports them.
- The memory, hostile-source, module and fuzz tests bound the bytes allocated
  in all. That sees long work which allocates, and only that: work that burns
  time without allocating is not measured by them.
- The swapped-name test asks the opened file for `O_NONBLOCK` with `fcntl`
  and no longer waits twenty seconds for the open of a pipe.

## Unreleased — the coverage run no longer fails `lost-dir`

- Under `tests/run.sh --coverage` (what `BUILD` runs) the case `lost-dir`
  failed with `the case did not reach close`. The instrumented copy of
  `bvm.awk` wrote its hit list to the awk variable `covfile`; this case did
  not pass `-v covfile=`, so the END block died with "null file name" and
  status 2 after the program had already succeeded. The case discarded its
  output, so the reason never showed.
- The instrumented copy now takes the file name from the exported
  `BVM_COVFILE`, so no call site can forget it. New case
  `instrumented-status` checks that instrumentation leaves a successful exit
  status alone, and `lost-dir` prints its status and output when it fails.

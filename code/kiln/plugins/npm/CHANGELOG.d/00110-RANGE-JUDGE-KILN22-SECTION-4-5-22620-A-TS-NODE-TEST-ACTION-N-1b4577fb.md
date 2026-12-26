- Range judge (KILN22 section 4.5, #22620): a `ts-node-test` action now also
  gates each source on the share of its mapped positions that V8's raw block
  ranges show as run (95%), and on every function having run. Unexecuted code
  with no mapping counts against the file. The line, branch and function floors
  are unchanged. New failures: `range-coverage`, `range-uncalled-function`,
  `range-not-measured`, `range-unreadable`. "Covered" is what V8 reports as
  executed; some skipped code reads as covered (listed in the README).

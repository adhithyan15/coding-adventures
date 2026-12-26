- Fourth review: an uncalled function on one line passed, so every function
  must be called (`function-coverage`). The 95/95 gate counts lines, branches
  and functions as Node reports them, so it catches missing tests but not code
  deliberately hidden on a line inside a called function; a range-based judge
  using raw V8 coverage is tracked as follow-up work.

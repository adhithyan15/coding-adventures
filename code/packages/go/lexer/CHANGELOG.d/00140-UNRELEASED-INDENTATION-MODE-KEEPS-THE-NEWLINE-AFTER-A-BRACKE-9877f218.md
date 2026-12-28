## [Unreleased] - indentation mode keeps the NEWLINE after a bracket

### Fixed

- A newline inside brackets no longer marks the next line as a line start, so
  the NEWLINE that follows a closing bracket on its own line is emitted
  (`x = (1\n)\n-5` had lexed as `x = (1) - 5`).
- A string token such as `"("` no longer changes the bracket depth.


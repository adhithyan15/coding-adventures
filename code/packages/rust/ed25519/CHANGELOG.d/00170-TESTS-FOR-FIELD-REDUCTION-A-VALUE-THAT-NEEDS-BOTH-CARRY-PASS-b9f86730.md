- Tests for field reduction: a value that needs both carry passes, and a source
  check that field reduction and its mask select contain no branch. The check
  does not see branches the compiler might introduce.

- Tests: the never-ending replay test ran about six million frame decodes and
  could outlast ExUnit's 60 s limit on a loaded machine (133 s at a load
  average of 100). It now injects a 250 ms synchronisation window into its
  fake clock. The flood and the assertions are unchanged.

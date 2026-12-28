- For the pilot gate (KILN22 slice 2): the pack implements `Comparer`, reading
  the TAP and coverage files a package's `BUILD` leaves, and names the test
  file pattern, the test tooling that is part of the judge and its further gate
  paths. It also implements `LocalDependent`, naming each `file:` dependency;
  a name taken from two places is refused.

## Unreleased: AWK and fixture packages can be hashed

- A build that reached an AWK package or a fixture package stopped with
  `HASH_PACKAGE_FAILED`: both were `unknown`. `awk` is now a discovered
  language, and these two kinds of package are hashed whole. Other
  unclassified packages are still refused.

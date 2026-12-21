- The `process-hardening-probe` test child, and tests that read the result
  from outside the hardened process:
  - the zero limit;
  - non-dumpable, against a dumpable control;
  - root-owned `/proc/<pid>/mem`, against a control when not run as root;
  - the process can still list its own fds;
  - an exec'd child is dumpable again but keeps the zero limit.

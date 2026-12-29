### Fixed

- **A Starlark BUILD that does not evaluate no longer runs as shell** (#24203).
  A file identified as Starlark that had a syntax error was run line by line in
  the shell, with only a warning, and could even pass. Its package now fails
  with `STARLARK_EVAL_FAILED`, the file and the first error line:
  - a run that would execute it exits 1, and its dependents are not run;
  - `-dry-run` lists it as `FAILED`, not `WOULD-BUILD`;
  - `-emit-plan` writes no plan that would run it, and `-emit-kiln-graph`,
    which describes every package, writes no export;
  - a plan that carries it unselected records `eval_error`, so a worker forced
    to run it fails it too.
- The Starlark file evaluated is now the one identified. A broken `BUILD_linux`
  beside a `BUILD` with no commands used to run as shell, because `BUILD` was
  evaluated instead. A platform file laid over another (a plan worker's
  `BUILD_windows`, the planner's per-platform views, the Kiln export) is
  classified and evaluated the same way.
- `-consumer-baseline-root` is refused unless git's directory there is the one
  the root's own `.git` names. An empty `.git` directory in a subdirectory used
  to pass, and git then answered from the checkout above.

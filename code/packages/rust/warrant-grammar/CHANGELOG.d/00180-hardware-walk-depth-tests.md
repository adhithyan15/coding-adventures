# Depth-cap tests past the parser's ceiling

- New `tests/hardware_walk_depth.rs` pins the checker's and evaluator's own depth caps, which
  the parser's tree-depth bound (issue #21525) makes unreachable from source text. On a 2 MB
  thread, in debug and release:
  - At `max_depth: MAX_DEPTH_CEILING` (128), the deepest tree the parser returns,
    `check_hardware` and `check_warrant` refuse a 128-term chain with W0602
    (`DepthBudgetExceeded`), and both evaluator lanes (`run_hardware_examples`,
    `Evaluator::eval`) refuse it with W0703 (`RecursionDepthExceeded`).
  - A hand-built tree 4,097 and 30,000 levels deep (a parsed chain with more `+` nodes grafted
    on) gets W0602 from `check_hardware` (the hardware walk's 256 cap) and from `check_warrant`
    (the identifier pass's 256 cap), and W0703 from the evaluator. A 16-level graft checks
    cleanly, so the refusals are about depth. Putting the walk's old 4,096 cap back makes the
    4,097 case abort with a stack overflow, so the test catches the original bug.
- BUILD and BUILD_windows run the new test with `--release` as well.
- No source change: the overflow reported against `check_hardware` was already fixed on main
  by the parser's tree-depth bound and the 256 walk cap.

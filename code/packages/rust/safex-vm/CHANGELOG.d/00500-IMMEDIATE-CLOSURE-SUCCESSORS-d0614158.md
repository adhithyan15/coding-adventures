# Keep closure dispatch and immediate successors on the common path

- Inline closure dispatch and small state/budget helpers; separate equality's
  progress-map accounting from the ordinary generation-mark check.
- Keep a single immediate successor locally. Only pending alternatives use
  the closure stack, in the same priority order.
- Preserve deduplication, memo checks, trace events, captures, match cuts,
  per-instruction charges and conservative branch/workspace reservations.
- Compare 5,642 ordinary small accounting cases with the pre-optimization
  engine: identical results, captures, usage and typed budget errors. Measure
  throughput separately with the unchanged H1 workload/judging rules.

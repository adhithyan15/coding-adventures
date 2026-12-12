- Index the validated package-root BUILD fronts once per snapshot, preserving
  nearest runnable and empty selections while avoiding repeated whole-front
  scans for each package root.
- On a local Linux/amd64 Go 1.26.1 run over the repository checkout, a
  same-worktree control-to-candidate pair measured graph-plus-steps export at
  32.873s to 30.386s and the three-shard all-language plan at 33.516s to
  29.001s. The graph, steps, and plan outputs were byte-identical. These are
  metadata-export phase measurements, not cold-build or hosted-CI wall times.

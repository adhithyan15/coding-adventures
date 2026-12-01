---
category: Testing & coverage
---

# An empty proc task children file does not mean a process tree has no descendants

The S19 timing sampler walked `/proc/<pid>/task/*/children` and reported roughly
30 MiB as the Go test command's process-tree peak. On this host those virtualized
`children` files were empty even while `ps` showed `build-tool.test` as a live
child of `go test`. The sample included only the parent, so it could not support
a process-tree memory claim.

Before using descendant RSS in a performance decision, validate the walker on
the actual host against a known live child and a parent relationship such as
`ps`'s PPID. If the procfs view omits that child, mark the memory sample invalid
and make no per-run memory claim. Do not replace a missed-child check with a
full `/proc` crawl every few hundred milliseconds during timing: that adds
measurement load and can change the result. Test a lower-overhead sampler
outside the timed run, or omit process-tree memory from the comparison.

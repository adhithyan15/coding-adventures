### Fixed: a runtime thread in the helper root no longer voids a recording (#22697)

On a loaded machine `kiln record prepare` and `record step` failed at random
with `trace-incomplete:helper-activity`. The sandbox helper is a Go program,
and its scheduler can start an OS thread after the init child has been spawned,
however many threads were warmed first. The parser treated that `clone` as a
forbidden call by the root.

It was not the harness: the same trace would void a real `record step`.
Reproduced with `kiln sandbox-exec -- true` under `strace` on a loaded 4-CPU
machine (1 refusal in 8,000 or fewer runs; the captured trace is now
`internal/trace/testdata/root-thread-after-spawn.strace`).

- The root group may now make a successful `clone`/`clone3` with
  `CLONE_THREAD`, known flags, and neither `CLONE_UNTRACED` nor `CLONE_NEW*`
  after the spawn (KILN04 D51). Every other call after the spawn is still
  `helper-activity`, the new thread's own calls included.
- `RecorderVersion` is 23: the accept set grew.

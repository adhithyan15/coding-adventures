# B+ page reuse plan

This package prepares the one ownership-cell WAL update that must precede
clearing a retired B+ page. It captures one Ready checkpoint and complete WAL
prefix, fences both the target and mapped ownership cell against every current
WAL image and the complete live tree, reads the ownership state, and encodes
the next reusable state. It only plans records: it never writes or flushes.

The caller must hold a stable serialized device view through the later clear
and ownership publication. A later phase re-captures the device after restart
or any refused operation.

```go
plan, err := storagebpluspagereuseplan.Prepare(device, log, data, checkpoint, request)
```

Run the package checks with the three commands in `BUILD` or `BUILD_windows`.

# NAND in-service read faults

This package records physical NAND blocks that become permanently unreadable
after a device is configured. It is an immutable, standard-library-only leaf.
It does not change factory-defect metadata or allocation state.

`New` accepts the bounded geometry from DB04c2. `MarkUnavailable` returns a
successor profile, leaving the earlier value readable as an earlier snapshot.
`CheckRead` validates configuration, block, then page before applying the
unavailable-block result. `UnavailableBlocks` returns a sorted detached list.

```go
profile, err := nandinservicereadfaults.New(8, 64)
if err != nil {
    return err
}
afterFault, err := profile.MarkUnavailable(3)
if err != nil {
    return err
}
_ = profile.CheckRead(3, 0)     // nil: the original snapshot is unchanged
_ = afterFault.CheckRead(3, 0) // ErrBlockUnavailable
```

## Verification

From this directory, `sh BUILD` runs coverage, race and vet checks. The
bounded test model enumerates every unavailable mask through four blocks and
checks all addresses before and after marks and idempotent retries. Seeded
histories and `FuzzProfileHistories` compare the immutable API with a separate
set-membership model. Run a local coverage-guided campaign with:

```sh
go test -run '^$' -fuzz=FuzzProfileHistories -fuzztime=30s
python3 tools/check_mutations.py
```

The clean-controlled mutation check changes the block boundary, drops a
failure at the final index, aliases a predecessor mask, and reverses address
validation precedence.

The retained bounded suite checks 196 mask-building marks and 12,600 address
observations, then runs 5,000 seeded histories of 40 commands each. The
acceptance fuzz smoke completed 152,998 executions in 21 seconds. Native
coverage was 100% of statements. The race and vet commands passed. Linux/386
tests ran under QEMU and the Windows/amd64 test binary cross-compiled. The
Windows command list remains unexecuted on Windows in this environment.

# storage-wal-frontier-session

`storage-wal-frontier-session` opens one durable banked-WAL device, runs its
phase-based recovery, and then serializes page reads, commits, epoch advances,
and later recovery through one `RecoverableGate`. The session does not expose
the device binding; callers use its methods for the lifetime of the session.

`Open` returns a session only after durable recovery succeeds. `ReadPage`
returns detached data. `Commit` and `Advance` preserve lower reports and errors.
If a failed write or flush leaves the device uncertain, foreground operations
are fenced until `Recover` installs a fresh same-geometry view and completes
phase-based recovery. The caller must keep the underlying storage exclusive to
the session for its lifetime.

Bootstrap a new device into epoch one with the admitted frontier initializer
before calling `Open`. An uninitialized device is returned as a lower recovery
refusal; `Open` does not infer whether vacant media is new or damaged.

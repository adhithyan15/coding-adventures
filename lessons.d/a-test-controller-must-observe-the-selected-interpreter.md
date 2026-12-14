# A test controller must observe the selected interpreter

An installed-profile controller can accept a mislabeled runtime when its
version, ABI, and platform fields come from a fixture or caller label while
the executable comes from a separate path. A passing artifact test then
describes neither the selected executable nor a verified runtime.

Before constructing an installed command plan, resolve the selected
executable, record its path, mode and digest, and query that same path with a
fixed bounded subprocess invocation. Derive the reported runtime fields from
that query, compare them with the profile's declared pin, and recheck path and
file identity around each command. Reject non-Linux hosts before starting a
probe process when the installed profile is Linux-pinned; keep pure plan
preflight available there. On Linux, use an owned process group and
terminate same-group children on completion or rejection so a timed-out probe
does not leave a running descendant. Keep the group leader unreaped while
deciding whether a same-group process still exists; that pins the process-group
ID and avoids signaling an unrelated group after PID reuse. Bound TERM/KILL and
reap waits, and refuse if cleanup cannot be observed. Retain a negative test
that selects a real different interpreter and proves the controller rejects
the mismatched pin, plus clean-group, path-change and descendant-cleanup
controls.

This binds the report to the selected file bytes and observed process output.
It does not contain a deliberately detached or kernel-stuck child, establish
who built that executable, or attest its runtime claims; those limits belong
in the qualification record.

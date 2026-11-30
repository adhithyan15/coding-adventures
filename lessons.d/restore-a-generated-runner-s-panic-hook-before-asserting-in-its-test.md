# Restore a generated runner's panic hook before asserting in its test process

When a generated harness installs a process-wide quiet panic hook, a later
assertion in the test binary can fail without printing its panic message. Save
the current hook with `std::panic::take_hook`, run the harness, and restore the
hook before checking the exit status or the emitted manifest. In the D171b
paired-writer fixture this exposed a stale expected observation count after
the actual writer had completed successfully.

Keep the runner and its host assertions in an isolated integration-test binary
when the harness also owns process-global publication state or environment
variables. A passing TAP stream alone does not establish that the outer writer,
manifest validation, or adapter assertions passed.

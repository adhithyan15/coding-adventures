### Shared sabotage negative control (WD-HARN1c)

- WD-HARN1c: the `--sabotage always-pass` negative control in `BUILD` and `BUILD_windows` now runs through the shared checker `code/scripts/warrant_negctl.py -- node bin/cli.mjs --sabotage always-pass` (no shell, so no `grep`/`findstr` dependence): it requires a non-zero exit, one TAP plan `1..N`, points numbered `1..N`, a real `not ok` and no `Bail out!`, and prints the captured output on failure. Both BUILD files declare `# needs-toolchain: python`.

---
category: Supply chain & CI pinning
---

# Audit Cargo configuration before launching the command

The controller originally collected Cargo configuration ancestry after starting
the command. A failed config audit therefore could not establish that the
subprocess had never observed that config, and its stdout/stderr were not
retained as a successful command receipt. The reported ancestor path was gone
when inspected later, so a later missing-path observation could not explain
what the earlier process had seen.

Inspect every config location that the exact command cwd and private
`CARGO_HOME` can expose before launching Cargo. If inspection fails, write a
durable refusal receipt with `command_started: false`, then stop. Do not
reinterpret a later filesystem observation as evidence about an earlier
command.

---
category: Security boundaries
---

# Clearing the Docker client environment does not disable configured container proxies

A real VER08b container run failed its environment audit after `Command::env_clear()`:
Docker still injected proxy variables from its client configuration. Clearing the
client process environment does not clear configuration-driven container defaults.
The audit correctly refused to arm; allowing those variables would hide the leak.

Treat client configuration as a separate input. Explicitly suppress configured
proxy defaults while preserving daemon/context selection, and verify that behaviour
against a private synthetic configuration. Never edit the owner's Docker config
to make a test pass. Keep the environment-leak negative control and do not log
proxy values, which can contain credentials. Tracked in GitHub issue #21170.
`--env NAME` without a value suppresses the configured default when the client
environment is cleared. `Config.Env` inspection alone still includes these
unset directives; an initial assertion based only on key presence was misleading.
Execute a real container and check its process environment instead. An isolated
synthetic-proxy experiment reproduced ten variables without suppression and none
with it.
For an isolated diagnostic wrapper, resolve the real Docker executable with
`command -v` first; assuming `/usr/bin/docker` produced a separate, correctly
reported NOT-LIVE result on a host where Docker lives in `/usr/local/bin`.

The real-container probe can also fail before it reports any environment
names. Retain the status and a classification based on a bounded prefix of
Docker stderr. Keep both raw streams private, including invalid UTF-8 in the
probe's environment output.

Ubuntu 26.04 uses a multicall coreutils binary for `env`. Copying the
executable to a path named `test` selected the unrelated zero-argument
`test` applet, which exited 1 without output. Keep the `env` basename in
both the exported rootfs and the container command.

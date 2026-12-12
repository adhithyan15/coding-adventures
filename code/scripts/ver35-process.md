# Bounded trusted host tools

`ver35_process.run_trusted_tool` accepts explicit argv, environment, absolute
working directory, wall deadline and aggregate output budget. It returns
complete separate stdout/stderr bytes and the actual return code. Nonzero and
signal exits remain nonzero. Timeout/overflow/startup/cleanup failures raise
fixed `ToolError` refusals instead of returning truncated success.

The POSIX runner creates a private session, supplies no stdin or inherited
environment/descriptors, drains nonblocking pipes, and kills the private
process group before reaping its leader. `waitid(WNOWAIT)` reserves the leader
identity until cleanup; default SIGCHLD handling and exclusive child ownership
are required. A competing reaper causes refusal without signaling the reused
id. Limits cover invocation shape, output allocation and session duration;
cleanup has its own bounded waits. Unsupported controls fail closed.

This is a host authority, not a sandbox. Only independently admitted trusted
host tools belong here, with caller-owned tool provenance and semantic command
policy. Candidate programs need a separate isolation boundary. Trusted tools
must stay in their process session; escaped or daemon-owned resources need
separate supervision. In particular, Docker orchestration must destroy the
exact scoped container/image after a client timeout. No legacy runtime caller
is silently upgraded by adding this helper. F13 stays unavailable.

See [VER35h](../specs/VER35h-bounded-host-tools.md). Run the harmless local controls:

```sh
python3 -m unittest discover -s code/scripts/tests -p test_ver35_process.py
```

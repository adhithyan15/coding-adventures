---
category: Testing & coverage
---

# A native setup exit is failed execution evidence until a capable lane runs the fixture

The new native snapshot static-tool fixture exited 125 locally. A baseline on
the new source failed too, but that alone could not exclude a shared lifecycle
regression. The clean published KILN08 head also failed its existing pinned
tool case, while a fresh namespace-only `unshare` probe succeeded.

A temporary Go build overlay on that clean head routed only existing setup
stderr to the caller, preserving admission, mount policy and success checks.
It exposed a private tools `ro-root` operation failing with `operation not
permitted`. This diagnostic modified-source run attributes the local setup
problem; it is not an exact-source positive qualification or a reason to
weaken the fixture. Retain the original failure, overlay diff/command and
diagnostic separately. Only a capable strict lane can qualify actual tool
execution; namespace creation alone does not prove mount/setup support.

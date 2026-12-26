---
category: CI & GitHub Actions
---

# A captured command must run from its intended working directory

The capture wrapper was started from the repository root while its Cargo
command required the Rust workspace directory. Cargo exited before doing work
because it could not find a manifest. The captured context made the mismatch
visible, but the intended directory had not been bound into the launch.

Treat the working directory as part of every command's fixed invocation. Pass
it explicitly to the child process and record that exact directory beside the
argv. Use the repository root for repository scripts and the workspace root for
Cargo. Do not assume the outer tool's working directory carries over to an
inner capture wrapper. Preserve a failed capture and use a separately named
attempt if a retry is later authorized.

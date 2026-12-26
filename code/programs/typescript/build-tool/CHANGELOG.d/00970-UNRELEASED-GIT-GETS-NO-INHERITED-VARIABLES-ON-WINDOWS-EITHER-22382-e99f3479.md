## Unreleased - git gets no inherited variables on Windows either (#22382)

- **Windows environment.** libuv copies `PATH`, `HOMEDRIVE`, `HOMEPATH`,
  `LOGONSERVER`, `SYSTEMDRIVE`, `SYSTEMROOT`, `TEMP`, `USERDOMAIN`,
  `USERNAME`, `USERPROFILE` and `WINDIR` from the parent into a child whose
  environment lacks them. `gitEnv` now names each one: empty, except
  `SYSTEMROOT`, which keeps the caller's value as before.
- **Comments.** Node may add `NODE_V8_COVERAGE` to the child's environment,
  and a hard link to a repository file from outside it is out of scope.
- **Tests.** Every one of those names is present; a relative `PATH` entry
  (`..`) that only the absolute-entry filter refuses; submodule and
  subdirectory roots.

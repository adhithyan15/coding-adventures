## Unreleased - Starlark structured-command cases

- Add five `starlark` cases for #24106: `starlark/ts-library-runners` (the
  `ts_library` rule's node and vitest commands), `starlark/ts-binary-commands`
  and `starlark/hostile-argument` (shell metacharacters stay literal data).
  Two more, `starlark/program-trailing-newline` and
  `starlark/program-newline-injection`, expect `STARLARK_COMMAND_INVALID`.
  `deps` contributes no command. The corpus now has 215 cases; the repository
  source boundary is unchanged. No build tool passes these by running them yet.

## Unreleased - Capability taxonomy: device categories (#24092)

- Add the seven device categories, their closed target grammars,
  `matchCapabilityTarget` and `deviceCapabilities` in the surface summary.
- A bad device or `web-storage:` target throws `InvalidTargetFormat`.
- The file providers refuse `web-storage:` targets.
- Serial globs are validated and matched in linear time (the expression they
  replace backtracked quadratically).

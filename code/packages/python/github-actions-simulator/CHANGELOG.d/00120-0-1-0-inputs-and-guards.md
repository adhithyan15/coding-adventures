### Security

- Action inputs are read as `@actions/core` reads them: a YAML null is empty,
  values are trimmed, names ignore case, and an empty input is unset. A
  download `path` of `"code/scripts "` or `~` (null) was proved safe before.
- Guard scripts are recognised from shell tokens. `exit 256`, `exit 512` and
  `echo #; exit 1` succeed in bash and were believed to fail. A test runs every
  accepted random guard in real bash.

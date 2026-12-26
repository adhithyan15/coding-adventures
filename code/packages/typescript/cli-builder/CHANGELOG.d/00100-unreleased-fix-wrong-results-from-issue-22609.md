## Unreleased - fix the wrong results in issue #22609

### Fixed

- One argument is read once: `-vm sub` no longer uses `sub` both as a value and
  as a command.
- A command after an optional-enum flag is found (`-c sub`, `--c off sub`,
  `-vc sub`).
- `__proto__` and `constructor` can no longer confuse the parse state (CWE-1321).
- A repeatable `count` flag is present when counted, so its constraints apply.
- `--n=` is no longer 0; numbers follow a decimal grammar.
- A flag requiring itself is a `SpecError`, and so is a cycle among global flags.
- In a stack, a flag that takes a value gets the rest of the token: `-vmfoo`
  no longer drops `foo` and takes the next argument instead.
- An optional-enum flag that is not last in a stack (`-cv`) takes its default.
- A `-h` inside a stack (`-vh`) shows help, like a lone `-h`, and no longer
  reports itself as invalid for a command named after it.
- `long_aliases` resolves, and `subcommand_first` reports `unknown_command`.

### Changed (may refuse what was accepted before)

- Loading refuses duplicate spellings or flag ids within one effective scope,
  and the names `__proto__`, `prototype` and `constructor`.
- A flag is looked up in the scope where it stands, so a command's own flag
  typed before the command (`tool --msg=x commit`) is now `unknown_flag`. So is
  a root flag followed by a command, as before, now also when the command has a
  flag of the same spelling (`tool -f sub` used to mean `sub`'s `-f`).
- A boolean or count flag with an attached value (`--b=false`), and
  `--version=x`, are `unexpected_value`.
- A flag with `default_when_present` takes no attached value in a single-dash
  token (`-calways`): the characters are more flags. Use `--color=always`.
- A lone `-` is a positional, so no command is recognised after it.
- An absent repeatable `count` flag is `0`, not `[]`.

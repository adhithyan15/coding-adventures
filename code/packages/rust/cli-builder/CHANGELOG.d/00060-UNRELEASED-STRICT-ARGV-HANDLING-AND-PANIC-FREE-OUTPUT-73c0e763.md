## Unreleased — strict argv handling and panic-free output

### Fixed

- A value-taking flag given last with no value was silently dropped, so the
  command ran without it. It is now a `missing_value` error that names the flag,
  and a required flag is no longer also reported as absent.
- A value attached to a boolean, count, `--help` or `--version` flag
  (`--help=false`, `--version=1`, `--verbose=true`) was accepted. It is now an
  `unexpected_value` error. **Breaking:** `--flag=false` no longer works for
  boolean flags unless the spec sets `accepts_boolean_value`.
- Error messages and suggestions now escape control, line-separator and bidi
  characters, so rejected input cannot drive the reader's terminal.

- `-h` inside a stack of short flags (`-fh`) was ignored and the command ran.
  It now shows help.
- A flag's value that equalled a command name (`--out rm`) was routed as that
  command. Routing now steps over flag values, and a value is never looked for
  past a command name.

### Added

- `accepts_boolean_value` flag field: opt a boolean flag into `=true`/`=false`.
- `write_output`, `OUTPUT_OK`, `OUTPUT_FAILED`: write help or version text to a
  caller-supplied writer without panicking on a closed pipe.
- `errors::escape_control_chars`.
- `utf8_args`: collect caller-mapped `std::env::args_os()` arguments to
  strings, reporting an argument that is not valid Unicode as an
  `invalid_utf8` parse error.


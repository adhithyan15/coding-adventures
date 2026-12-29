### Security

- `${{` in a `run:` script, comments and here-documents included, makes a
  workflow `unresolved`: GitHub expands it before the shell reads the script,
  so a comment holding a commit message could run code. There is no exception;
  the one-line `github.run_attempt` guard is simulated, never proved.
- `${{` in any other string (names, `shell`, `working-directory`, keys, ...)
  is `unresolved` unless an exact rule already governs that position.

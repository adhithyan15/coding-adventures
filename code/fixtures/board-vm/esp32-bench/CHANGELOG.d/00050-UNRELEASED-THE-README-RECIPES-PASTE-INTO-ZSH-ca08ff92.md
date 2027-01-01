## Unreleased — the README recipes paste into zsh

- Interactive zsh runs a `#` line as a command, so a comment after
  `work=$(mktemp -d)` left `work` empty and the paths became `/emit` and the
  like, and an apostrophe in a comment swallowed the commands after it. The
  recipes' blocks hold commands only, the commands after `mktemp -d` run only
  if it made a directory, and later blocks use `"${work:?}"`.

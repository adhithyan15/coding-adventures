## Unreleased

- A start page URL containing an `@` anywhere is now reported as its scheme
  alone, so that a user name or password with an unencoded `/` or `\` cannot
  be mistaken for a host or path.

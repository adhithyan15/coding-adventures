## Unreleased

- Security (CWE-400, CWE-834): re-entry was bounded in depth only, so a
  callback making two re-entrant changes each time made 65,535 calls. New
  budget field `maxCallbacksPerOperation` (default 10,000) counts lifecycle
  callbacks and listeners from the outermost operation until it returns.
  Note for large pages: one append or upgrade that connects more than that
  many elements is refused; raise the limit for it.

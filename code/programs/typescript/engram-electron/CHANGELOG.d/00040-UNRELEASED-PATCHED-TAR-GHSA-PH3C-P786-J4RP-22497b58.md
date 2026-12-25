## Unreleased — patched tar (GHSA-ph3c-p786-j4rp)

- **Security:** the lockfile resolves `tar` 7.5.24 (was 7.5.22), clearing
  GHSA-ph3c-p786-j4rp (a non-finite PAX size drops entries and throws when
  re-packing). Development dependency only. **This does not make `tar`
  clean:** `npm`'s advisory service still lists other advisories against
  7.5.24 whose only patched releases are in `tar` 8, a major upgrade that
  this change does not make.

### Security

- `dom-realm.ts` is pinned by `check-realm` with the preload, and the preload
  reads nothing back from its checks.
- Test isolation `none` is refused when its flag is spelt with underscores.
- `package.json` is read only as a regular file of at most 64 KiB, and a parse
  failure repeats none of it.

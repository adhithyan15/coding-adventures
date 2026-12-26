## Unreleased

### Security

- `jsdom` `^31.1.0` (was `^22.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

### Fixed

- Install the JSON, TypeScript, and Lattice lexer prerequisites in the
  standalone `BUILD` target so its syntax-highlighter dependency is available.
- Give the suite's `beforeAll` hooks a stated 60 s budget
  (`hookTimeout` in `vitest.config.ts`). The `writeBundle` and JSDOM search
  hooks build the whole demo site, and the JSDOM hook also bundles the search
  client. On a loaded `macos-latest` runner (#17972) both overran vitest's 10 s
  default and their suites failed unrun. They take ~5 s together when idle.
- Resolve the `safeJoin` base before containment comparisons so relative or
  POSIX-style base spellings map to the same drive-qualified root on Windows.
  The portable regression test now exercises a relative base explicitly.
- Refuse POSIX symlinks, Windows junctions/reparse points, and multiply-linked
  output files. Every build now requires a fresh private output root (mode
  `0700` on POSIX), holds an exclusive `.forme-write-lock`, and rechecks the
  authority chain plus directory, lock, and opened-file identities before any
  truncation. This explicitly enforces the portable single-writer contract;
  concurrent mutation by another process running as the same OS identity is
  outside the supported contract, while observable changes fail closed.


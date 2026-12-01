### Blog: three-post series on the agent-driven workflow

- Added three posts to `code/sites/blog/data/`, dated 2026-12-04, 2026-12-05 and
  2026-12-06: the one-file-per-lesson ledger, gates that fail closed (and ones
  that did not), and why a green PR is not a mergeable PR.
- Registered the six posts and their persisted-identity sidecars as exact
  `code/sites/blog` inputs. The language source-input registry fixture, its
  generated projections in every build-tool lane, the registry and boundary
  digest pins and the blog source-collection case were regenerated together.
- Updated the blog's terminal-artifact expectations (six routes, twelve files)
  in `verify.ts` and `product-build.test.ts`.

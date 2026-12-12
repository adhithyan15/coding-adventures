### Add a nine-post blog series and make the blog gates data-driven

- Added nine posts to `code/sites/blog/data/`, dated 2026-12-01 to 2026-12-09:
  why we wrote our own build tool, the failure classes in `lessons.d/`, and
  introducing Kiln (build tool); the one-file-per-lesson ledger, gates that fail
  closed, and why green is not mergeable (agent factory); the nesting-doll
  supply-chain defence, the books-workflow RCE, and why Electron releases are
  being retired (supply chain). Each factual claim cites a pull request, a file
  or a command.
- `verify.ts` and `product-build.test.ts` now derive the expected article and
  terminal-route sets from `code/sites/blog/data/*.md` instead of hard-coded
  counts, so adding a post no longer edits either gate. The conformance runner's
  expected blog inputs are derived from the same directory.
- Registered all nine posts and their persisted-identity sidecars in the
  TypeScript blog exact-input rule once (the rule stays an explicit list; the
  conformance spec forbids globs there). The rule's `reason` no longer states a
  post count. The registry fixture, every build-tool lane's projection, the
  registry and boundary digest pins, and the blog source-collection case were
  regenerated together.

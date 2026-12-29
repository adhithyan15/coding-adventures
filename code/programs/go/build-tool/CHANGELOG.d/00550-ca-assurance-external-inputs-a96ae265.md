### Register everything rust/ca-assurance-report reads outside its package (#22678)

- The reporter's repository inputs now include `code/assumptions/`, the ingot4
  claim manifest and pinned receipts, the adopter crates' evidence, source and
  specs, the polyglot Warrant lanes and their runners, the VER04i spec and the
  containment fixture. A change to any of them now runs the crate's tests in
  diff-based CI.
- Why: A5 (#22658) added a thirteenth id to
  `code/assumptions/ingot4-ids.proposed.json`, the reporter's tests were never
  scheduled, and `main` carried a stale count assertion.
- The fallback cache hashes the same files and trees. Python and TypeScript
  lanes are hashed by subtree and named root file, because `.venv` and
  `node_modules` hold symlinks the tree hasher refuses.

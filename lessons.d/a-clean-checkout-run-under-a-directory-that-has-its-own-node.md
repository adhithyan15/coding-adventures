---
category: Testing & coverage
---

# A clean-checkout run under a directory that has its own node_modules borrows that node and those packages

### What went wrong

A tracked-files export used to prove a clean-checkout break was placed inside a
shared session scratch directory. An ancestor of it held `node_modules` with a
Node 20 binary and `@coding-adventures/test-bootstrap`. `npm run` puts every
ancestor `node_modules/.bin` first on `PATH`, so tests ran on the wrong Node
(`node: bad option: --test-coverage-lines=80`), and Node's resolver could have
satisfied a missing package from that ancestor, turning a real break into a
pass.

### What to do

- Before trusting a clean-checkout run, check that no ancestor of the checkout
  has a `node_modules`, and that `npm exec -c 'node -v'` there reports the
  expected version.
- Export the whole of `code/specs` too: tests read fixtures from it, and a
  partial export fails for reasons unrelated to the change under test.

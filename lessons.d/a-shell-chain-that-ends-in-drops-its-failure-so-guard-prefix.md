---
category: BUILD files & dependency management
---

# A shell && chain that ends in ; drops its failure, so guard prefix steps with || exit 1

The JVM test-bootstrap migration of java/kotlin lexer and parser kept their
old prefix steps (`cd ../grammar-tools && gradle jar && cd ../lexer`) and put
the single-line lock prologue after them with `;`:

    cd ../grammar-tools && gradle jar && cd ../lexer && L=...lock; mkdir -p ...; while ! mkdir "$L" ...

`;` ends the `&&` list. If `gradle jar` fails, `L=` is never assigned, the
script carries on, and `mkdir ""` fails every second until the 30-minute lock
timeout. A compile error in a sibling package therefore cost a 30-minute CI
hang and was reported as a stale lock. The security review caught it before
the push.

Fix: end the prefix chain with `|| exit 1` before the lock prologue
(`... && cd ../lexer || exit 1; L=...`), as the native wave already does after
`cargo build`. The negative control (pointing the first `cd` at a missing
directory) now exits 1 in under a second.

Rule: whenever a one-line BUILD joins an `&&` chain to later commands with
`;`, guard the chain with `|| exit 1`, and test the failing-prefix path, not
only the passing path.

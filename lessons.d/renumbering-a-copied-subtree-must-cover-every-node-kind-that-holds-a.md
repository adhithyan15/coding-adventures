---
category: Rust
---

# Renumbering a copied subtree must cover every node kind that holds a child, and a failed compile must never read as no answer

A helper that copies a subtree of the pattern into its own arena renamed child
ids kind by kind, with a `_ => {}` arm for the rest. `Except` fell into it, so
the copy held stale ids, failed to compile, and `.ok()` turned the failure into
"nothing found", which was reported as a warning with no example.

Match every variant that holds a child, and give each a test in which a node
left out of the copy sits before it, so the ids really shift. A test where old
and new ids happen to agree passes with the arm deleted. Never turn an error
from the copy into an empty answer: return a typed "not analysed".

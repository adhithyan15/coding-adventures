---
category: Python
---

# Path assertions should compare canonical paths when production resolves paths before returning them

Twig's module resolver stores a resolved source path. Two tests compared that
value with an unnormalized temporary path: one used `is_relative_to` on a
search root and one compared the returned path directly with the fixture path.
They passed on POSIX but failed on Windows when path normalization differed.

Make the fixture deliberately spell the same directory through an existing
`detour/..` path, then compare the resolver result with the written file's
`resolve(strict=True)` value. Keep a separate assertion for which module won
search order; canonicalizing the path alone does not test that behavior.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.

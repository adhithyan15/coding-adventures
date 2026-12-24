---
category: Testing & coverage
---

# A tracked source preflight must inventory generated artifacts separately

After actual RED/GREEN Python commands, an owned sparse worktree contained
ignored `__pycache__/*.pyc` files. A private preflight walked physical files and
incorrectly required every one to be tracked. It stopped before qualification;
that was an inventory setup error, not a model or product regression.

Compare tracked source files with exact Git bytes and modes. Separately record
known generated artifacts, verify their ignored status and scope, and account
for their storage. Do not silently treat arbitrary untracked files as source,
delete evidence to make a count match, or call a corrected inventory a product
fix. Compiled artifacts that a validator consumes need their own source/tool
identity record before qualification or reuse.

A private bare store needs explicit linked-worktree configuration: read back
core.bare=false, exact top level and sparse flags before initializing its empty
index. Sparse=true does not override inherited bare=true. That read-tree refusal
is setup, not RED. Read the actual CLI/API schema: check-rules reads stdin
implicitly, while the blob connector returns decoded source. Wrong flags or
JSON-parsing source text are setup failures; never alter bytes to fit a hash.

Live allocation monitoring may ignore only ENOENT for a name vanished between
listing and lstat during Git's atomic rename. Other errors and missing pinned
sources stay fatal. Audit the full quiescent namespace strictly; keep the same
caps and confirm HEAD before repeating an interrupted commit.

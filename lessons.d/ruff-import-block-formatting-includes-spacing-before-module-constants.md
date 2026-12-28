---
category: Python
---

# Ruff import-block formatting includes spacing before module constants

Ruff reported I001 on an already correctly sorted import block. The actual
diff removed an extra blank line before the following module constants; the
generic message did not imply the imported names needed reordering.

Inspect `ruff check --diff <file>` before editing a correctly sorted block.
Apply the narrow formatting change and rerun the final lint check. Treat an
earlier passing test or coverage run as separate from formatting validation.

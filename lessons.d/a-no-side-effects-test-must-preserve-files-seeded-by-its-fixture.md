---
category: Testing & coverage
---

# A no-side-effects test must preserve files seeded by its fixture

The unsupported LevelDB lock test seeded a CURRENT file before exercising the
open and create paths. Its final absence check included CURRENT, so Windows
failed even though both operations returned before writing. Verify that seeded
files retain their original contents and that paths absent at setup remain
absent. Run the test where its platform build constraint selects it.

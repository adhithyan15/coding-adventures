---
category: CI & GitHub Actions
---

# Replacing a third-party publish action must keep every output a later check parses, such as the gh-pages commit message

`check_human_language_book_publication.py` reads the last gh-pages commit that
touched the books and requires its message to be exactly `deploy: <40 hex>`,
the format `peaceiris/actions-gh-pages` happened to write. A first-party
publisher with a friendlier message would have failed every later Books
publication. The action also added `.nojekyll` at the branch root without being
asked. Before replacing an action, read what it does by default, not only the
`with:` inputs, and grep for code that reads its output.

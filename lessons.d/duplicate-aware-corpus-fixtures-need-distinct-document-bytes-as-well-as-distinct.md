---
category: Testing & coverage
---

# Duplicate-aware corpus fixtures need distinct document bytes as well as distinct identifiers

The first clinical-review selection test supplied three synthetic fixture
articles with different IDs and DOIs but identical complete text. The selector
correctly deduplicated those bytes, leaving one article when the test expected
two. The failing test was a fixture error, not evidence that deduplication was
too strict.

Give each ordinary fixture a distinct source title or other declared text, then
test byte duplicates and DOI duplicates separately. Retain a separate holdout
fixture with no text field at all: selection must exclude it from metadata
before accessing narrative content. Distinct IDs alone do not represent
independent source documents.

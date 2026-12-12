---
category: CI & GitHub Actions
---

# Replacing a package changelog must preserve its released sections

`forme-doc-syntax-highlighter/CHANGELOG.md` was rewritten for its new
Unreleased implementation entry, which removed the already-published Forme
`1.0.0` section. CI's Forme spec-map test requires every stable Forme package
changelog to retain the exact released heading and date. When refreshing an
Unreleased entry, preserve the existing released sections and their accurate
text. Run `python3 code/scripts/tests/test_forme_spec_map.py` before and after
the changelog edit; do not weaken the release-history check.

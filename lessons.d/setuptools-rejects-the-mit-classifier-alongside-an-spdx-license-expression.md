---
category: Python
---

# Setuptools rejects the MIT classifier alongside an SPDX license expression

When `pyproject.toml` declares `license = "MIT"`, current setuptools treats
`License :: OSI Approved :: MIT License` as a superseded classifier and fails
editable metadata preparation. Keep the SPDX license field and omit that
classifier; rerun the package's normal BUILD after changing metadata.

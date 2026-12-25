---
category: CI & GitHub Actions
---

# Use YAML literal blocks for commands containing colon options

A new focused MYCIN workflow used a plain YAML run scalar containing `--only-binary=:all:`. The colon followed by a space was parsed as a mapping separator, so local YAML validation failed. Use a literal `run: |` block for shell commands with colon-bearing options. Keep dependent validation/commit commands under `set -e`; without it a later commit can run despite an earlier validation failure. The invalid workflow was corrected and revalidated before any push.

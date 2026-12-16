---
category: Repo policy / workflow reminders
---

# Changelog shards must begin with a level-three heading

A changelog shard starts with a section heading such as `### Added`. Put the document preamble in `CHANGELOG.d/_meta.md`. A level-two heading at the start of a shard is not a valid section heading and fails metadata validation. When repairing one, preserve its entry text, correct the heading, and recompute the filename digest.

---
category: Testing & coverage
---

# Require an authoritative nonempty input set before accepting identity checks

A supplemental carry check selected a nonexistent package path. Git returned an empty diff, which did not establish that any intended source was checked. The result was replaced with the authoritative input manifest and all actual module roots before publication.

Resolve the package from tracked files or its manifest first. Assert the expected nonzero input set, then compare exact paths, modes, and blob identities, including missing and extra inputs. An empty diff alone cannot prove that the selected inputs exist.

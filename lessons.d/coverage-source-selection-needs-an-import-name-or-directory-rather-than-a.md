---
category: Testing & coverage
---

# Coverage source selection needs an import name or directory rather than a Python filename

The first raw profile-name coverage command used
`--source=code/scripts/ver35_profile_names.py`. All twelve test groups passed,
but coverage treated that filename as a module selector, warned that it was
never imported and collected no data. The command's zero exit status did not
establish coverage.

Use the actual import name (`--source=ver35_profile_names`) or a source
directory with the appropriate report filter. Collect the rerun and inspect
the statement/branch report; never infer coverage from passing tests or the
coverage command's exit status alone.

---
category: Testing & coverage
---

# Coverage source selectors must name importable modules or existing directories

The MIR diagnostic test run passed, but its coverage command selected
code/scripts/ver35_mir (and two sibling stems). Those are neither existing
directories nor importable module names, so coverage warned that the modules
were never imported and collected no data. Use the actual module names with
the trusted scripts directory on PYTHONPATH, or select an existing directory.
Inspect the coverage report itself and its command exit status before quoting
percentages; passing tests do not imply that measurement was configured.

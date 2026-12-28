---
category: Python
---

# Discover validator API names before writing integration scripts

A delivery script guessed a public boundary validator name and then a second
name without checking the existing module. Both calls failed; completed prose
writes before the call were retained and inspected rather than blindly replayed.

Read the existing caller and exact function definition first. Reuse the real
validator with its schema and source-registry inputs, and require its successful
result before writing derived narrative counts or moving cached build tools.

The same preparation also guessed capability_taxonomy.py from a test basename.
No such script exists at that path. Discover the implementation from the test
imports instead of assuming that test and production basenames correspond.

---
category: Python
---

# Run ruff

before assuming hand-sorted imports are correct, especially around similarly named symbols (`callo`, `callableo`, `clauseo`).

VER35ba integration hit I001 after inserting `ver35_core_import_policy` and
its test fixture beneath export/ELF imports. Sort the complete import block
with Ruff before freezing source for actual locked captures and review.

VER35bb first lint also caught an unused fixture import and nested assertion/
patch contexts. Use the parsed CLI output in an actual fixed-state assertion
and combine independent contexts rather than leaving unused scaffolding.

VER35ca also hit I001 for a long function-local two-symbol import. Ruff's
configured import formatter requires parenthesized multi-line imports there;
alphabetical order alone does not satisfy the check. Validate changed helper
imports before actual producer execution.

VER35ch renamed the capture module from fixture to resolver but retained its
old import position, triggering I001. Re-sort the complete import block after
renaming a profile module; its alias does not determine lexical module order.

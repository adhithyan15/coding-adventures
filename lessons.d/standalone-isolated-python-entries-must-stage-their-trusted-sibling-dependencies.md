---
category: CI & GitHub Actions
---

# Standalone isolated Python entries must stage their trusted sibling dependencies

The archive pin adapter reused a sibling module, but import-based tests already
added the scripts directory. Independent review ran the real python3-I entry
and found a ModuleNotFoundError. Publishing also extracted only the gate from
main into RUNNER_TEMP, so changing sys.path alone would still fail there.

Preserve isolated execution and load only the executing trusted script's resolved
sibling directory. Stage both gate and reader from one resolved trusted-main
commit at every workflow site, with failure-stopping extraction. Never discover
a replacement in the tagged checkout, CWD or PYTHONPATH. Exercise a copied
isolated entry with hostile shadows and run the actual paired staging commands
against a separate Git fixture whose HEAD helper differs from main. Missing
trusted dependencies must refuse, even when a candidate helper exists.

The first fixed staging-program test used a newline join of string literals;
Ruff FLY002 rejected it. A literal multiline string preserves the exact shell
program directly and passes lint without an unsafe autofix.

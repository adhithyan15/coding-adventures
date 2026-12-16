---
category: Python
---

# Run an experiment's documented commands from a clean shell before shipping it

**What went wrong.** ADJ104's `verify104.py` imported ADJ103's `verify_record`
before `adj104_core`, the module that puts `../adj103-rulebook-inference/` on
`sys.path`. The worker always ran the verifier from a shell or harness where the
path was already set, so every run passed. The exact command in `FINDINGS.md`
failed with `ModuleNotFoundError` the first time anyone ran it fresh.

**Fix.** Import `verify_record` after `adj104_core`. Put an `# isort: split`
marker in front of it: without the marker, `ruff --fix` sorts it back above
the path setup and silently reintroduces the bug.

**Do differently.** Before shipping an experiment, run each command its README
or FINDINGS documents from a clean shell, in the documented directory, with only
the documented environment. If a module depends on a `sys.path` side effect,
pin its import position with `# isort: split` and a comment saying why.

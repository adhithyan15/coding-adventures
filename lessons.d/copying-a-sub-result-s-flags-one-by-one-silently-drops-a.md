---
category: Python
---

# Copying a sub-result's flags one by one silently drops a flag added later

ADJ106's `verify_record.py` builds a `Res` in `main()` for read errors, calls `verify()` (which returns its own `Res`),
and then copied the sub-result into the outer one field by field:
`R.unreplayed, R.demo_keys_used, R.unverified = sub.unreplayed, ...`.  A new flag, `training_unpinned` (exit 4 when no
`--train-meta` is given), was set correctly inside `verify()` and tested in-process, but the command line still exited
0: the copy line did not list the new field.  The in-process negative controls passed; only the control that runs the
CLI as a subprocess (`cli_missing_train_meta_exit_4`) caught it.

Fix: keep the whole sub-result (`sub.rows = R.rows + sub.rows; R = sub`) instead of copying attributes, so a flag
added to the result type reaches the exit code without touching the caller.

Do differently: when a result object decides an exit code, pass the object, never a hand-picked list of its fields;
and test security-relevant exit codes through the real entry point (a subprocess), not only through the library call.

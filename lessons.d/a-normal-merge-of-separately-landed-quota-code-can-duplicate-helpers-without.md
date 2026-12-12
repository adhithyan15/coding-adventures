---
category: Rust
---

# A normal merge of separately landed quota code can duplicate helpers without a text conflict

A proof-loading branch already contained the unsigned-chain quota helpers when it normally merged the focused quota commit. Git merged the changed hunks around the loader successfully, but retained both copies of the unchanged helper block. The next crate compile failed with duplicate definitions for `effective_unsigned_limit` and `charge_unsigned_bytes`.

After merging a leaf whose code is already in the destination branch's history, inspect the complete merged file for duplicate definitions and tests, not only unresolved conflict markers. Then compile the touched crate before continuing; a clean merge status does not prove that overlapping feature history composed cleanly.

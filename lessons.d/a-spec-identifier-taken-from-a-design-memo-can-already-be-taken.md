---
category: Repo policy / workflow reminders
---

# A spec identifier taken from a design memo can already be taken on origin/main; list the spec directory on the merged base before naming the file

The Warrant `Bits<N>` design memo asked for `VER04v-warrant-bits.md`, but `VER04v` had been merged (guardian byte-capture, #21379) while the memo was written against an older base. A same-letter file with a different slug would not conflict in git, yet would leave two specs with one identifier, and every cross-reference ("VER04v 4.4") would be ambiguous. The fix was to take the next free letter (`VER04w`) and record the renumbering in the spec's header. Next time: after `git fetch`, run `ls code/specs | grep <prefix>` on the merged base before naming a spec, and treat identifiers in a memo as proposals.


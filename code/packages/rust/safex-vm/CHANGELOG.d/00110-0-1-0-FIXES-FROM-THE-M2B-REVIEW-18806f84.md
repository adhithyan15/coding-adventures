## 0.1.0: fixes from the M2b review

- A pattern whose VM workspace cannot fit `max_vm_workspace_bytes` is now a
  compile error (`SFX-LIM-004`). It used to compile and then stop every call
  with `WorkspaceBytes`. The bytes are still reported per call in `Usage`.
- Naming the branches of an overlap cuts the witness once and charges that
  walk, instead of walking it for every branch.
- Choosing the diagnostic kind finds a branch by binary search and charges the
  two paths.
- Only one extra copy of a duplicate keyword is kept, so 500 copies of one
  word are `SFX-AMBIG-002`, not `SFX-LIM-007`.
- The first-character sweep lists each range once per branch.
- The search's copy of the program is charged with room to grow.
- Two readers step together only on a shared character, so a closure with more
  than eight consuming leaves is indexed by character. 1,000 two-character
  words with distinct first characters now compile under the default budgets;
  they were refused with `SFX-LIM-007`. The analysis, witness included, is the
  same with and without the index (compared on 10,000 patterns).
- The brute-force keyword-list generator now draws two to nine branches that
  share a stem of up to three letters.

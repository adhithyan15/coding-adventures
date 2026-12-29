## Unreleased — different depths at a join are refused at admission

- Admission now refuses a program whose paths reach an instruction with
  different stack depths (board-vm-ir, `StackDepthMismatch`), so such a
  program no longer reaches the ejector.
- The merge test now expects that refusal from the assembler. It checks the
  ejector's own depth check at a merge on the abstract states directly, which
  keeps it covered as a second line of defence.
- The same-depth, different-type case is unchanged: admission does not judge
  types, so the ejector's `MergeConflict` is still the refusal that applies.

## 0.1.0: shared-prefix lowering of keyword lists

- The literal branches of each choice are lowered as a trie for the VM. A new
  instruction, `Switch`, chooses among a node's children by binary search.
- 5,000 keywords, unanchored: about 10,000 steps per input character before,
  16 after on the worst lower-case text (no keyword, every letter keeps a
  prefix alive). A search over 1 MB is within the default budgets.
- Spans and captures are unchanged: compared with the unshared program on
  120,000 inputs, and with the oracle.
- The ambiguity check still reads the unshared program, and the shared one is
  never longer, so no pattern that compiled is refused.
- **Spec change** (SAFEX21 §5.1 and §6): the `Switch` opcode, its weight and
  its validator rule, and the trie lowering.

### Findings

- No disagreement: every vector and property holds on the model, both 4004 oracles (inside their
  domain) and the netlist.
- Closed spec question: PF46 6.4 did not say which slot a pop reads when the pointer is 3
  (unreachable from reset); `ISA-ingot4-step-model.md` 3.1 says slot 1.  PF46 6.4 now says so too
  and the model, `STACK.sp3-pop` and a property agree.

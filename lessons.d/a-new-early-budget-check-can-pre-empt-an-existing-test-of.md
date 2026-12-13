---
category: Testing & coverage
---

# A new early budget check can pre-empt an existing test of a later budget that shares the same limit

**What went wrong.** A security fix in hw-proof bounded a refine claim's input ports with `max_refine_ports`, the limit that already bounded output ports, and put the new check earlier in `plan`. The existing test `the_port_budget_the_solve_budget_and_the_netlist_budget_are_hw01` set `max_refine_ports: 2` on a toy CPU with 3 inputs and 3 outputs. It expected "output ports" and now got "3 input ports", so the full BUILD failed after the security review had passed. A test that asserted only the error code would have passed silently, while no longer reaching the output-port check at all.

**The fix.** The test asserts the new input-port refusal at a limit of 2. It then reaches the output-port refusal with a netlist that has more outputs than inputs (the `DbgOutput` toy: 3 in, 4 out) at a limit of 3.

**What to do differently.**
- When a new check reuses an existing limit, grep the tests for that limit's field name (here `max_refine_ports`) and confirm each test still reaches the branch it names.
- Assert the message, not only the code, so a refusal from an earlier check cannot stand in for the one under test.
- Run the full package BUILD before calling a security fix done; a targeted test file is not enough.


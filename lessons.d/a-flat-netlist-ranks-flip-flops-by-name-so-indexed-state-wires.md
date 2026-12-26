---
category: Compiler / VM / language pipeline
---

# A flat netlist ranks flip-flops by name, so indexed state wires above ten bits need zero padding

**What went wrong.** `clock-enable-div` named its count wires `count0`..`count15`. A flat HNL
netlist orders flip-flops by flattened name, as strings, so `count10` came before `count2` and state
bit k of the netlist was not bit k of the model. Widths up to 10 passed; the 16-bit SAT claim found
a counterexample (ING05 B6, #21582).

**Fix.** `count{i:02}`.

**Do differently.** Zero-pad every indexed state wire, and run the widest registered set before
trusting the small twin. `up_counter` still uses unpadded `q` wires, so check this before
registering any brick that uses it above ten bits.

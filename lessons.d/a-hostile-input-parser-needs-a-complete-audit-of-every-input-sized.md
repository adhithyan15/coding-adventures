---
category: Cryptography & security review
---

# A hostile-input parser needs a complete audit of every input-sized loop, diagnostics included, not one fix per review finding

The Rust `gate-netlist-format` crate (Ingot epic #20816, flatten issue #21016) went
through three pre-push security reviews. Every round found new denial-of-service
amplifiers, and each one sat beside a limit that had just been added:

- Round 1: zero-width panic, huge-width OOM, exponential flatten, deep recursion.
- Round 2: work, names and parameters that no budget charged.
- Round 3: `validate()` itself. Each rule pushed one diagnostic per violation with
  no cap: a 156 KB netlist produced 4M messages and 215 MB of output, and a 1 MB
  netlist was OOM-killed. It also walked a child's summary pairs once per instance
  without charging the budget, and did O(N²) port lookups.
- The simulator agent separately found that the depth cap did not bound stack
  use: recursive flatten at depth 256 overflowed a 256 KiB thread.

**Why fixing finding by finding did not converge:** each fix bounded the path the
reviewer had named. The other loops over the same attacker-sized collections stayed
unbounded, and so did the error-reporting path, which nobody thought of as
"work".

**Do instead:** before the first review of any crate that reads hostile input,
write an audit table covering every loop, every allocation and every recursion
whose size depends on the input. Give each row:

- its location;
- what bounds it (a named budget, a limit, or "linear in the input", with the
  argument);
- the attack test that exercises it.

Then:

- Cap diagnostics per rule and globally, with one "N further suppressed" line.
- Make every descent iterative.
- Test the descent on a thread with a small stack (64 KiB). A depth cap is not a
  stack bound, because the caller chooses the stack size.

The crate's README section "Loop and allocation audit" is the worked example. It
stands in for the bounded-heap and bounded-steps proofs, which are still pending.

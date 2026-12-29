---
category: Rust
---

# Adapters must budget output placeholders and simultaneous representations

A static review of the SafeX regex importer found that its VM result accounting
covered only captured core groups. The dialect adapter still emitted one
optional range per numbered group when captures were discarded. Those `None`
placeholders occupied output memory that the adapter had not admitted.

Check the adapter's full destination shape before allocation, even when an
entry holds no captured value. Include retained source capacities while the
source and destination coexist, use checked arithmetic, and reserve fallibly.
Document conservative peak accounting if it can reject a final result that
would fit on its own. Exercise the exact boundary with ordinary small inputs
and both capture modes, rather than attempting resource exhaustion.

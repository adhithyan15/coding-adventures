---
category: Testing & coverage
---

# Objective-C ABI probes should record selector identity as well as arguments

Two Objective-C methods can have the same ABI and argument values while
representing different calls. A probe that records only argument tuples can
therefore let a wrapper call the wrong selector without failing; for example,
`connectPeripheral:options:` and
`scanForPeripheralsWithServices:options:` both receive two object pointers.

**Fix:** record `_cmd` together with every argument and return value. Assert the
selector identity and argument order independently, including methods with
shared signatures. This also makes missing wrapper coverage, such as
`cancelPeripheralConnection:`, visible in the expected call list.

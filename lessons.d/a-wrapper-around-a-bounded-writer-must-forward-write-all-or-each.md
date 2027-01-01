---
category: Testing & coverage
---

# A wrapper around a bounded writer must forward write_all, or each partial write gets a fresh timeout

### What went wrong

The serial port's `write_all` had one deadline for the whole buffer, but two
wrappers above it implemented only `write` and `flush`. The standard
`write_all` then called `write` once per partial write, and each call restarted
both the port's timeout and the exchange deadline.

### What to do

Every `Write` wrapper over something bounded forwards `write_all`. Test it with
an inner fake that counts whole writes and single writes.

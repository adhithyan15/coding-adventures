---
category: Security boundaries
---

# A rename is visible half done: the replaced file's link count drops before the name is switched, so st_nlink plus a stat of the name cannot prove a file has no other name

**What went wrong.** `safex-module-dir` refuses a module that is a hard link to
a file outside its directory. It asked the open handle (`fstat`, `st_nlink`)
and then the name (`statat`: same device and inode, `st_nlink == 1`), and the
changelog said the check "cannot be raced". On Linux 6.18 (ext4) a writer who
linked an outside file in and renamed an ordinary file over it got the outside
file loaded in 1 to 14 loads of 4000.

**Why.** `rename(a, b)` over an existing `b` is not atomic to an onlooker. The
file system drops the old file's link count first; the directory cache makes
`b` mean the new file later, in the same system call. In between, the old file
has `st_nlink == 1` *and* `b` still resolves to it. No ordering of `fstat` and
`stat` calls excludes that state, and a pause between them does not either
(measured: a delay still leaked, about 25 in a million).

**The fix.** On Linux 6.18 with ext4 the kernel holds the directory's lock
across the whole rename, and reading the directory (`getdents`) takes it too.
That is observed behaviour, not an interface. The loader now takes five looks:
`fstat` of the handle, a discarded read of the directory, `stat` of the name,
a second discarded read, and `fstat` of the handle again, comparing the change
time to catch a file linked in again between the looks. Measured: none in 2.4 million loads (40 runs of 30,000 for each of two writers); without the first directory read both race tests fail 18 to 20
runs of 20. Without the second read, or with the first look judged twice, the race
tests still pass every run: those steps are argued, and only a deterministic
test of the order of the looks holds them.

**What to do differently.**

- Do not call a multi-syscall check "unraceable" on the strength of its order.
  Ask what state a *single* system call of the adversary exposes half way.
- Run a race test alone, in release mode, many times, on Linux as well as on
  the machine it was written on. This one passed inside a full run and failed
  five times of five on its own.
- Give every race test a control that shows the race is reached (here: the
  same writer against the loader that trusts hard links must return the
  outside file).
- Do not trust a race test to guard every step of a fix. Break each step on
  purpose and count; where the race test does not notice, put the calls behind
  a narrow injected interface and test their order and their arguments.
- Say what the evidence is. The fix is argued from Linux's locking and measured
  on one file system; the documentation says so and keeps the rule that no
  untrusted party may write below the root.


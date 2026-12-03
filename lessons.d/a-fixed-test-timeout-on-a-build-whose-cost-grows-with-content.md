---
category: Testing & coverage
---

# A fixed test timeout on a build whose cost grows with content will eventually fail on the slowest runner

### What happened

`code/sites/blog/product-build.test.ts` runs two full Forme builds of every post
(a clean build and a warm build) under a fixed 30 s vitest timeout. That was
enough for 12 posts. When PR #20822 took the blog to 21 posts, the Windows "Forme
release" job, on the slowest CI host, timed out at 30 s. The posts themselves were
fine, and every other host passed.

### The fix

The test now has a 180 s limit, with a comment saying it is a hang guard and not a
performance gate. `release-benchmark.ts` owns performance.

### What to do differently

When a test exercises work that grows with repository content (posts, packages,
fixtures), give it a limit sized for the slowest runner at several times today's
content. Measure speed in a separate benchmark gate with an explicit budget. A
fixed timeout quietly turns content growth into a CI failure on one platform.

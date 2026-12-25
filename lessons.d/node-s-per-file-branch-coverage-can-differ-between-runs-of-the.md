---
category: Testing & coverage
---

# Node's per-file branch coverage can differ between runs of the same code on the same version

**What happened.** A per-file 95% branch gate passed locally and failed CI with
93.75% for `harness.ts`. Both used Node 22.23.5. Repeating the same `node --test
--experimental-test-coverage` command locally gave 96.77% (62 branches, 60 hit)
in most runs and 93.75% (64 branches, 60 hit) in some. Node merges the V8 block
ranges of every test process, and two ranges that no test ran were listed only
in some runs, so both the total and the percentage moved.

**Fix.** Cover the branches nothing runs: take the `BRDA` lines ending in `,0`
or `,-` from the lcov of several runs, including a low one, and add tests that
assert what those paths do.

**Next time.** Do not treat one local pass close to the threshold as a pass, and
do not assume a CI difference is a Node version difference. Check the version in
the job log, then run the gate repeatedly and compare `BRF` as well as `BRH`.

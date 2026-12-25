- **Tested: the resolver's depth contract holds for every tag that nests
  (#22272 review).**
  - `tests/resolver_depth_contract.rs` nested only `Column`. The review
    measured `HostTable` overflowing a 1 MB debug stack between 85 and 90
    levels, where `Column` took more than 96. The test now finds the tags
    that emit their children (a 3-deep chain reaches a marked leaf) and
    pins the 22 it finds. It drives each one, and all of them in turn, to
    exactly `ResolveBudget::DEFAULT.max_depth` on a 1 MB thread. Negative
    control: at depth 100 the test aborts on a stack overflow.

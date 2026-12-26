## [Unreleased] - nightly review fixes (gallery-corpus)

- `Case` carries a `Validity`; manifest cases are `Known`.
- `for_each_*_member` return `LeftOut`, naming the oversized members.
- The compressed bytes read from one zip are bounded by twice its length.

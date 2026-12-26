### Changed — Register the tls-platform changelog for sharding

Add `code/packages/rust/tls-platform/CHANGELOG.md` to `DOC_SHARD_PLANS`, with a
small-document floor in the tests, so concurrent TLS changes add separate shard
files (#22149).

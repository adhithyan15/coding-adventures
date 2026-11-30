# D174 bitmap reference manifest

This immutable, test-only copy is the genuine `warrant-test-evidence-v1`
manifest emitted by the Warrant writer for source checkpoint
`33e3725463df3deecdf4b2ff99f830d88a4cb7c0` and retained from the authorized
Linux pilot. Its exact bytes have SHA-256
`0470265162ccc5bec8ed627b2532183c738cbdeb4a94fb7f7527aa36cb91999d`.

The manifest's source and Warrant spec pins are checked against the checked-in
`vos-sched-fp-bitmap/src/` tree and `code/specs/vos-sched-fp-bitmap.warrant` by
the tests. This file exists only to exercise manifest parsing and roster
validation when BUILD has cleared the mutable package output. It is never read
by the D174 BUILD or accepted as fresh package evidence. Do not edit its rows or
digests by hand; update it only from an independently verified real writer
output for a deliberately updated pinned fixture.
The corresponding `evidence.bindings` input had SHA-256
`ef2ad9c08dd7fa74080c6197ea9350d1665f98921c24360243d935ae643f52d0` at that
checkpoint and is pinned by the reference-manifest tests.

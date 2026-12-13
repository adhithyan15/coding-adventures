# D174 bitmap reference manifest

The real Warrant writer emitted this exact `warrant-test-evidence-v1`
manifest during the authorized Linux pilot at source head
`0ba5ddfab3e3f1e9033b7bd944f23379a30e6079`, run identity
`/tmp/vos-d174-pilot-0ba5-Smnhnh/run-identity.txt`. The retained positive
manifest is
`.git/vos-d174-locks/run-ef5ae62ccc427e93b8e141ab320d6c31/positive.manifest.json`;
its bytes match this fixture exactly and have SHA-256
`0470265162ccc5bec8ed627b2532183c738cbdeb4a94fb7f7527aa36cb91999d`.
The package manifest committed at source head
`33e3725463df3deecdf4b2ff99f830d88a4cb7c0` has identical bytes; this test
fixture copies those bytes. The recorded pilot executed at
`0ba5ddfab3e3f1e9033b7bd944f23379a30e6079`.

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

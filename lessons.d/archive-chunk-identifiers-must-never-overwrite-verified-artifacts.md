---
category: Repo policy / workflow reminders
---

# Archive chunk identifiers must never overwrite verified artifacts

The test-binary relocation script restarted its chunk counter at `002` after an
earlier run had already published `chunk-002.tar.zst` and its index. The second
run replaced those files and removed the original three binaries after checking
only the newly written archive. The replacement archive was internally valid,
but the first three test-binary identities no longer had a durable archive
entry. Recovery required rebuilding those exact targets and proving that the
new executable bytes matched the original manifest before archiving them again.

An archive name is a unique artifact identity, not a reusable batch slot. Pick
the next ID by scanning all published indexes and artifacts, then create the
temporary archive and index with exclusive creation. Publish final names with a
no-replace operation; `zstd -o` and ordinary rename/replace can overwrite an
existing file. If any final path already exists, abort without changing it or
removing source files. Before reclaiming a source, verify the published
archive, read back every member's bytes and mode, and compare them with the
pre-removal manifest.

Add a negative-control test that deliberately tries to reuse a chunk ID. It
must fail while leaving the existing archive, index, and source copies byte for
byte unchanged. Keep immutable final artifacts separate from partial files and
only publish the manifest after the full member readback succeeds.

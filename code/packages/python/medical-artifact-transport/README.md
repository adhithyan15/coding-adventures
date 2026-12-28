# Medical artifact transport

Page model weights or move checkpoint parts through explicit byte streams instead
of binding the training controller or expert router to a local disk.

`Part` binds a logical name, SHA256 and length. `fetch(part, reader)` verifies a
bounded complete stream before returning bytes for a model loader. `transfer`
copies a closed `Artifact` into an injected publisher's private staging area and
commits only after all parts match. Conditional version publication belongs to
the publisher; a stale version cannot silently overwrite another writer.

```python
from medical_artifact_transport import Artifact, Part, fetch, transfer

# Bind known_sha/length from a trusted model manifest. Services are supplied by
# the consumer and scoped to these exact immutable objects/destination.
part = Part("weights.npz", known_sha, length)
weights = fetch(part, reader)
snapshot = transfer(Artifact((part,)), reader, publisher, expected_version=old_version)
```

The same interfaces admit memory, local-file, virtual-filesystem and object-store
adapters. This package ships no SDK, credentials, paths, native default, retry or
fallback. Provider authority and behaviour must be qualified separately; interface
checks and hashes do not prove atomicity, authenticity or OS confinement. Source
timeouts, streaming request cleanup and preservation of failed staging evidence
belong to explicit adapters. A missing existing head is corruption, not a fresh
`None` version. An object-store implementation may use immutable part objects and
multipart staging followed by conditional head publication.

Chunks are1..64KiB; at most65,536 chunks/part. Parts are at most64MiB, artifacts
at most16parts/256MiB. `fetch` intentionally materializes one verified part:
transport streaming is not incremental NumPy decoding. Model/schema/optimizer,
TRAIN/DEV/TEST and clinical acceptance remain outside this transport.

Tests use explicit in-memory/remote-like streams and conditional staging with
corruption, interruption and stale-version controls; they are not an S3 integration
test or a claim that every disk/backend has been implemented.

The narrow Python protocols are an explicit manual bridge: generated interface
coverage for this application is not claimed. Adapters must be separately
selected, scoped, analysed and qualified under VER00 section8.6.4.

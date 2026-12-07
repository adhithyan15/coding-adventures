# storage-leveldb-bootstrap-plan

This package composes the detached bytes and names for a minimal LevelDB 1.23
namespace: `CURRENT`, `MANIFEST-000001`, and an empty `000002.log`. `Compose`
performs no filesystem IO and creates no files or directories. The returned
plan describes the entries a caller can create in a namespace it manages.
Each file's data is freshly allocated and owned by the returned plan.

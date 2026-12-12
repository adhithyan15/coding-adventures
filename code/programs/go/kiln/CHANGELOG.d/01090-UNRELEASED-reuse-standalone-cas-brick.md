### Unreleased — reuse the standalone verified CAS brick

- Replace the declared-package pilot's private CAS storage implementation
  with the existing Python content-addressable-storage package's CAS02 API.
  Bind SHA-256 and a context-managed filesystem backend explicitly at the
  application boundary; publication, corruption checks and descriptor lifetime
  belong to the reusable package.
- Address the CAS component's recursive Python-source glob and capability
  manifest, binding a canonical relative-path/digest index into the graph's
  stage identities. New helpers need no central file-list edit. The generic
  store has no Kiln, Go, change-shard or Git policy.
- Include CAS package and contract changes in the focused hosted workflow's
  trigger paths. Generated BUILD files, graphs, snapshots and CAS data remain
  uncommitted; digest-only native receipts still do not provide output blobs.

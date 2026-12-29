- Add `OrchestratorProfile::from_manifests`. It is stronger than `from_json` --
  it runs `AgentManifest::validate` per host, including the version-to-field
  binding `HostProfile::validate` knows nothing about, and then
  `OrchestratorProfile::validate`, which `from_json` never calls at all -- but
  it does **not** by itself establish integrity, and its doc comment says so.
  `AgentManifest`'s fields are all `pub`, so binding a manifest to a verified
  package is the caller's job; `spawn_deno_from_package` is the entry point
  that does it.

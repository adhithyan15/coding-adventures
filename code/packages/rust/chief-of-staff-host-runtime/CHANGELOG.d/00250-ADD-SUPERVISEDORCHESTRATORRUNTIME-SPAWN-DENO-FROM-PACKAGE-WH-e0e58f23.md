- Add `SupervisedOrchestratorRuntime::spawn_deno_from_package`, which reads the
  agent manifest from `package.manifest_bytes()` after verifying the package
  and derives the whole orchestrator profile from it. One package, one
  manifest, one host.

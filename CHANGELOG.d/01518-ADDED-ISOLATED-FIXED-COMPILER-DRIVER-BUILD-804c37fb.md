### Added: isolated fixed compiler-driver build

Build only fixed trusted candidate-free compiler API probe source under a
separate384-file/1GiB profile, preserving earlier compiler limits. Pin full
compiler context, source and metadata/support bytes; scope unstable features
only to this build command and verify passive output plus owned cleanup.
No produced driver runs on the host or in this build slice. Record actual
native bytes as unauthenticated diagnostics. Complete structured inventory,
semantic/interface/dependency/runtime/evidence/policy/owner binding remains
future work; no capability verdict, eligibility or F13 pass is introduced.

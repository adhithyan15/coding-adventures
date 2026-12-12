### Added validated host snapshots for CA assurance reports (D171a)

Add a bounded `ValidatedHostRun` API that validates one exact host test-manifest snapshot against the complete source-derived Warrant suite registration plan. It preserves active B1/B2 diagnostics and explicit empty rosters, returns `NoRoles` without points when legacy bindings cannot reconstruct the registrations, and makes no execution-authenticity or assurance-strength claim. The existing full evidence loader and report checks retain their sidecar and strength gates.

# Clean owned installed cases before handoff

After an installed case factory returns, the controller now saves its cleanup
callable before setup and calls it once if setup, context/source plan assembly,
or final input validation fails before handoff. Cleanup failures remain
secondary to the original exception. A successful plan/capture handoff keeps
cleanup with the existing capture lifecycle.

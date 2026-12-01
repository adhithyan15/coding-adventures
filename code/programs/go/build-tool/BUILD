go build -o build-tool .
# Shard the suite: the eight repository-wide tests below need ~17m on
# windows-2025 (vs ~2m for the rest of the package), so they run in their
# own binary with a 25m budget. The -skip list must stay identical to the
# -run list, so every test runs exactly once. Double quotes (not single)
# because Windows lines run under cmd /C.
go test -timeout=25m -count=1 -run "TestDSPFiltersBootstrapChangesSelectTheirConsumers|TestGameClockCLIFallbackCacheUsesEveryExternalInput|TestFixedPointCLIFallbackCacheUsesEveryExternalInput|TestFixedPointRustFilteredPlanEmitAndReplaySelectsAllInputs|TestGameClockRustFilteredPlanEmitAndReplaySelectsAllInputs|TestRepositoryProofToolDiffClosureSurvivesTypeScriptExecutionFilter|TestPersistedCacheUsesCompleteTypeScriptProofToolClosure|TestFixedPointVerifierInputsSelectExactConsumersInRustPlans" . -v
go test -timeout=15m -count=1 -skip "TestDSPFiltersBootstrapChangesSelectTheirConsumers|TestGameClockCLIFallbackCacheUsesEveryExternalInput|TestFixedPointCLIFallbackCacheUsesEveryExternalInput|TestFixedPointRustFilteredPlanEmitAndReplaySelectsAllInputs|TestGameClockRustFilteredPlanEmitAndReplaySelectsAllInputs|TestRepositoryProofToolDiffClosureSurvivesTypeScriptExecutionFilter|TestPersistedCacheUsesCompleteTypeScriptProofToolClosure|TestFixedPointVerifierInputsSelectExactConsumersInRustPlans" ./... -v

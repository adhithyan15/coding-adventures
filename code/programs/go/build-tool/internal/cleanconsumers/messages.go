package cleanconsumers

// # Messages: every sentence a person reads
//
// The sentences this package writes, in one catalog (KILN18 §3.5.1: no fmt
// in the build tool). Programs branch on Outcome, ExitCode and errors.Is,
// never on this text.

const (
	msgBadShard      = "consumer shard must be i/n with 1 <= i <= n"
	msgBadLimits     = "consumer cap and budget must not be negative"
	msgCleaning      = "cleaning before "
	msgRefuseHead    = "refusing to clean the checkout"
	msgRefuseBase    = "refusing to clean the baseline checkout"
	msgBaseline      = "baseline"
	msgNoPaths       = "no paths to clean"
	msgOutsidePath   = " is not a path inside the checkout"
	msgAssumed       = " files are marked assume-unchanged (git update-index --no-assume-unchanged), first "
	msgDirty         = " modified or untracked files (commit or remove them), first "
	msgNotRegular    = " is not a regular file at "
	msgTooLarge      = " is too large at "
	msgTitle         = "## TypeScript clean-checkout consumers\n\n"
	msgUndecided     = "**Undecided, do not read as a pass:** "
	msgTriggers      = "### Triggers"
	msgRan           = "Ran "
	msgSelectedOnly  = "Selected (not run) "
	msgOf            = " of "
	msgConsumers     = " consumers."
	msgPrerequisite  = " (prerequisite "
	msgFailedSuffix  = " failed)"
	msgNewFailures   = "New failures"
	msgNoBaseline    = "Failures (no baseline given, so all count as new)"
	msgPreExisting   = "Pre-existing failures (also fail at base)"
	msgPassedOnRetry = "Passed only on retry"
	msgSelected      = "Selected"
	msgNotSampled    = "Not sampled"
)

// failure says what was being done when cause stopped it.
type failure struct {
	doing string
	cause error
}

func (f failure) Error() string { return f.doing + ": " + f.cause.Error() }
func (f failure) Unwrap() error { return f.cause }

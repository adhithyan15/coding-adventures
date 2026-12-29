package recmerge

// # Messages: the words of every void cause
//
// A void cause is a line that `kiln record-merge` prints under "run VOID"
// (writeMergeReport, in the module root's mergecmd.go): it tells a person
// why nothing was written.  Every word of every cause is a constant in this
// file.  causes.go joins the constants with the values (a shard index, a
// package path, an error's text) using strconv and +, never fmt (KILN18
// §3.5.1, issue #21842).  Rewording a cause is an edit here and nowhere
// else.
//
// # These words are recorded bytes, not free text
//
// A cause is not only read by a person: it is part of the verdict.
//
//   - Result.RunVoid is SORTED by these bytes and keeps only the first
//     MaxCauses, so rewording one cause can change which causes are shown.
//   - causeSet counts DISTINCT causes by a hash of these bytes
//     (Result.RunVoidCount): two causes that read alike count once.
//   - Tests here, and the sandbox record tests at the module root, find a
//     cause by a piece of its text ("M2b shard 0: 1 changed tracked",
//     "writes_complete is false: pkg/a").
//
// So the bytes are exactly those that the fmt format strings produced
// before this file existed.  TestCauseBytesMatchFmt (causes_test.go) holds
// every builder in causes.go to its old format string, for negative, zero
// and extreme numbers, empty strings and strings that need quoting.  A
// translation, or any rewording, is a change to the verdict's format and
// must update that test on purpose.
//
// # How to read a group
//
// Each group is one cause or one family of causes.  A fragment ends where
// a value goes in.  The comment above each fragment shows the whole cause,
// with <n> for a number (strconv.Itoa, as %d printed it), <q> for a quoted
// string (strconv.Quote, as %q printed it) and <s> for a string pasted as
// it is.  The rule numbers (B2, M3, ...) are those of KILN04 section 7.1.

// The separators between a cause's parts.
const (
	msgSep        = ": "
	msgOpenParen  = " ("
	msgCloseParen = ")"
	msgSlash      = "/"
)

// The run is too large to analyse (KILN04 2.7).  No values.
const (
	msgSizeRetained = "size: the records hold more than the retained-text cap"
	msgSizeBudget   = "size: the overlap walks exceeded the work budget"
)

// The regenerated plan cannot describe a partition.
const (
	// plan: no shards
	msgPlanNoShards = "plan: no shards"

	// plan: shard indexes are not 0..<n> (index <n>)
	msgPlanIndexes = "plan: shard indexes are not 0.."
	msgPlanIndexAt = " (index "

	// plan: shard <n> names package <q> invalidly or twice
	// plan: shard <n> is assigned <q>, which it does not run
	msgPlanShard      = "plan: shard "
	msgPlanNames      = " names package "
	msgPlanInvalidly  = " invalidly or twice"
	msgPlanIsAssigned = " is assigned "
	msgPlanDoesNotRun = ", which it does not run"

	// plan: <q> is assigned to shards <n> and <n>
	// plan: <q> is run by shard <n> but assigned to none
	// plan: <n> package(s) are not of the sealed language selection
	// plan: <n> package(s) have a prerequisite the plan does not run
	// plan: <s>                (the partition digest's error text)
	msgPlan           = "plan: "
	msgPlanAssignedTo = " is assigned to shards "
	msgPlanAnd        = " and "
	msgPlanRunBy      = " is run by shard "
	msgPlanNoneOwns   = " but assigned to none"
	msgPlanOutside    = " package(s) are not of the sealed language selection"
	msgPlanNotClosed  = " package(s) have a prerequisite the plan does not run"

	// plan: the default (all languages) selection, but the plan leaves out <n> graph package(s)
	msgPlanLeavesOut = "plan: the default (all languages) selection, but the plan leaves out "
	msgPlanGraphPkgs = " graph package(s)"
)

// The shards supplied are not one per plan index (B2).
const (
	// binding: a nil shard was supplied
	msgNilShard = "binding: a nil shard was supplied"

	// binding B2: shard <n> was supplied more than once
	// binding B2: shard <n> is missing
	msgB2Shard     = "binding B2: shard "
	msgB2Twice     = " was supplied more than once"
	msgB2IsMissing = " is missing"
)

// A shard's binding, header or record set does not match the merge's own
// run (B2-B5).  Every such cause is
//
//	binding shard <n>: <what>
//
// and <what> is one of the sentences below, some with values of their own.
const (
	msgBindingShard = "binding shard "

	// <what> with no values.
	msgB3Language    = "B3 the language selection differs from the one the merge declared"
	msgOutsidePlan   = "the artifact index is outside the plan"
	msgB4OtherHeader = "B4 the header names another binding"
	msgB3Repository  = "B3 another repository"
	msgB3Run         = "B3 another run"
	msgB3Attempt     = "B3 a later attempt"
	msgB3Revision    = "B3 another revision"
	msgB3Graph       = "B3 the graph differs from the regenerated one"
	msgB3Steps       = "B3 the steps differ from the regenerated ones"
	msgB3Partition   = "B3 the partition differs from the regenerated one"
	msgB3HostFacts   = "B3 host-facts.json is not the file the binding names"
	msgB3Inventory   = "B3 inventory.json is not the file the binding names"

	// B2 the binding says it is shard <n>
	// B2 the header says it is shard <n>
	// B2 shard_count <n>/<n>, the plan has <n>
	msgB2BindingSays = "B2 the binding says it is shard "
	msgB2HeaderSays  = "B2 the header says it is shard "
	msgB2ShardCount  = "B2 shard_count "
	msgB2PlanHas     = ", the plan has "

	// B3 recorder <n>, this merge is for <n>
	msgB3Recorder = "B3 recorder "
	msgB3MergeFor = ", this merge is for "

	// B4 <s>                   (the record's validation error text)
	// B4 a record of another binding: <s>
	// B4 two records for <s>
	// B4 a record for <s>, which the shard does not run
	// B4 no record for <s>
	msgB4             = "B4 "
	msgB4OtherBinding = "B4 a record of another binding: "
	msgB4TwoRecords   = "B4 two records for "
	msgB4RecordFor    = "B4 a record for "
	msgB4ShardNotRun  = ", which the shard does not run"
	msgB4NoRecordFor  = "B4 no record for "

	// B5 the merge refuses <s> (<s>), the shard keyed it
	// B5 the weak key of <s> differs
	// B5 the shard refused <s> (<s>), the merge says <q>
	msgB5MergeRefuses = "B5 the merge refuses "
	msgB5ShardKeyedIt = "), the shard keyed it"
	msgB5WeakKeyOf    = "B5 the weak key of "
	msgB5Differs      = " differs"
	msgB5ShardRefused = "B5 the shard refused "
	msgB5MergeSays    = "), the merge says "
)

// The merge cannot compute keys at all, or computing one failed.
const (
	// keys: the merge has no key source
	msgNoKeySource = "keys: the merge has no key source"

	// keys: <s>: <s>          (the action, the Keys error's text)
	msgKeys = "keys: "
)

// A shard's header says its tree was not clean (M3, M-2), or names a void
// token this merge does not know.
const (
	// M3 shard <n>: <n> paths on the disk after the build are explained by no trace
	// M3 shard <n>: <s>       (the header's void token)
	msgM3Shard       = "M3 shard "
	msgM3Unexplained = " paths on the disk after the build are explained by no trace"

	// M2b shard <n>: <n> changed tracked paths are covered by no tracked_writes
	msgM2bShard     = "M2b shard "
	msgM2bUncovered = " changed tracked paths are covered by no tracked_writes"

	// shard <n>: unknown void token <q>
	msgShard        = "shard "
	msgUnknownToken = ": unknown void token "
)

// An action's write set is unknown (M1), it observed a path nothing
// explains (M2), or it read another action's output (M-3).
const (
	// M1 shard <n>: <why>: <s>     (<why> is below, <s> the action)
	msgM1Shard = "M1 shard "

	// M2 shard <n>: <s> observed <s>, which nothing explains
	msgM2Shard           = "M2 shard "
	msgM2Observed        = " observed "
	msgM2NothingExplains = ", which nothing explains"

	// M3 order-dependent: <s> read another action's output or listing
	msgM3OrderDependent = "M3 order-dependent: "
	msgM3ReadAnother    = " read another action's output or listing"
)

// The <why> of an M1 cause: why one copy of an action has an unknown write
// set (merger.unknown).  The first group makes the write set unknown; the
// second marks an execution that did not run to completion (M-1).
const (
	msgWhyUnknownWrites   = "unknown_writes " // then the record's unknown_writes value
	msgWhyCompleteMissing = "writes_complete is missing"
	msgWhyCompleteFalse   = "writes_complete is false"
	msgWhyRecipeMismatch  = "recipe-mismatch"
	msgWhyTraceIncomplete = "trace-incomplete (the classifier does not report writes_complete yet)"
	msgWhyUnclean         = "a step's tracer did not finish cleanly"

	msgWhyStatus       = "status " // then the record's status
	msgWhyStepsMissing = "steps-missing"
	msgWhyDaemonLeft   = "daemon-left"
)

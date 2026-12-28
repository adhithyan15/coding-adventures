package recmerge

import (
	"hash/fnv"
	"sort"
	"strconv"
)

// causeSet holds the causes of a void in bounded memory: the exact number of
// DISTINCT causes (as 64-bit hashes, 8 bytes each rather than the text) and
// only the smallest MaxCauses of them as strings.  "The smallest k of a
// stream" does not depend on arrival order, so the result is deterministic.
type causeSet struct {
	seen map[uint64]struct{}
	top  []string
}

func newCauseSet() *causeSet { return &causeSet{seen: map[uint64]struct{}{}} }

func (c *causeSet) add(s string) {
	h := fnv.New64a()
	_, _ = h.Write([]byte(s))
	if _, dup := c.seen[h.Sum64()]; dup {
		return
	}
	c.seen[h.Sum64()] = struct{}{}
	i := sort.SearchStrings(c.top, s)
	if i >= MaxCauses {
		return
	}
	c.top = append(c.top, "")
	copy(c.top[i+1:], c.top[i:])
	c.top[i] = s
	if len(c.top) > MaxCauses {
		c.top = c.top[:MaxCauses]
	}
}

func (c *causeSet) count() int { return len(c.seen) }

func (c *causeSet) list() []string { return append([]string{}, c.top...) }

// # Building a cause without fmt
//
// Each function below builds one cause (or one <what> of a "binding shard"
// cause) from the constants of messages.go and its values.  A value goes
// in one of four ways, chosen to give exactly the bytes the old format
// verb gave:
//
//	verb   value    now                     why it is the same bytes
//	%d     int      strconv.Itoa            both print base 10, with '-' for negatives
//	%q     string   strconv.Quote           fmt's %q without flags IS strconv.Quote
//	%s     string   the string itself       %s of a string copies it
//	%v     error    err.Error()             %v of an error calls Error()
//
// The one place they could differ is an error whose Error method panics:
// fmt recovered and printed a "%!v(PANIC=...)" marker, and this panics.
// Every error formatted here comes from recfmt's validators, recfmt's
// PartitionDigest or the injected Keys, and none of them panics in Error.
//
// Every number formatted in this package is an int (recfmt's shard
// indexes and counts, legacy.RecorderVersion), so there is no wider integer
// type to convert.  TestCauseBytesMatchFmt holds each function below to its
// old format string.

// num is how %d printed an int.
func num(n int) string { return strconv.Itoa(n) }

// quote is how %q printed a string.
func quote(s string) string { return strconv.Quote(s) }

// The plan (checkPlan, checkBindings).

func causePlanIndexes(last, index int) string {
	return msgPlanIndexes + num(last) + msgPlanIndexAt + num(index) + msgCloseParen
}

func causePlanNamesInvalidly(shard int, pkg string) string {
	return msgPlanShard + num(shard) + msgPlanNames + quote(pkg) + msgPlanInvalidly
}

func causePlanAssignedNotRun(shard int, pkg string) string {
	return msgPlanShard + num(shard) + msgPlanIsAssigned + quote(pkg) + msgPlanDoesNotRun
}

func causePlanAssignedTwice(pkg string, first, second int) string {
	return msgPlan + quote(pkg) + msgPlanAssignedTo + num(first) + msgPlanAnd + num(second)
}

func causePlanUnassigned(pkg string, shard int) string {
	return msgPlan + quote(pkg) + msgPlanRunBy + num(shard) + msgPlanNoneOwns
}

func causePlanError(err error) string { return msgPlan + err.Error() }

func causePlanOutside(n int) string { return msgPlan + num(n) + msgPlanOutside }

func causePlanNotClosed(n int) string { return msgPlan + num(n) + msgPlanNotClosed }

func causePlanLeavesOut(n int) string { return msgPlanLeavesOut + num(n) + msgPlanGraphPkgs }

// The shard set (collectShards).

func causeShardTwice(shard int) string { return msgB2Shard + num(shard) + msgB2Twice }

func causeShardMissing(shard int) string { return msgB2Shard + num(shard) + msgB2IsMissing }

// A shard's binding (checkBindings, checkRecordSet, checkWeakKeys): the
// cause is causeBinding(shard, what), and what is a msgB* constant or one
// of the what* functions.

func causeBinding(shard int, what string) string {
	return msgBindingShard + num(shard) + msgSep + what
}

func whatBindingSays(index int) string { return msgB2BindingSays + num(index) }

func whatHeaderSays(index int) string { return msgB2HeaderSays + num(index) }

func whatShardCount(binding, header, plan int) string {
	return msgB2ShardCount + num(binding) + msgSlash + num(header) + msgB2PlanHas + num(plan)
}

func whatRecorder(got, want int) string { return msgB3Recorder + num(got) + msgB3MergeFor + num(want) }

func whatRecordInvalid(err error) string { return msgB4 + err.Error() }

func whatOtherBinding(action string) string { return msgB4OtherBinding + action }

func whatTwoRecords(action string) string { return msgB4TwoRecords + action }

func whatRecordNotRun(action string) string { return msgB4RecordFor + action + msgB4ShardNotRun }

func whatNoRecord(pkg string) string { return msgB4NoRecordFor + pkg }

func whatMergeRefuses(action, refusal string) string {
	return msgB5MergeRefuses + action + msgOpenParen + refusal + msgB5ShardKeyedIt
}

func whatWeakKeyDiffers(action string) string { return msgB5WeakKeyOf + action + msgB5Differs }

func whatShardRefused(action, shardRefusal, mergeRefusal string) string {
	return msgB5ShardRefused + action + msgOpenParen + shardRefusal + msgB5MergeSays + quote(mergeRefusal)
}

// The keys (checkWeakKeys).

func causeKeys(action string, err error) string { return msgKeys + action + msgSep + err.Error() }

// A shard's header (checkHeaders).

func causeUnexplainedPaths(shard, n int) string {
	return msgM3Shard + num(shard) + msgSep + num(n) + msgM3Unexplained
}

func causeUncoveredTracked(shard, n int) string {
	return msgM2bShard + num(shard) + msgSep + num(n) + msgM2bUncovered
}

func causeHeaderVoid(shard int, token string) string { return msgM3Shard + num(shard) + msgSep + token }

func causeUnknownToken(shard int, token string) string {
	return msgShard + num(shard) + msgUnknownToken + quote(token)
}

// An action (completeness, orderDependence).

func causeUnknownWrites(shard int, why, action string) string {
	return msgM1Shard + num(shard) + msgSep + why + msgSep + action
}

func causeUnexplainedObservation(shard int, action, path string) string {
	return msgM2Shard + num(shard) + msgSep + action + msgM2Observed + path + msgM2NothingExplains
}

func causeOrderDependent(action string) string {
	return msgM3OrderDependent + action + msgM3ReadAnother
}

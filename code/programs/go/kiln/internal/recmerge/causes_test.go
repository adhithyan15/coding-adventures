package recmerge

import (
	"errors"
	"fmt"
	"math"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/recfmt"
)

// # The void causes are the same bytes they were under fmt
//
// Until issue #21842 the merge built every void cause with
// fmt.Sprintf(format, args...).  The causes are part of the verdict (see
// messages.go: Result.RunVoid is sorted and capped by their bytes, and
// RunVoidCount counts distinct bytes), so moving off fmt must not change a
// single byte.  This test is the proof: each builder of causes.go is
// called on every combination of awkward values and compared with
// fmt.Sprintf of the format string merge.go used before.  Tests may use
// fmt; only shipped code may not (KILN18 §3.5.1).
//
// The formats below are copied from merge.go as it was before the change.
// Where the old code nested one Sprintf in another (bad(fmt.Sprintf(...))
// inside "binding shard %d: %s"), the format is the two joined: %s of a
// string copies it, so the bytes are the same.

// The values every parameter is tried with.  Numbers: zero, one, negative,
// the extremes of int (every formatted number is an int; there is no
// uint64 in these causes) and of int32.  Strings: empty, ordinary,
// spaces, quotes and backslashes, control characters, invalid UTF-8,
// non-ASCII, text that looks like a format verb or a placeholder, and a
// long one.  Errors: an empty message, an ordinary one, one that looks like
// format verbs, and a wrapped one with a newline.
var (
	causeInts = []int{0, 1, -1, 42, math.MaxInt, math.MinInt, math.MaxInt32, math.MinInt32}

	causeStrings = []string{
		"",
		"pkg/a",
		"code/packages/go/a b",
		`say "hi" \ there`,
		"new\nline\ttab\r",
		"\x00\x07\x1b\x7f",
		"\xff\xfe invalid",
		"é ☃ \u2028",
		"100% %d %s %q %v %!",
		"{0} {1}",
		strings.Repeat("long/", 80),
	}

	causeErrs = []error{
		errors.New(""),
		errors.New("boom"),
		errors.New("100% %d %s"),
		fmt.Errorf("wrap: %w", errors.New("inner\nline")),
	}
)

// causeCase is one builder (or one way merge.go composes builders) and the
// format string it replaced.  build's parameters, in order, are the
// format's arguments, in order: ints, strings and errors.
type causeCase struct {
	format string
	build  any
}

func causeCases() []causeCase {
	b := func(what string) func(int) string { return func(i int) string { return causeBinding(i, what) } }
	return []causeCase{
		// No values: the format was the whole cause.
		{"size: the records hold more than the retained-text cap", func() string { return msgSizeRetained }},
		{"size: the overlap walks exceeded the work budget", func() string { return msgSizeBudget }},
		{"plan: no shards", func() string { return msgPlanNoShards }},
		{"binding: a nil shard was supplied", func() string { return msgNilShard }},
		{"keys: the merge has no key source", func() string { return msgNoKeySource }},

		// checkPlan and checkBindings.
		{"plan: shard indexes are not 0..%d (index %d)", causePlanIndexes},
		{"plan: shard %d names package %q invalidly or twice", causePlanNamesInvalidly},
		{"plan: shard %d is assigned %q, which it does not run", causePlanAssignedNotRun},
		{"plan: %q is assigned to shards %d and %d", causePlanAssignedTwice},
		{"plan: %q is run by shard %d but assigned to none", causePlanUnassigned},
		{"plan: %v", causePlanError},
		{"plan: %d package(s) are not of the sealed language selection", causePlanOutside},
		{"plan: %d package(s) have a prerequisite the plan does not run", causePlanNotClosed},
		{"plan: the default (all languages) selection, but the plan leaves out %d graph package(s)", causePlanLeavesOut},

		// collectShards.
		{"binding B2: shard %d was supplied more than once", causeShardTwice},
		{"binding B2: shard %d is missing", causeShardMissing},

		// checkBindings: bad(what) was m.void("binding shard %d: %s", i, what).
		{"binding shard %d: %s", causeBinding},
		{"binding shard %d: B3 the language selection differs from the one the merge declared", b(msgB3Language)},
		{"binding shard %d: the artifact index is outside the plan", b(msgOutsidePlan)},
		{"binding shard %d: B2 the binding says it is shard %d", func(i, x int) string { return causeBinding(i, whatBindingSays(x)) }},
		{"binding shard %d: B2 the header says it is shard %d", func(i, x int) string { return causeBinding(i, whatHeaderSays(x)) }},
		{"binding shard %d: B2 shard_count %d/%d, the plan has %d", func(i, bc, hc, n int) string {
			return causeBinding(i, whatShardCount(bc, hc, n))
		}},
		{"binding shard %d: B4 the header names another binding", b(msgB4OtherHeader)},
		{"binding shard %d: B3 another repository", b(msgB3Repository)},
		{"binding shard %d: B3 another run", b(msgB3Run)},
		{"binding shard %d: B3 a later attempt", b(msgB3Attempt)},
		{"binding shard %d: B3 another revision", b(msgB3Revision)},
		{"binding shard %d: B3 recorder %d, this merge is for %d", func(i, got, want int) string {
			return causeBinding(i, whatRecorder(got, want))
		}},
		{"binding shard %d: B3 the graph differs from the regenerated one", b(msgB3Graph)},
		{"binding shard %d: B3 the steps differ from the regenerated ones", b(msgB3Steps)},
		{"binding shard %d: B3 the partition differs from the regenerated one", b(msgB3Partition)},
		{"binding shard %d: B3 host-facts.json is not the file the binding names", b(msgB3HostFacts)},
		{"binding shard %d: B3 inventory.json is not the file the binding names", b(msgB3Inventory)},

		// checkRecordSet.
		{"binding shard %d: B4 %v", func(i int, err error) string { return causeBinding(i, whatRecordInvalid(err)) }},
		{"binding shard %d: B4 a record of another binding: %s", func(i int, a string) string { return causeBinding(i, whatOtherBinding(a)) }},
		{"binding shard %d: B4 two records for %s", func(i int, a string) string { return causeBinding(i, whatTwoRecords(a)) }},
		{"binding shard %d: B4 a record for %s, which the shard does not run", func(i int, a string) string { return causeBinding(i, whatRecordNotRun(a)) }},
		{"binding shard %d: B4 no record for %s", func(i int, p string) string { return causeBinding(i, whatNoRecord(p)) }},

		// checkWeakKeys.
		{"keys: %s: %v", causeKeys},
		{"binding shard %d: B5 the merge refuses %s (%s), the shard keyed it", func(i int, a, r string) string {
			return causeBinding(i, whatMergeRefuses(a, r))
		}},
		{"binding shard %d: B5 the weak key of %s differs", func(i int, a string) string { return causeBinding(i, whatWeakKeyDiffers(a)) }},
		{"binding shard %d: B5 the shard refused %s (%s), the merge says %q", func(i int, a, sr, mr string) string {
			return causeBinding(i, whatShardRefused(a, sr, mr))
		}},

		// checkHeaders.
		{"M3 shard %d: %d paths on the disk after the build are explained by no trace", causeUnexplainedPaths},
		{"M2b shard %d: %d changed tracked paths are covered by no tracked_writes", causeUncoveredTracked},
		{"M3 shard %d: %s", causeHeaderVoid},
		{"shard %d: unknown void token %q", causeUnknownToken},

		// completeness: "M1 shard %d: %s: %s" with each why of merger.unknown.
		{"M1 shard %d: %s: %s", causeUnknownWrites},
		{"M1 shard %d: unknown_writes %s: %s", func(i int, u, a string) string { return causeUnknownWrites(i, msgWhyUnknownWrites+u, a) }},
		{"M1 shard %d: writes_complete is missing: %s", func(i int, a string) string { return causeUnknownWrites(i, msgWhyCompleteMissing, a) }},
		{"M1 shard %d: writes_complete is false: %s", func(i int, a string) string { return causeUnknownWrites(i, msgWhyCompleteFalse, a) }},
		{"M1 shard %d: recipe-mismatch: %s", func(i int, a string) string { return causeUnknownWrites(i, msgWhyRecipeMismatch, a) }},
		{"M1 shard %d: trace-incomplete (the classifier does not report writes_complete yet): %s", func(i int, a string) string {
			return causeUnknownWrites(i, msgWhyTraceIncomplete, a)
		}},
		{"M1 shard %d: a step's tracer did not finish cleanly: %s", func(i int, a string) string { return causeUnknownWrites(i, msgWhyUnclean, a) }},
		{"M1 shard %d: status %s: %s", func(i int, st, a string) string { return causeUnknownWrites(i, msgWhyStatus+st, a) }},
		{"M1 shard %d: steps-missing: %s", func(i int, a string) string { return causeUnknownWrites(i, msgWhyStepsMissing, a) }},
		{"M1 shard %d: daemon-left: %s", func(i int, a string) string { return causeUnknownWrites(i, msgWhyDaemonLeft, a) }},
		{"M2 shard %d: %s observed %s, which nothing explains", causeUnexplainedObservation},

		// orderDependence.
		{"M3 order-dependent: %s read another action's output or listing", causeOrderDependent},
	}
}

var (
	intType   = reflect.TypeOf(0)
	strType   = reflect.TypeOf("")
	errorType = reflect.TypeOf((*error)(nil)).Elem()
)

// eachCall calls fn with every combination of the pools' values for its
// parameter types, and hands the arguments and the result to check.
func eachCall(t *testing.T, format string, fn any, check func(args []any, got string)) {
	t.Helper()
	v := reflect.ValueOf(fn)
	ft := v.Type()
	if ft.Kind() != reflect.Func || ft.NumOut() != 1 || ft.Out(0) != strType {
		t.Fatalf("%q: builder %T is not a func(...) string", format, fn)
	}
	pools := make([][]reflect.Value, ft.NumIn())
	for i := range pools {
		switch ft.In(i) {
		case intType:
			for _, n := range causeInts {
				pools[i] = append(pools[i], reflect.ValueOf(n))
			}
		case strType:
			for _, s := range causeStrings {
				pools[i] = append(pools[i], reflect.ValueOf(s))
			}
		case errorType:
			for _, e := range causeErrs {
				pools[i] = append(pools[i], reflect.ValueOf(&e).Elem())
			}
		default:
			t.Fatalf("%q: no pool for parameter type %v", format, ft.In(i))
		}
	}
	in := make([]reflect.Value, len(pools))
	var walk func(k int)
	walk = func(k int) {
		if k == len(pools) {
			args := make([]any, len(in))
			for i, a := range in {
				args[i] = a.Interface()
			}
			check(args, v.Call(in)[0].String())
			return
		}
		for _, x := range pools[k] {
			in[k] = x
			walk(k + 1)
		}
	}
	walk(0)
}

// TestCauseBytesMatchFmt: every builder gives exactly fmt.Sprintf(old
// format, the same arguments), for every combination of awkward values.
func TestCauseBytesMatchFmt(t *testing.T) {
	cases := causeCases()
	calls := 0
	for _, c := range cases {
		verbs := strings.Count(c.format, "%")
		if n := reflect.TypeOf(c.build).NumIn(); n != verbs {
			t.Errorf("%q: the builder takes %d values, the format has %d verbs", c.format, n, verbs)
			continue
		}
		failures := 0
		eachCall(t, c.format, c.build, func(args []any, got string) {
			calls++
			if want := fmt.Sprintf(c.format, args...); got != want && failures < 3 {
				failures++
				t.Errorf("%q with %#v:\n got %q\nwant %q", c.format, args, got, want)
			}
		})
	}
	// A table that silently lost its rows, or pools that lost their values,
	// would pass by comparing nothing.
	if len(cases) < 58 || calls < 20_000 {
		t.Fatalf("only %d cases and %d calls were compared", len(cases), calls)
	}
}

// TestCauseBytesGolden pins a few causes as literal bytes, so the proof does
// not rest on fmt alone: if fmt's own output ever changed, this would say
// so.
func TestCauseBytesGolden(t *testing.T) {
	for _, c := range []struct{ got, want string }{
		{causePlanIndexes(-1, 0), "plan: shard indexes are not 0..-1 (index 0)"},
		{causePlanAssignedTwice("a\"b\n", 0, math.MaxInt64), `plan: "a\"b\n" is assigned to shards 0 and 9223372036854775807`},
		{causePlanNamesInvalidly(math.MinInt64, ""), `plan: shard -9223372036854775808 names package "" invalidly or twice`},
		{causeUnknownToken(3, "\xff"), `shard 3: unknown void token "\xff"`},
		{causeBinding(2, whatShardRefused("pkg/a", "no-key", "é")), `binding shard 2: B5 the shard refused pkg/a (no-key), the merge says "é"`},
		{causeBinding(0, whatShardCount(1, -2, 3)), "binding shard 0: B2 shard_count 1/-2, the plan has 3"},
		{causeUnknownWrites(0, msgWhyCompleteFalse, "pkg/c"), "M1 shard 0: writes_complete is false: pkg/c"},
		{causeUncoveredTracked(0, 1), "M2b shard 0: 1 changed tracked paths are covered by no tracked_writes"},
		{causeKeys("", errors.New("")), "keys: : "},
		{causeOrderDependent("pkg/c"), "M3 order-dependent: pkg/c read another action's output or listing"},
	} {
		if c.got != c.want {
			t.Errorf("got  %q\nwant %q", c.got, c.want)
		}
	}
}

// TestManifestReasonBytes pins the reasons emit adds (tokens.go) to the
// literals merge.go used before they moved, and checks that each is still
// an intra-action kind (the "manifest-" prefix), so moving them changed
// neither the histogram nor the M-3 allow-list.
func TestManifestReasonBytes(t *testing.T) {
	for _, c := range []struct{ got, want string }{
		{reasonManifestInvalid, "manifest-invalid:"},
		{reasonManifestTooLarge, "manifest-too-large"},
		{reasonManifestNoRecord, "manifest-invalid:no record in the assigned shard"},
		{reasonManifestNoOwnEntry, "manifest-invalid:no pkg entry for the action itself"},
		{reasonManifestWeakKey, "manifest-invalid:weak key"},
		{reasonManifestStrongKey, "manifest-invalid:strong key: "},
	} {
		if c.got != c.want {
			t.Errorf("got %q, want %q", c.got, c.want)
		}
		kind := recfmt.ReasonKind(c.got)
		if !intraActionKind(kind) {
			t.Errorf("%q: kind %q is not intra-action", c.got, kind)
		}
	}
}

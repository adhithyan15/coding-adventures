package recfmt

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"math"
	"strings"
	"testing"
)

// TestMessagesMatchTheFmtOutput: every builder and constant writes byte for
// byte what the fmt call it replaced wrote.  The expected values come from
// those very calls, copied from the code before the change (fmt is fine in
// tests: the ratchet counts only non-test files).
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	n := 0
	check := func(got, want string) {
		t.Helper()
		n++
		if got != want {
			t.Errorf("got  %q\nwant %q", got, want)
		}
	}
	texts := []string{
		"", "plain", "a/b/c", `quo"te`, `back\slash`, "two\nlines", "tab\there", "\x00\x01\x1f\x7f",
		"ünïcødé", "日本語", "\xff\xfe", "\u2028\u2029", "\ufeff", "\U0001f600", "\ufffd", "50%d %w %v %q %!",
		strings.Repeat("x", 61) + "...", "record \"x\": y",
	}
	ints := []int{0, 1, -1, 8, 4095, 1 << 16, math.MaxInt32, math.MinInt32, math.MaxInt, math.MinInt}
	int64s := []int64{0, 1, -1, 64 << 20, 1 << 30, MaxClockTicks, MaxClockTicks + 1, math.MaxInt64, math.MinInt64}
	causes := []error{
		errors.New(""), errors.New(`cause "with" quotes`), errors.New("two\nlines \xff"),
		fmt.Errorf("deep: %w", fs.ErrNotExist), io.ErrUnexpectedEOF,
	}

	// The constants, each against the fmt call it replaced.
	for _, c := range []struct{ got, want string }{
		{errors.New(msgNotUTF8).Error(), fmt.Errorf("not valid UTF-8").Error()},
		{errors.New(msgWhitespace).Error(), fmt.Errorf("leading or trailing whitespace").Error()},
		{errors.New(msgNestingTooDeep).Error(), fmt.Errorf("nesting is deeper than 8").Error()},
		{errors.New(msgExpectedObject).Error(), fmt.Errorf("expected an object").Error()},
		{errors.New(msgListNull).Error(), fmt.Errorf("a list may not be null").Error()},
		{errors.New(msgListHoldsNull).Error(), fmt.Errorf("a list holds null").Error()},
		{errors.New(msgShardFileOverCap).Error(), fmt.Errorf("a shard file is over its size cap").Error()},
		{errors.New(msgNoStream).Error(), fmt.Errorf("records: no stream").Error()},
		{errors.New(msgRetainedCap).Error(), fmt.Errorf("the shard holds more than the retained-text cap").Error()},
		{errors.New(msgNoHeader).Error(), fmt.Errorf("records: no header line").Error()},
		{errors.New(msgLanguageAll).Error(), fmt.Errorf("binding: language \"all\" is spelled by leaving the field out").Error()},
		{errors.New(msgImageEmpty).Error(), fmt.Errorf("host facts: image_id is empty").Error()},
		{errors.New(msgTooManyArgs).Error(), fmt.Errorf("host facts: too many executor args or environment entries").Error()},
		{errors.New(msgEmptyExecArg).Error(), fmt.Errorf("host facts: an executor arg is empty").Error()},
		{errors.New(msgPathCarried).Error(), fmt.Errorf("host facts: PATH is constructed from tools, never carried").Error()},
		{errors.New(msgHeaderBindingID).Error(), fmt.Errorf("shard header: binding_id is not a SHA-256 in lowercase hex").Error()},
		{errors.New(msgRecordBindingID).Error(), fmt.Errorf("record: binding_id is not a SHA-256 in lowercase hex").Error()},
		{errPathTooDeep(MaxDepth).Error(), fmt.Errorf("path is more than %d segments deep", MaxDepth).Error()},
	} {
		check(c.got, c.want)
	}

	for _, s := range texts {
		// digest.go has no string values; decode.go's string ones.
		check(errNullField(s).Error(), fmt.Errorf("%s: null is not a value (leave an optional key out)", s).Error())
		check(errRequiredKey(s).Error(), fmt.Errorf("required key %q is missing", s).Error())

		// recfmt.go.
		check(errLanguageName(s).Error(), fmt.Errorf("binding: language %q is not a lowercase language name", s).Error())
		check(errCompleteMissing(s).Error(), fmt.Errorf("record %q: writes_complete is missing (derive it with CompleteOf)", s).Error())
		for _, a := range []bool{false, true} {
			for _, b := range []bool{false, true} {
				check(errCompleteDisagrees(s, a, b).Error(),
					fmt.Errorf("record %q: writes_complete %v disagrees with the classifier's %v (derive it with CompleteOf)", s, a, b).Error())
			}
		}
		check(errNotUTF8(s).Error(), fmt.Errorf("%s is not valid UTF-8", s).Error())
		check(errNonPrintable(s).Error(), fmt.Errorf("%s holds a non-printable character", s).Error())
		check(errNotSortedUnique(s, s+"z").Error(), fmt.Errorf("%s is not sorted and free of duplicates at %q", s, s+"z").Error())
		check(errPathBadByte(s).Error(), fmt.Errorf("path %q holds a NUL or an invalid byte", s).Error())
		check(errEmptyElement(s).Error(), fmt.Errorf("%s holds an empty element", s).Error())
		check(errSchema(msgBinding, s).Error(), fmt.Errorf("binding: schema %q", s).Error())
		check(errBindingRepository(s).Error(), fmt.Errorf("binding: repository %q is not owner/name", s).Error())
		check(errBindingRun(s).Error(), fmt.Errorf("binding: run %q is not a run id", s).Error())
		check(errBindingRevision(s).Error(), fmt.Errorf("binding: revision %q is not a commit id", s).Error())
		check(errBindingNotDigest(s).Error(), fmt.Errorf("binding: %s is not a SHA-256 in lowercase hex", s).Error())
		check(errSchema(msgHostFacts, s).Error(), fmt.Errorf("host facts: schema %q", s).Error())
		check(errHostFactsEmpty(s).Error(), fmt.Errorf("host facts: %s is empty", s).Error())
		check(errHostFactsNotClean(s, s+"/v").Error(), fmt.Errorf("host facts: %s %q is not a clean absolute path", s, s+"/v").Error())
		check(errEnvEntry(s).Error(), fmt.Errorf("host facts: environment entry %q is not NAME=value", s).Error())
		check(errEnvRepeated(s).Error(), fmt.Errorf("host facts: environment name %q is repeated", s).Error())
		check(errSchema(msgInventory, s).Error(), fmt.Errorf("inventory: schema %q", s).Error())
		check(errSchema(msgShardHeader, s).Error(), fmt.Errorf("shard header: schema %q", s).Error())
		check(errRecordPackage(s, s+"p").Error(), fmt.Errorf("record %q: its raw record is for package %q", s, s+"p").Error())
		check(errRecordStatus(s, s+"s").Error(), fmt.Errorf("record %q: status %q is not a lowercase word", s, s+"s").Error())
		check(errRecordSays(s, msgStepsSHANotHex).Error(), fmt.Errorf("record %q: steps_sha256 is not a SHA-256 in lowercase hex", s).Error())
		check(errRecordSays(s, msgBuiltNeedsSteps).Error(), fmt.Errorf("record %q: a built action must carry steps_sha256", s).Error())
		check(errRecordSays(s, msgWeakNotHex).Error(), fmt.Errorf("record %q: weak is not a SHA-256 in lowercase hex", s).Error())
		check(errRecordSays(s, msgWeakXorRefusal).Error(), fmt.Errorf("record %q: exactly one of weak and refusal must be set", s).Error())
		check(errRecordSays(s, msgRanNoStep).Error(), fmt.Errorf("record %q: ran no step but carries a classified raw record", s).Error())

		// The four former Sprintf calls: list labels, never hashed.
		for _, l := range []string{"writes", "tracked_writes", "absent_observations", "untracked_observations", "traversed", s} {
			check(recordList(s, l), fmt.Sprintf("record %q %s", s, l))
		}
		check(recordList(s, msgListEntries), fmt.Sprintf("record %q entries", s))
		check(recordList(s, msgListBinds), fmt.Sprintf("record %q binds", s))
		check(recordList(s, msgListReasons), fmt.Sprintf("record %q reasons", s))

		// The %w wraps (decode.go) and the %v causes (recfmt.go).
		for _, c := range causes {
			check(wrap(s, c).Error(), fmt.Errorf("%s: %w", s, c).Error())
			check(withCause(s, c).Error(), fmt.Errorf("%s: %v", s, c).Error())
			check(withCause(recordQ(s), c).Error(), fmt.Errorf("record %q: %v", s, c).Error())
			check(withCause(recordQ(s)+msgEntrySuffix, c).Error(), fmt.Errorf("record %q entry: %v", s, c).Error())
		}

		for _, v := range ints {
			check(errTooLong(s, v, v^1).Error(), fmt.Errorf("%s is %d bytes, limit %d", s, v, v^1).Error())
			check(errTooManyEntries(s, v, MaxList).Error(), fmt.Errorf("%s has %d entries, limit %d", s, v, MaxList).Error())
			check(errReasonKinds(s, v).Error(), fmt.Errorf("record %q: more than %d distinct reason kinds", s, v).Error())
			check(errReasonsOfKind(s, v, s+":k").Error(), fmt.Errorf("record %q: more than %d reasons of kind %q", s, v, s+":k").Error())
			for _, w := range ints {
				check(errRecordSteps(s, v, w, v-w).Error(), fmt.Errorf("record %q: steps_run %d of %d with %d summaries", s, v, w, v-w).Error())
			}
		}
	}

	for _, c := range causes {
		check(wrap(msgBinding, c).Error(), fmt.Errorf("binding: %w", c).Error())
		check(wrap(msgHostFacts, c).Error(), fmt.Errorf("host facts: %w", c).Error())
		check(wrap(msgInventory, c).Error(), fmt.Errorf("inventory: %w", c).Error())
		check(wrap(msgShardHeader, c).Error(), fmt.Errorf("shard header: %w", c).Error())
		check(wrap(msgRecord, c).Error(), fmt.Errorf("record: %w", c).Error())
		check(wrap(msgRecords, c).Error(), fmt.Errorf("records: %w", c).Error())
		check(withCause(msgHostFacts, c).Error(), fmt.Errorf("host facts: %v", c).Error())
		check(withCause(msgRecordAct, c).Error(), fmt.Errorf("record action: %v", c).Error())
		for _, v := range ints {
			check(wrapLine(v, c).Error(), fmt.Errorf("line %d: %w", v, c).Error())
		}
	}

	for _, v := range ints {
		check(errShardTwice(v).Error(), fmt.Errorf("partition: shard %d appears twice", v).Error())
		check(errListLonger(v).Error(), fmt.Errorf("a list has more than %d elements", v).Error())
		check(errTooLong(msgAString, v, 1<<16).Error(), fmt.Errorf("a string is %d bytes, limit %d", v, 1<<16).Error())
		check(errLineEmpty(v).Error(), fmt.Errorf("line %d is empty", v).Error())
		check(errTooLong(msgLanguage, v, MaxLanguageBytes).Error(), fmt.Errorf("binding: language is %d bytes, limit %d", v, MaxLanguageBytes).Error())
		check(errTooLong(msgPath, v, MaxPath).Error(), fmt.Errorf("path is %d bytes, limit %d", v, MaxPath).Error())
		check(errPathTooDeep(v).Error(), fmt.Errorf("path is more than %d segments deep", v).Error())
		check(errBindingInt(msgFieldAttempt, v).Error(), fmt.Errorf("binding: attempt %d", v).Error())
		check(errBindingInt(msgFieldShardCount, v).Error(), fmt.Errorf("binding: shard_count %d", v).Error())
		check(errBindingInt(msgFieldRecorder, v).Error(), fmt.Errorf("binding: recorder %d", v).Error())
		for _, w := range ints {
			check(errBindingShardIndex(v, w).Error(), fmt.Errorf("binding: shard_index %d of %d", v, w).Error())
			check(errHeaderShard(v, w).Error(), fmt.Errorf("shard header: shard %d of %d", v, w).Error())
			check(errHeaderNegative(v, w).Error(), fmt.Errorf("shard header: a negative count (%d, %d)", v, w).Error())
		}
		for _, w := range int64s {
			check(errLineOver(v, w).Error(), fmt.Errorf("line %d is over %d bytes", v, w).Error())
		}
	}
	for _, v := range int64s {
		check(errRecordsFileOver(v).Error(), fmt.Errorf("records file is over %d bytes", v).Error())
		check(errBindingInt64(msgFieldJobStart, v).Error(), fmt.Errorf("binding: job_start %d", v).Error())
		check(errBindingInt64(msgFieldPrepared, v).Error(), fmt.Errorf("binding: prepared_ticks %d", v).Error())
	}
	t.Logf("%d byte checks", n)
}

// TestWrappedUnwrapsLikeFmt: each %w builder unwraps to exactly the error
// fmt's %w named, so errors.Unwrap, errors.Is and errors.As agree with the
// fmt error; each %v builder, like fmt's, unwraps to nothing.
func TestWrappedUnwrapsLikeFmt(t *testing.T) {
	var syntax *json.SyntaxError
	if err := json.Unmarshal([]byte("{"), new(any)); !errors.As(err, &syntax) {
		t.Fatalf("no *json.SyntaxError to wrap: %v", err)
	}
	inner := fmt.Errorf("deep: %w", fs.ErrNotExist)
	for _, cause := range []error{inner, syntax, io.ErrUnexpectedEOF} {
		for _, c := range []struct {
			got, old error
		}{
			{wrap("name", cause), fmt.Errorf("%s: %w", "name", cause)},
			{wrap(msgBinding, cause), fmt.Errorf("binding: %w", cause)},
			{wrap(msgRecords, cause), fmt.Errorf("records: %w", cause)},
			{wrapLine(3, cause), fmt.Errorf("line %d: %w", 3, cause)},
			// Nested, as requireKeys builds it for a deep key.
			{wrap(msgRecord, wrap("record", wrap("writes", cause))),
				fmt.Errorf("record: %w", fmt.Errorf("%s: %w", "record", fmt.Errorf("%s: %w", "writes", cause)))},
			{withCause("what", cause), fmt.Errorf("%s: %v", "what", cause)},
			{withCause(msgHostFacts, cause), fmt.Errorf("host facts: %v", cause)},
			{withCause(recordQ("a"), cause), fmt.Errorf("record %q: %v", "a", cause)},
		} {
			if c.got.Error() != c.old.Error() {
				t.Errorf("text %q, fmt's %q", c.got, c.old)
			}
			gu, ou := errors.Unwrap(c.got), errors.Unwrap(c.old)
			if (gu == nil) != (ou == nil) || gu != nil && gu.Error() != ou.Error() {
				t.Errorf("%q unwraps to %v, fmt's to %v", c.got, gu, ou)
			}
			if _, many := c.old.(interface{ Unwrap() []error }); many {
				t.Errorf("%q: fmt built a multi-%%w error, which this package never mirrors", c.old)
			}
			for _, target := range []error{fs.ErrNotExist, io.ErrUnexpectedEOF, cause, inner} {
				if errors.Is(c.got, target) != errors.Is(c.old, target) {
					t.Errorf("%q: errors.Is(%v) = %v, fmt's %v", c.got, target, errors.Is(c.got, target), errors.Is(c.old, target))
				}
			}
			var g, o *json.SyntaxError
			if errors.As(c.got, &g) != errors.As(c.old, &o) || g != o {
				t.Errorf("%q: errors.As(*json.SyntaxError) differs from fmt's", c.got)
			}
		}
	}
	// A wrap unwraps to the very error it was given, not a copy.
	if errors.Unwrap(wrap("x", inner)) != inner {
		t.Error("wrap does not unwrap to its cause")
	}
	// withCause is %v: nothing to unwrap, so the cause is unreachable.
	if errors.Unwrap(withCause("x", inner)) != nil || errors.Is(withCause("x", inner), fs.ErrNotExist) {
		t.Error("withCause must not unwrap, as fmt's percent-v did not")
	}
}

// TestDecodersStillWrap: the real decoders' errors still reach the cause a
// caller could test for, end to end.
func TestDecodersStillWrap(t *testing.T) {
	_, err := DecodeShard(0, ShardFiles{Binding: []byte("{")}, DefaultLimits)
	if err == nil || !strings.HasPrefix(err.Error(), "binding: ") {
		t.Fatalf("DecodeShard: %v", err)
	}
	if errors.Unwrap(err) == nil {
		t.Fatalf("binding error %q does not unwrap", err)
	}
	stop := errors.New("stop")
	err = ReadLines(strings.NewReader("a\nb\n"), DefaultLimits, func(line []byte) error {
		if string(line) == "b" {
			return stop
		}
		return nil
	})
	if !errors.Is(err, stop) || err.Error() != "line 2: stop" {
		t.Fatalf("ReadLines: %v", err)
	}
}

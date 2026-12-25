package ledger

import (
	"errors"
	"fmt"
	"io/fs"
	"math"
	"testing"
	"time"
)

// TestMessagesMatchTheFmtOutput: every builder writes byte for byte what
// the fmt call it replaced wrote.  The expected values come from those very
// calls (fmt is fine in tests: the ratchet counts only non-test files).
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	check := func(got, want string) {
		t.Helper()
		if got != want {
			t.Errorf("got  %q\nwant %q", got, want)
		}
	}
	texts := []string{"", "plain", `quo"te`, `back\slash`, "two\nlines", "\x00\x7f", "ünï", "\xff\xfe", "\u2028", "50%d %w", "pkg:x"}
	ints := []int{0, 1, -1, 4095, math.MaxInt, math.MinInt}
	int64s := []int64{0, 1, -1, 16 << 20, math.MaxInt64, math.MinInt64}
	uint64s := []uint64{0, 1, 9_999_999_999, 10_000_000_000, math.MaxUint64}
	times := []time.Time{{}, time.Date(2026, 12, 22, 2, 3, 4, 5, time.UTC), time.Date(1999, 1, 2, 3, 4, 5, 0, time.FixedZone("x", -7*3600-1800))}
	skews := []time.Duration{0, MaxRecordSkew, MaxClockSkew, 90 * time.Second, -time.Millisecond}
	cause := errors.New(`cause "with" quotes`)

	for _, s := range texts {
		check(errEntryNoPrefix(s).Error(), fmt.Errorf("entry %q has no prefix", s).Error())
		check(wrapEntry(s, cause).Error(), fmt.Errorf("entry %q: %w", s, cause).Error())
		check(errPrefixNotAllowed(s, s+"y").Error(), fmt.Errorf("entry %q: prefix %q is not allowed (want pkg:, path: or list:)", s, s+"y").Error())
		check(errDuplicateEntry(s).Error(), fmt.Errorf("duplicate entry %q", s).Error())
		check(errNotSortedAt(s).Error(), fmt.Errorf("entries are not sorted at %q", s).Error())
		check(errKind(s, KindManifest).Error(), fmt.Errorf("kind is %q, want %q", s, KindManifest).Error())
		check(errOverCapCause(errors.New(s)).Error(), fmt.Errorf("%w: %v", errOverCap, errors.New(s)).Error())
		check(errNotLowerHex(s).Error(), fmt.Errorf("%s must be lowercase hex", s).Error())
		check(errManifestSegmentNotRegular(s).Error(), fmt.Errorf("ledger: manifest segment %s is not a regular file", s).Error())
		check(errTextEmpty(s).Error(), fmt.Errorf("%s is empty", s).Error())
		check(errTextNotUTF8(s).Error(), fmt.Errorf("%s is not valid UTF-8", s).Error())
		check(errUnknownKind(s).Error(), fmt.Errorf("unknown kind %q", s).Error())
		check(errNotPlainDir(s).Error(), fmt.Errorf("ledger: %s is not a plain directory", s).Error())
		check(errSegmentNotRegular(s).Error(), fmt.Errorf("ledger: segment %s is not a regular file", s).Error())
		check(errFileNotRegular(s).Error(), fmt.Errorf("ledger: %s is not a regular file", s).Error())
		check(wrapFile(s, cause).Error(), fmt.Errorf("ledger: %s: %w", s, cause).Error())
		for _, r := range []rune{0, 1, 0x1f, 0x7f, 0x9f, 0xad, 0x200b, 0x2028, 0xfeff, 0xfffd, 0x1d173, 0xe0001, 0x10ffff} {
			check(errTextControl(s, r).Error(), fmt.Errorf("%s contains control or format character U+%04X", s, r).Error())
		}
		for _, at := range times {
			check(errSnapshotRecordFuture(s, s+"k", at).Error(), fmt.Errorf("snapshot: %s: record for %s is dated %s, after now", s, s+"k", at.Format(time.RFC3339)).Error())
		}
	}

	for _, n := range ints {
		for _, m := range ints {
			check(dropLineTooLong(n, m), fmt.Sprintf("line is %d bytes, limit %d", n, m))
			check(errTextTooLong("name", n, m).Error(), fmt.Errorf("%s is %d bytes, limit %d", "name", n, m).Error())
		}
		check(errTargetTooLong(n).Error(), fmt.Errorf("target is %d bytes, limit %d", n, MaxTargetBytes).Error())
		check(errTooManyEntries(n).Error(), fmt.Errorf("%w: %d entries, limit %d", ErrManifestTooLarge, n, MaxManifestEntries).Error())
		check(errEntryTooLong(n).Error(), fmt.Errorf("%w: entry of %d bytes, limit %d", ErrManifestTooLarge, n, MaxManifestNameBytes).Error())
		check(errManifestLineTooLong(n).Error(), fmt.Errorf("%w: line is %d bytes, limit %d", ErrManifestTooLarge, n, MaxManifestLineBytes).Error())
		check(errHexLength("key", n).Error(), fmt.Errorf("%s is %d characters, want 64", "key", n).Error())
		check(errManifestMissingNewline("seg", n).Error(), fmt.Errorf("ledger: manifest segment %s line %d: missing final newline", "seg", n).Error())
		check(wrapManifestLine("seg", n, cause).Error(), fmt.Errorf("ledger: manifest segment %s line %d: %w", "seg", n, cause).Error())
		check(wrapManifest(n, cause).Error(), fmt.Errorf("manifest %d: %w", n, cause).Error())
		check(errManifestsExceed(n).Error(), fmt.Errorf("ledger: %d manifests exceed the %d byte segment limit", n, MaxManifestSegmentBytes).Error())
		check(errDeltaDrop(n, `a "reason"`).Error(), fmt.Errorf("delta: line %d: %s", n, `a "reason"`).Error())
		check(errRecordLineTooLong(n).Error(), fmt.Errorf("line is %d bytes, limit %d", n, MaxLineBytes-1).Error())
		check(errKeyLength(n).Error(), fmt.Errorf("key is %d characters, want 64", n).Error())
		check(errLineMissingNewline(n).Error(), fmt.Errorf("line %d: missing final newline", n).Error())
		check(errMoreRecords(n).Error(), fmt.Errorf("more than %d records", n).Error())
		check(wrapLine(n, cause).Error(), fmt.Errorf("line %d: %w", n, cause).Error())
		check(errRecordsExceed(n).Error(), fmt.Errorf("%d records exceed the segment limit %d", n, MaxRecordsPerSegment).Error())
		check(wrapRecord(n, cause).Error(), fmt.Errorf("record %d: %w", n, cause).Error())
		check(errMoreRecordsIn(n, "/a dir").Error(), fmt.Errorf("ledger: more than %d records in %s", n, "/a dir").Error())
		for _, at := range times {
			check(errManifestLineFuture("seg", n, at).Error(), fmt.Errorf("ledger: manifest segment %s line %d is dated %s, after now", "seg", n, at.Format(time.RFC3339)).Error())
			check(errDeltaFuture(n, at).Error(), fmt.Errorf("delta: line %d is dated %s, after now", n, at.Format(time.RFC3339)).Error())
			for _, sk := range skews {
				check(errManifestFuture(n, at, sk).Error(), fmt.Errorf("ledger: manifest %d is dated %s, more than %s after now", n, at.Format(time.RFC3339), sk).Error())
				check(errRecordFuture(n, at, sk).Error(), fmt.Errorf("ledger: record %d is dated %s, more than %s after now", n, at.Format(time.RFC3339), sk).Error())
			}
		}
		for _, v := range int64s {
			check(errManifestLineExceeds(n, v).Error(), fmt.Errorf("ledger: a manifest line of %d bytes exceeds the segment limit %d", n, v).Error())
		}
	}

	for _, v := range int64s {
		for _, w := range int64s {
			check(dropSegmentTooLarge(v, w), fmt.Sprintf("segment is %d bytes, limit %d", v, w))
		}
		check(errStoreExceeds(v).Error(), fmt.Errorf("ledger: manifest store exceeds %d bytes", v).Error())
		check(errDeltaLargerThan(v).Error(), fmt.Errorf("delta: larger than %d bytes", v).Error())
		check(errSegmentLarger(v).Error(), fmt.Errorf("segment larger than %d bytes", v).Error())
		check(errOverBudget("f", v).Error(), fmt.Errorf("ledger: %s exceeds the %d byte read budget", "f", v).Error())
	}
	for _, v := range uint64s {
		for _, w := range uint64s {
			check(errOlderThanMark(v, w).Error(), fmt.Errorf("ledger: snapshot is older than the high-water mark: newest sequence %d, mark %d", v, w).Error())
		}
		check(segmentNameText(v, "0123456789abcdef"), fmt.Sprintf("%0*d-%s%s", seqDigits, v, "0123456789abcdef", segSuffix))
	}

	check(wrap(msgTarget, cause).Error(), fmt.Errorf("target: %w", cause).Error())
	check(wrap(msgBadJSON, cause).Error(), fmt.Errorf("bad JSON: %w", cause).Error())
	check(wrap(msgBadAt, cause).Error(), fmt.Errorf("bad at: %w", cause).Error())
	check(wrap(msgSnapshot, cause).Error(), fmt.Errorf("snapshot: %w", cause).Error())
	check(wrap(msgDelta, cause).Error(), fmt.Errorf("delta: %w", cause).Error())
	check(errSegmentExceeds().Error(), fmt.Errorf("segment exceeds %d bytes", MaxSegmentBytes).Error())
	check(errTooManySegments().Error(), fmt.Errorf("ledger: more than %d segments", MaxSegments).Error())
}

// TestWrappedUnwrapsLikeFmt: each builder unwraps to exactly what the fmt
// call's single %w named, and nothing else.
func TestWrappedUnwrapsLikeFmt(t *testing.T) {
	inner := fmt.Errorf("deep: %w", fs.ErrNotExist)
	for _, c := range []struct {
		got, old error
	}{
		{wrapEntry("e", inner), fmt.Errorf("entry %q: %w", "e", inner)},
		{wrapRecord(1, inner), fmt.Errorf("record %d: %w", 1, inner)},
		{wrapFile("f", inner), fmt.Errorf("ledger: %s: %w", "f", inner)},
		{errTooManyEntries(1), fmt.Errorf("%w: %d entries, limit %d", ErrManifestTooLarge, 1, MaxManifestEntries)},
		{errOverCapCause(inner), fmt.Errorf("%w: %v", errOverCap, inner)},
	} {
		if errors.Unwrap(c.got) != errors.Unwrap(c.old) {
			t.Errorf("%q unwraps to %v, fmt's to %v", c.got, errors.Unwrap(c.got), errors.Unwrap(c.old))
		}
		for _, target := range []error{fs.ErrNotExist, ErrManifestTooLarge, errOverCap} {
			if errors.Is(c.got, target) != errors.Is(c.old, target) {
				t.Errorf("%q: errors.Is(%v) differs from fmt's", c.got, target)
			}
		}
	}
}

// TestZeroPad: pads to the width and never shortens.
func TestZeroPad(t *testing.T) {
	for _, c := range []struct {
		in   string
		w    int
		want string
	}{{"", 3, "000"}, {"7", 4, "0007"}, {"1234", 4, "1234"}, {"12345", 4, "12345"}, {"9", 0, "9"}} {
		if got := zeroPad(c.in, c.w); got != c.want {
			t.Errorf("zeroPad(%q, %d) = %q, want %q", c.in, c.w, got, c.want)
		}
	}
}

package ledger

// messages.go -- every sentence the ledger package writes, in one place.
//
// KILN18 §3.5.1 keeps kiln off the fmt package (issue #21842): its verbs
// read values through reflection, which is more authority than a message
// needs.  The words live here as constants, and builders join them to the
// values with strconv and +.  Each builder takes exactly the types its call
// site passes, so the compiler checks that a number is written the way its
// old verb wrote it:
//
//	verb       value            replacement
//	----       -----            -----------
//	%d         int              strconv.Itoa                  (itoa)
//	%d         int64            strconv.FormatInt(v, 10)      (i64s)
//	%d         uint64           strconv.FormatUint(v, 10)     (u64s)
//	%0*d       uint64, width w  u64s, left-padded with '0' to w (zeroPad)
//	%04X       rune             upper-case hex, padded to 4   (zeroPad)
//	%q         string           strconv.Quote                 (quote)
//	%s         string           the string
//	%s         time.Duration    d.String()
//	%v         error            err.Error()
//	%w         error            wrapped (below)
//
// TestMessagesMatchTheFmtOutput keeps every old fmt call and checks it
// against its builder, byte for byte.  Keeping the sentences here is also
// where a translation would start.

import (
	"errors"
	"strconv"
	"strings"
	"time"
)

// wrapped is what fmt.Errorf builds for a format with one %w: the whole
// text, fixed when the error is made, and the one error it unwraps to.
// It serves both shapes this package uses: "<prefix>: <cause>" and
// "<sentinel>: <detail>".  Every caller has checked that err is not nil.
type wrapped struct {
	msg string
	err error
}

func (e *wrapped) Error() string { return e.msg }
func (e *wrapped) Unwrap() error { return e.err }

// wrap is fmt.Errorf(prefix + ": %w", err).
func wrap(prefix string, err error) error {
	return &wrapped{msg: prefix + msgSep + err.Error(), err: err}
}

// detail is fmt.Errorf("%w: " + text, sentinel).
func detail(sentinel error, text string) error {
	return &wrapped{msg: sentinel.Error() + msgSep + text, err: sentinel}
}

func itoa(v int) string          { return strconv.Itoa(v) }
func i64s(v int64) string        { return strconv.FormatInt(v, 10) }
func u64s(v uint64) string       { return strconv.FormatUint(v, 10) }
func quote(s string) string      { return strconv.Quote(s) }
func rfc3339(t time.Time) string { return t.Format(time.RFC3339) }

// zeroPad left-pads digits with '0' to width, as fmt's 0 flag does for a
// non-negative number.  It never shortens: a longer number is written whole.
func zeroPad(digits string, width int) string {
	if len(digits) >= width {
		return digits
	}
	return strings.Repeat("0", width-len(digits)) + digits
}

// The words.
const (
	msgSep    = ": "
	msgLedger = "ledger: "

	// manifest.go
	msgEntry          = "entry "
	msgHasNoPrefix    = " has no prefix"
	msgPrefix         = ": prefix "
	msgPrefixNotAllow = " is not allowed (want pkg:, path: or list:)"
	msgTarget         = "target"
	msgTargetIs       = "target is "
	msgBytesLimit     = " bytes, limit "
	msgDuplicateEntry = "duplicate entry "
	msgNotSortedAt    = "entries are not sorted at "
	msgEntriesLimit   = " entries, limit "
	msgEntryOf        = "entry of "
	msgLineIs         = "line is "
	msgBadJSON        = "bad JSON"
	msgKindIs         = "kind is "
	msgWant           = ", want "
	msgBadAt          = "bad at"
	msgIs             = " is "
	msgCharsWant64    = " characters, want 64"
	msgLowerHex       = " must be lowercase hex"

	// manifest_store.go
	msgManifestSegment  = msgLedger + "manifest segment "
	msgNotRegular       = " is not a regular file"
	msgLine             = " line "
	msgMissingNewline   = ": missing final newline"
	msgIsDated          = " is dated "
	msgAfterNow         = ", after now"
	msgStoreExceeds     = msgLedger + "manifest store exceeds "
	msgBytes            = " bytes"
	msgSegmentIs        = "segment is "
	msgManifestLineOf   = msgLedger + "a manifest line of "
	msgExceedsSegLimit  = " bytes exceeds the segment limit "
	msgLedgerManifest   = msgLedger + "manifest "
	msgMoreThan         = ", more than "
	msgAfterNowPlain    = " after now"
	msgManifest         = "manifest "
	msgManifestsExceed  = " manifests exceed the "
	msgByteSegmentLimit = " byte segment limit"
	msgSnapshot         = "snapshot"
	msgDelta            = "delta"
	msgDeltaLargerThan  = "delta: larger than "
	msgDeltaLine        = "delta: line "

	// merge.go
	msgSnapshotPrefix = "snapshot: "
	msgRecordFor      = ": record for "
	msgOlderThanMark  = msgLedger + "snapshot is older than the high-water mark: newest sequence "
	msgMark           = ", mark "

	// record.go
	msgIsEmpty        = " is empty"
	msgNotUTF8        = " is not valid UTF-8"
	msgControlChar    = " contains control or format character U+"
	msgUnknownKind    = "unknown kind "
	msgKeyIs          = "key is "
	msgSegmentLarger  = "segment larger than "
	msgLinePrefix     = "line "
	msgMoreThanPrefix = "more than "
	msgRecords        = " records"
	msgRecordsExceed  = " records exceed the segment limit "
	msgRecord         = "record "
	msgSegmentExceeds = "segment exceeds "

	// store.go
	msgSegNameSep       = "-"
	msgNotPlainDir      = " is not a plain directory"
	msgSegment          = msgLedger + "segment "
	msgMoreThanSegments = msgLedger + "more than "
	msgSegments         = " segments"
	msgExceedsBudget    = " byte read budget"
	msgExceedsThe       = " exceeds the "
	msgRecordsIn        = " records in "
	msgLedgerRecord     = msgLedger + "record "
)

// --- manifest.go -----------------------------------------------------------

func errEntryNoPrefix(e string) error { return errors.New(msgEntry + quote(e) + msgHasNoPrefix) }

func wrapEntry(e string, err error) error { return wrap(msgEntry+quote(e), err) }

func errPrefixNotAllowed(e, prefix string) error {
	return errors.New(msgEntry + quote(e) + msgPrefix + quote(prefix) + msgPrefixNotAllow)
}

func errTargetTooLong(n int) error {
	return errors.New(msgTargetIs + itoa(n) + msgBytesLimit + itoa(MaxTargetBytes))
}

func errDuplicateEntry(e string) error { return errors.New(msgDuplicateEntry + quote(e)) }

func errNotSortedAt(e string) error { return errors.New(msgNotSortedAt + quote(e)) }

func errTooManyEntries(n int) error {
	return detail(ErrManifestTooLarge, itoa(n)+msgEntriesLimit+itoa(MaxManifestEntries))
}

func errEntryTooLong(n int) error {
	return detail(ErrManifestTooLarge, msgEntryOf+itoa(n)+msgBytesLimit+itoa(MaxManifestNameBytes))
}

func errManifestLineTooLong(n int) error {
	return detail(ErrManifestTooLarge, msgLineIs+itoa(n)+msgBytesLimit+itoa(MaxManifestLineBytes))
}

func errKind(got, want string) error {
	return errors.New(msgKindIs + quote(got) + msgWant + quote(want))
}

// errOverCapCause is fmt.Errorf("%w: %v", errOverCap, err): it unwraps to
// errOverCap only, and carries err's text.
func errOverCapCause(err error) error { return detail(errOverCap, err.Error()) }

func errHexLength(name string, n int) error {
	return errors.New(name + msgIs + itoa(n) + msgCharsWant64)
}

func errNotLowerHex(name string) error { return errors.New(name + msgLowerHex) }

// --- manifest_store.go -----------------------------------------------------

func errManifestSegmentNotRegular(name string) error {
	return errors.New(msgManifestSegment + name + msgNotRegular)
}

func errManifestMissingNewline(name string, n int) error {
	return errors.New(msgManifestSegment + name + msgLine + itoa(n) + msgMissingNewline)
}

func dropLineTooLong(n, limit int) string { return msgLineIs + itoa(n) + msgBytesLimit + itoa(limit) }

func wrapManifestLine(name string, n int, err error) error {
	return wrap(msgManifestSegment+name+msgLine+itoa(n), err)
}

func errManifestLineFuture(name string, n int, at time.Time) error {
	return errors.New(msgManifestSegment + name + msgLine + itoa(n) + msgIsDated + rfc3339(at) + msgAfterNow)
}

func errStoreExceeds(limit int64) error { return errors.New(msgStoreExceeds + i64s(limit) + msgBytes) }

func dropSegmentTooLarge(size, limit int64) string {
	return msgSegmentIs + i64s(size) + msgBytesLimit + i64s(limit)
}

func errManifestLineExceeds(n int, limit int64) error {
	return errors.New(msgManifestLineOf + itoa(n) + msgExceedsSegLimit + i64s(limit))
}

func errManifestFuture(i int, at time.Time, skew time.Duration) error {
	return errors.New(msgLedgerManifest + itoa(i) + msgIsDated + rfc3339(at) + msgMoreThan + skew.String() + msgAfterNowPlain)
}

func wrapManifest(i int, err error) error { return wrap(msgManifest+itoa(i), err) }

func errManifestsExceed(n int) error {
	return errors.New(msgLedger + itoa(n) + msgManifestsExceed + itoa(MaxManifestSegmentBytes) + msgByteSegmentLimit)
}

func errDeltaLargerThan(limit int64) error {
	return errors.New(msgDeltaLargerThan + i64s(limit) + msgBytes)
}

func errDeltaDrop(line int, reason string) error {
	return errors.New(msgDeltaLine + itoa(line) + msgSep + reason)
}

func errDeltaFuture(line int, at time.Time) error {
	return errors.New(msgDeltaLine + itoa(line) + msgIsDated + rfc3339(at) + msgAfterNow)
}

// --- merge.go --------------------------------------------------------------

func errSnapshotRecordFuture(name, key string, at time.Time) error {
	return errors.New(msgSnapshotPrefix + name + msgRecordFor + key + msgIsDated + rfc3339(at) + msgAfterNow)
}

func errOlderThanMark(newest, mark uint64) error {
	return errors.New(msgOlderThanMark + u64s(newest) + msgMark + u64s(mark))
}

// --- record.go -------------------------------------------------------------

func errTextEmpty(name string) error { return errors.New(name + msgIsEmpty) }

func errTextTooLong(name string, n, limit int) error {
	return errors.New(name + msgIs + itoa(n) + msgBytesLimit + itoa(limit))
}

func errTextNotUTF8(name string) error { return errors.New(name + msgNotUTF8) }

// errTextControl writes U+%04X of r: upper-case hex, at least four digits.
// r comes from ranging over a valid UTF-8 string, so it is never negative.
func errTextControl(name string, r rune) error {
	return errors.New(name + msgControlChar + zeroPad(strings.ToUpper(strconv.FormatInt(int64(r), 16)), 4))
}

func errUnknownKind(kind string) error { return errors.New(msgUnknownKind + quote(kind)) }

func errRecordLineTooLong(n int) error {
	return errors.New(msgLineIs + itoa(n) + msgBytesLimit + itoa(MaxLineBytes-1))
}

func errKeyLength(n int) error { return errors.New(msgKeyIs + itoa(n) + msgCharsWant64) }

func errSegmentLarger(limit int64) error {
	return errors.New(msgSegmentLarger + i64s(limit) + msgBytes)
}

func errLineMissingNewline(n int) error {
	return errors.New(msgLinePrefix + itoa(n) + msgMissingNewline)
}

func errMoreRecords(limit int) error { return errors.New(msgMoreThanPrefix + itoa(limit) + msgRecords) }

func wrapLine(n int, err error) error { return wrap(msgLinePrefix+itoa(n), err) }

func errRecordsExceed(n int) error {
	return errors.New(itoa(n) + msgRecordsExceed + itoa(MaxRecordsPerSegment))
}

func wrapRecord(i int, err error) error { return wrap(msgRecord+itoa(i), err) }

func errSegmentExceeds() error {
	return errors.New(msgSegmentExceeds + itoa(MaxSegmentBytes) + msgBytes)
}

// --- store.go --------------------------------------------------------------

// segmentNameText is %0*d-%s%s of (seqDigits, seq, rnd, segSuffix).
func segmentNameText(seq uint64, rnd string) string {
	return zeroPad(u64s(seq), seqDigits) + msgSegNameSep + rnd + segSuffix
}

func errNotPlainDir(base string) error { return errors.New(msgLedger + base + msgNotPlainDir) }

func errSegmentNotRegular(name string) error { return errors.New(msgSegment + name + msgNotRegular) }

func errTooManySegments() error {
	return errors.New(msgMoreThanSegments + itoa(MaxSegments) + msgSegments)
}

func errFileNotRegular(name string) error { return errors.New(msgLedger + name + msgNotRegular) }

func errOverBudget(name string, budget int64) error {
	return errors.New(msgLedger + name + msgExceedsThe + i64s(budget) + msgExceedsBudget)
}

func wrapFile(name string, err error) error { return wrap(msgLedger+name, err) }

func errMoreRecordsIn(limit int, dir string) error {
	return errors.New(msgMoreThanSegments + itoa(limit) + msgRecordsIn + dir)
}

func errRecordFuture(i int, at time.Time, skew time.Duration) error {
	return errors.New(msgLedgerRecord + itoa(i) + msgIsDated + rfc3339(at) + msgMoreThan + skew.String() + msgAfterNowPlain)
}

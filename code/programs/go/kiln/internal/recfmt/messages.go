package recfmt

// messages.go -- every sentence the recfmt package writes, in one place.
//
// KILN18 §3.5.1 keeps kiln off the fmt package (issue #21842): its verbs
// read values through reflection, which is more authority than a message
// needs.  The words live here as constants, and small builders join them
// to the values with strconv and +.  Each builder takes exactly the types
// its call site passed to fmt, so the compiler checks that a number is
// written the way its old verb wrote it:
//
//	verb       value            replacement
//	----       -----            -----------
//	%d         int              strconv.Itoa                (itoa)
//	%d         int64            strconv.FormatInt(v, 10)    (i64s)
//	%q         string           strconv.Quote               (quote)
//	%s         string           the string
//	%v         bool             strconv.FormatBool          (boolText)
//	%v         error            err.Error()                 (withCause)
//	%w         error            wrapped (below)             (wrap)
//
// Two of those deserve a word.
//
//   - %q of a string is strconv.Quote exactly: fmt's %q calls it when
//     neither the # nor the + flag is set, and recfmt never set either.
//     Every quoted value here has been through short() first, but the
//     builders do not rely on that: they quote whatever they are given.
//   - %v of an error is NOT %w.  fmt.Errorf("%s: %v", what, err) returns a
//     plain error holding err's text, and errors.Unwrap of it is nil.
//     withCause keeps that: it returns errors.New, so nothing that used to
//     be unreachable through errors.Is becomes reachable now.
//
// None of these strings feed a digest, a hash or an encoded record: they
// are error texts only.  The four former fmt.Sprintf calls build the
// "what" label a list check puts at the front of its error (recordList),
// and digest.go's one fmt call was an error, not part of what it hashes.
// The texts are still compared byte for byte, because the merge's output
// carries them and is itself compared byte for byte (see Binding.Validate).
//
// TestMessagesMatchTheFmtOutput keeps every old fmt call and checks it
// against its builder.  Keeping the sentences here is also where a
// translation would start.

import (
	"errors"
	"strconv"
)

// wrapped is what fmt.Errorf builds for a format with exactly one %w: the
// whole text, fixed when the error is made, and the one error it unwraps
// to, so errors.Is and errors.As still reach the cause.  recfmt only ever
// wraps in the shape "<prefix>: <cause>", and every caller has checked that
// the cause is not nil.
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

// withCause is fmt.Errorf(prefix + ": %v", err): the same text as wrap, but
// a plain error that does not unwrap (see the note on %v at the top).
func withCause(prefix string, err error) error {
	return errors.New(prefix + msgSep + err.Error())
}

func itoa(v int) string        { return strconv.Itoa(v) }
func i64s(v int64) string      { return strconv.FormatInt(v, 10) }
func quote(s string) string    { return strconv.Quote(s) }
func boolText(v bool) string   { return strconv.FormatBool(v) }
func recordQ(a string) string  { return msgRecordSp + quote(a) }
func bindingP(s string) string { return msgBinding + msgSep + s }

// The words.
const (
	msgSep   = ": "
	msgSpace = " "

	// The prefixes the decoders wrap with, and that the validators start
	// their own sentences with.
	msgBinding     = "binding"
	msgHostFacts   = "host facts"
	msgInventory   = "inventory"
	msgShardHeader = "shard header"
	msgRecord      = "record"
	msgRecords     = "records"
	msgRecordSp    = "record "
	msgRecordAct   = "record action"

	// Shared pieces.
	msgIs          = " is "
	msgBytesLimit  = " bytes, limit "
	msgHas         = " has "
	msgEntriesLim  = " entries, limit "
	msgOf          = " of "
	msgNotDigest   = " is not a SHA-256 in lowercase hex"
	msgSchema      = ": schema "
	msgBindingID   = "binding_id"
	msgIsEmpty     = " is empty"
	msgNotUTF8Tail = " is not valid UTF-8"

	// digest.go
	msgPartitionShard = "partition: shard "
	msgAppearsTwice   = " appears twice"

	// decode.go: decodeStrict, prescan and requireKeys.
	msgNotUTF8        = "not valid UTF-8"
	msgWhitespace     = "leading or trailing whitespace"
	msgListMoreThan   = "a list has more than "
	msgElements       = " elements"
	msgNestingTooDeep = "nesting is deeper than 8"
	msgAString        = "a string"
	msgExpectedObject = "expected an object"
	msgNullNotValue   = ": null is not a value (leave an optional key out)"
	msgRequiredKey    = "required key "
	msgIsMissing      = " is missing"
	msgListNull       = "a list may not be null"
	msgListHoldsNull  = "a list holds null"

	// decode.go: ReadLines and DecodeShard.
	msgRecordsFileOver  = "records file is over "
	msgBytes            = " bytes"
	msgLine             = "line "
	msgIsOver           = " is over "
	msgShardFileOverCap = "a shard file is over its size cap"
	msgNoStream         = msgRecords + msgSep + "no stream"
	msgRetainedCap      = "the shard holds more than the retained-text cap"
	msgNoHeader         = msgRecords + msgSep + "no header line"

	// recfmt.go: CheckLanguage.
	msgLanguageAll     = msgBinding + msgSep + `language "all" is spelled by leaving the field out`
	msgLanguage        = msgBinding + msgSep + "language"
	msgLanguageSp      = msgLanguage + msgSpace
	msgNotLanguageName = " is not a lowercase language name"

	// recfmt.go: CheckComplete.
	msgCompleteMissing  = ": writes_complete is missing (derive it with CompleteOf)"
	msgCompleteIs       = ": writes_complete "
	msgDisagrees        = " disagrees with the classifier's "
	msgDeriveCompleteOf = " (derive it with CompleteOf)"

	// recfmt.go: printable, sortedUnique, pathList, checkPath, textList.
	msgNonPrintable = " holds a non-printable character"
	msgNotSortedAt  = " is not sorted and free of duplicates at "
	msgPath         = "path"
	msgPathMoreThan = "path is more than "
	msgSegmentsDeep = " segments deep"
	msgPathSp       = "path "
	msgNULOrInvalid = " holds a NUL or an invalid byte"
	msgEmptyElement = " holds an empty element"

	// recfmt.go: Binding.Validate.  The field names are the JSON keys.
	msgFieldAttempt    = "attempt"
	msgFieldShardCount = "shard_count"
	msgFieldShardIndex = "shard_index"
	msgFieldRecorder   = "recorder"
	msgFieldJobStart   = "job_start"
	msgFieldPrepared   = "prepared_ticks"
	msgRepository      = "repository "
	msgNotOwnerName    = " is not owner/name"
	msgRun             = "run "
	msgNotRunID        = " is not a run id"
	msgRevision        = "revision "
	msgNotCommitID     = " is not a commit id"

	// recfmt.go: HostFacts.Validate.
	msgImageEmpty   = msgHostFacts + msgSep + "image_id is empty"
	msgNotCleanAbs  = " is not a clean absolute path"
	msgTooManyArgs  = msgHostFacts + msgSep + "too many executor args or environment entries"
	msgEmptyExecArg = msgHostFacts + msgSep + "an executor arg is empty"
	msgEnvEntry     = msgHostFacts + msgSep + "environment entry "
	msgNotNameValue = " is not NAME=value"
	msgPathCarried  = msgHostFacts + msgSep + "PATH is constructed from tools, never carried"
	msgEnvName      = msgHostFacts + msgSep + "environment name "
	msgIsRepeated   = " is repeated"

	// recfmt.go: ShardHeader.Validate.
	msgHeaderBindingID = msgShardHeader + msgSep + msgBindingID + msgNotDigest
	msgHeaderShard     = msgShardHeader + msgSep + "shard "
	msgNegativeCount   = msgShardHeader + msgSep + "a negative count ("
	msgCommaSpace      = ", "
	msgCloseParen      = ")"

	// recfmt.go: ShardRecord.Validate.
	msgRecordBindingID  = msgRecord + msgSep + msgBindingID + msgNotDigest
	msgRawRecordFor     = ": its raw record is for package "
	msgStatus           = ": status "
	msgNotLowercaseWord = " is not a lowercase word"
	msgStepsRun         = ": steps_run "
	msgWith             = " with "
	msgSummaries        = " summaries"
	msgStepsSHANotHex   = "steps_sha256" + msgNotDigest
	msgBuiltNeedsSteps  = "a built action must carry steps_sha256"
	msgWeakNotHex       = "weak" + msgNotDigest
	msgWeakXorRefusal   = "exactly one of weak and refusal must be set"
	msgRanNoStep        = "ran no step but carries a classified raw record"
	msgEntrySuffix      = " entry"
	msgListEntries      = "entries"
	msgListBinds        = "binds"
	msgListReasons      = "reasons"
	msgMoreThan         = ": more than "
	msgDistinctKinds    = " distinct reason kinds"
	msgReasonsOfKind    = " reasons of kind "
)

// --- shared shapes ---------------------------------------------------------

// errTooLong is "<what> is %d bytes, limit %d": printable, checkPath,
// CheckLanguage and prescan all say it, each about their own subject.
func errTooLong(what string, n, limit int) error {
	return errors.New(what + msgIs + itoa(n) + msgBytesLimit + itoa(limit))
}

// errSchema is "<file>: schema %q", the first check of every Validate.
func errSchema(file, schema string) error { return errors.New(file + msgSchema + quote(schema)) }

// errRecordSays is "record %q: <text>" for a sentence with no other value.
func errRecordSays(action, text string) error {
	return errors.New(recordQ(action) + msgSep + text)
}

// recordList is the former fmt.Sprintf("record %q %s", action, list): the
// label a list check puts at the front of its error ("record "a/b"
// writes is not sorted ...").  It only ever names an error; it is never
// hashed or written to a record.
func recordList(action, list string) string { return recordQ(action) + msgSpace + list }

// --- digest.go -------------------------------------------------------------

func errShardTwice(index int) error {
	return errors.New(msgPartitionShard + itoa(index) + msgAppearsTwice)
}

// --- decode.go -------------------------------------------------------------

func errListLonger(limit int) error { return errors.New(msgListMoreThan + itoa(limit) + msgElements) }

func errNullField(name string) error { return errors.New(name + msgNullNotValue) }

func errRequiredKey(name string) error {
	return errors.New(msgRequiredKey + quote(name) + msgIsMissing)
}

func errRecordsFileOver(limit int64) error {
	return errors.New(msgRecordsFileOver + i64s(limit) + msgBytes)
}

func errLineOver(n int, limit int64) error {
	return errors.New(msgLine + itoa(n) + msgIsOver + i64s(limit) + msgBytes)
}

func errLineEmpty(n int) error { return errors.New(msgLine + itoa(n) + msgIsEmpty) }

func wrapLine(n int, err error) error { return wrap(msgLine+itoa(n), err) }

// --- recfmt.go: CheckLanguage and CheckComplete ----------------------------

func errLanguageName(l string) error {
	return errors.New(msgLanguageSp + quote(l) + msgNotLanguageName)
}

func errCompleteMissing(action string) error { return errors.New(recordQ(action) + msgCompleteMissing) }

// errCompleteDisagrees writes the two flags as %v wrote a bool: "true" or
// "false".
func errCompleteDisagrees(action string, got, classifier bool) error {
	return errors.New(recordQ(action) + msgCompleteIs + boolText(got) + msgDisagrees + boolText(classifier) + msgDeriveCompleteOf)
}

// --- recfmt.go: the list and text checks -----------------------------------

func errNotUTF8(what string) error { return errors.New(what + msgNotUTF8Tail) }

func errNonPrintable(what string) error { return errors.New(what + msgNonPrintable) }

func errNotSortedUnique(what, at string) error {
	return errors.New(what + msgNotSortedAt + quote(at))
}

func errTooManyEntries(what string, n, limit int) error {
	return errors.New(what + msgHas + itoa(n) + msgEntriesLim + itoa(limit))
}

func errPathTooDeep(limit int) error {
	return errors.New(msgPathMoreThan + itoa(limit) + msgSegmentsDeep)
}

func errPathBadByte(p string) error { return errors.New(msgPathSp + quote(p) + msgNULOrInvalid) }

func errEmptyElement(what string) error { return errors.New(what + msgEmptyElement) }

// --- recfmt.go: Binding.Validate -------------------------------------------

func errBindingRepository(r string) error {
	return errors.New(bindingP(msgRepository + quote(r) + msgNotOwnerName))
}

func errBindingRun(r string) error { return errors.New(bindingP(msgRun + quote(r) + msgNotRunID)) }

func errBindingRevision(r string) error {
	return errors.New(bindingP(msgRevision + quote(r) + msgNotCommitID))
}

// errBindingInt is "binding: <field> %d" of an int field; errBindingInt64
// of an int64 one (job_start, prepared_ticks).
func errBindingInt(field string, v int) error {
	return errors.New(bindingP(field + msgSpace + itoa(v)))
}

func errBindingInt64(field string, v int64) error {
	return errors.New(bindingP(field + msgSpace + i64s(v)))
}

func errBindingShardIndex(index, count int) error {
	return errors.New(bindingP(msgFieldShardIndex + msgSpace + itoa(index) + msgOf + itoa(count)))
}

func errBindingNotDigest(field string) error { return errors.New(bindingP(field + msgNotDigest)) }

// --- recfmt.go: HostFacts.Validate -----------------------------------------

func errHostFactsEmpty(field string) error {
	return errors.New(msgHostFacts + msgSep + field + msgIsEmpty)
}

func errHostFactsNotClean(field, v string) error {
	return errors.New(msgHostFacts + msgSep + field + msgSpace + quote(v) + msgNotCleanAbs)
}

func errEnvEntry(e string) error { return errors.New(msgEnvEntry + quote(e) + msgNotNameValue) }

func errEnvRepeated(name string) error { return errors.New(msgEnvName + quote(name) + msgIsRepeated) }

// --- recfmt.go: ShardHeader.Validate ---------------------------------------

func errHeaderShard(index, count int) error {
	return errors.New(msgHeaderShard + itoa(index) + msgOf + itoa(count))
}

func errHeaderNegative(post, tracked int) error {
	return errors.New(msgNegativeCount + itoa(post) + msgCommaSpace + itoa(tracked) + msgCloseParen)
}

// --- recfmt.go: ShardRecord.Validate ---------------------------------------

func errRecordPackage(action, pkg string) error {
	return errors.New(recordQ(action) + msgRawRecordFor + quote(pkg))
}

func errRecordStatus(action, status string) error {
	return errors.New(recordQ(action) + msgStatus + quote(status) + msgNotLowercaseWord)
}

func errRecordSteps(action string, run, total, summaries int) error {
	return errors.New(recordQ(action) + msgStepsRun + itoa(run) + msgOf + itoa(total) + msgWith + itoa(summaries) + msgSummaries)
}

func errReasonKinds(action string, limit int) error {
	return errors.New(recordQ(action) + msgMoreThan + itoa(limit) + msgDistinctKinds)
}

func errReasonsOfKind(action string, limit int, kind string) error {
	return errors.New(recordQ(action) + msgMoreThan + itoa(limit) + msgReasonsOfKind + quote(kind))
}

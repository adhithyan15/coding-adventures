package key

// messages.go — every word the vector reader and checker write
// ============================================================
//
// The key package used fmt for the errors of the vector-file reader and for
// the failure lines Verify returns.  Every word of them is a constant here
// instead, joined with the values by strconv, hex and + (KILN18 §3.5.1,
// issue #21842): one place to read every message, to check it, and one day
// to translate it, with no format verbs that could be misused.
//
// The bytes are exactly those fmt produced before.  TestMessagesMatchTheFmtOutput
// (messages_test.go) builds each message both ways, the old fmt call beside
// the builder, over empty, quoted, multi-line and extreme values.  The
// failure lines are read by people and by tests that look for a piece of
// their text, so a rewording is a change to update there on purpose.
//
// How each value goes in, and the fmt verb it replaces:
//
//	%s  a string              pasted as it is
//	%d  an int / int64 / u64  strconv.Itoa / FormatInt / FormatUint
//	%q  a string or an error  strconv.Quote (of err.Error() for an error)
//	%v  an error              err.Error()
//	%x  bytes                 hex.EncodeToString
//	%w  an error              prefixedError: the same text, and Unwrap

import (
	"encoding/hex"
	"errors"
	"strconv"
)

// The separators between a message's parts.
const (
	msgSep   = ": "
	msgComma = ", "
)

// Errors of the vector-file reader (readVectorFile).
const (
	// <name>: not a regular file
	msgNotRegular = ": not a regular file"

	// input larger than <n> bytes
	msgInputTooLargePrefix = "input larger than "
	msgInputTooLargeSuffix = " bytes"
)

// Errors of ActionJSON.ToAction and ParseVectors.  The hex field names
// prefix the decoder's own error, which stays reachable through Unwrap.
const (
	msgTargetBoth   = "set target or target_hex, not both"
	msgTargetHex    = "target_hex"
	msgRecipeHex    = "recipe_hex"
	msgKeyHex       = "key_hex"
	msgIdentityHex  = "identity_hex"
	msgDigestHex    = "digest_hex"
	msgParseVectors = "parse vectors"
	msgTrailingData = "parse vectors: trailing data after vector document"

	// vector file schema_version <n>, want <n>
	msgSchemaPrefix = "vector file schema_version "
	msgSchemaWant   = ", want "
)

// Errors of DigestVector.Compute and hex32.
const (
	// <kind> does not take <what>
	msgDoesNotTake = " does not take "

	msgExecRange = "exec must be 0 or 1"

	// unknown digest kind <q>
	msgUnknownKind = "unknown digest kind "

	// <what> must be exactly 32 bytes, got <n>
	msgNot32 = " must be exactly 32 bytes, got "
)

// The failure lines of Verify and verifyTraced: "<kind> <name>: <what>".
const (
	msgNeedValidInvalid = "vector file must contain valid and invalid vectors"
	msgNeedTraced       = "vector file must contain digests, strong_consumed and refused_entries vectors"

	msgKindValid   = "valid "
	msgKindInvalid = "invalid "
	msgKindDigest  = "digest "
	msgKindStrong  = "strong_consumed "
	msgKindRefused = "refused_entries "

	msgUnexpected = "unexpected error: "

	// <kind> <name>: preimage mismatch\n  got  <s>\n  want <s>
	// digest <name>: mismatch\n  got  <x>\n  want <s>
	msgPreimageMismatch = "preimage mismatch"
	msgMismatch         = "mismatch"
	msgGotLine          = "\n  got  "
	msgWantLine         = "\n  want "

	// valid <name>: key mismatch: got <s> want <s>
	msgKeyMismatch = "key mismatch: got "
	msgWantSpace   = " want "

	msgEmptyError = `empty "error" field`
	msgAccepted   = "accepted but must be refused"

	// <kind> <name>: error <q> does not contain <q>
	msgErrorQuoted    = "error "
	msgDoesNotContain = " does not contain "

	// strong_consumed <name>: <n> entries, want <n>
	msgEntriesWant = " entries, want "

	// strong_consumed <name>: entry <n> is (<s>, <s>, <x>), want (<s>, <s>, <s>)
	msgEntry     = "entry "
	msgIsOpen    = " is ("
	msgWantOpen  = "), want ("
	msgCloseLine = ")"
)

// prefixedError is fmt.Errorf(prefix + ": %w", err): the same text, and err
// stays reachable through Unwrap (errors.Is, errors.As).  err is never nil
// here: every caller wraps an error it has just received.
type prefixedError struct {
	prefix string
	err    error
}

func (e *prefixedError) Error() string { return e.prefix + msgSep + e.err.Error() }
func (e *prefixedError) Unwrap() error { return e.err }

func wrap(prefix string, err error) error { return &prefixedError{prefix: prefix, err: err} }

func errNotRegular(name string) error { return errors.New(name + msgNotRegular) }

func errInputTooLarge(limit int64) error {
	return errors.New(msgInputTooLargePrefix + strconv.FormatInt(limit, 10) + msgInputTooLargeSuffix)
}

func errSchemaVersion(got, want uint64) error {
	return errors.New(msgSchemaPrefix + strconv.FormatUint(got, 10) + msgSchemaWant + strconv.FormatUint(want, 10))
}

func errDoesNotTake(kind, what string) error { return errors.New(kind + msgDoesNotTake + what) }

func errUnknownKind(kind string) error { return errors.New(msgUnknownKind + strconv.Quote(kind)) }

func errNot32(what string, n int) error { return errors.New(what + msgNot32 + strconv.Itoa(n)) }

// line is one failure line: "<kind><name>: <rest>".
func line(kind, name, rest string) string { return kind + name + msgSep + rest }

func lineErr(kind, name string, err error) string { return line(kind, name, err.Error()) }

func lineUnexpected(kind, name string, err error) string {
	return line(kind, name, msgUnexpected+err.Error())
}

func lineMismatch(kind, name, what, got, want string) string {
	return line(kind, name, what+msgGotLine+got+msgWantLine+want)
}

func lineKeyMismatch(name, got, want string) string {
	return line(msgKindValid, name, msgKeyMismatch+got+msgWantSpace+want)
}

func lineErrorLacks(kind, name string, err error, want string) string {
	return line(kind, name, msgErrorQuoted+strconv.Quote(err.Error())+msgDoesNotContain+strconv.Quote(want))
}

func lineEntryCount(name string, got, want int) string {
	return line(msgKindStrong, name, strconv.Itoa(got)+msgEntriesWant+strconv.Itoa(want))
}

func lineEntry(name string, i int, got Consumed, wantTarget, wantPhase, wantKeyHex string) string {
	return line(msgKindStrong, name, msgEntry+strconv.Itoa(i)+msgIsOpen+
		got.Target+msgComma+got.Phase+msgComma+hex.EncodeToString(got.Key)+
		msgWantOpen+wantTarget+msgComma+wantPhase+msgComma+wantKeyHex+msgCloseLine)
}

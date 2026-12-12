// Package harness implements the TF01 Level 0 bootstrap test harness for the
// Go lane: the closed 15-ID failure vocabulary, the pure verdict core
// (DeepEqual, ErrorIs), the deterministic Suite/Ctx/RunMain TAP v14 runner,
// Level 1 assertion helpers, and the pure 85-case test-bootstrap-v1
// self-corpus evaluator.
//
// Like prng and tfv, this library package performs no file, clock, network, or
// environment access.
package harness

import (
	"fmt"
	"slices"
	"strconv"

	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/tfv"
)

// ---------------------------------------------------------------------------
// Closed 15-ID Failure Vocabulary (TF01 §5.3)
// ---------------------------------------------------------------------------

// Registered failure identifiers across L0, PBT (VER05), and fuzz (VER06).
// Every failure emitted at the TAP serialization boundary must belong to
// RegisteredFailureIDs; any other failure ID triggers an immediate protocol
// bail-out ("Bail out! invalid failure id") without leaking the offending ID
// or callback message.
const (
	// L0 failure IDs (TF01 §3, §4, §5.3)
	FailureNotDeepEqual    = "not-deep-equal"
	FailureNoError         = "no-error"
	FailureWrongError      = "wrong-error"
	FailurePanic           = "panic"
	FailureCorpusMismatch  = "corpus-mismatch"
	FailureCorpusMalformed = "corpus-malformed"

	// PBT failure IDs (VER05 §5.1)
	FailurePropertyCounterexample = "property-counterexample"
	FailurePropertyExhausted      = "property-exhausted"
	FailurePropertyTimeout        = "property-timeout"
	FailurePropertyPanic          = "property-panic"

	// Fuzz failure IDs (VER06 §6)
	FailureFuzzCrash   = "fuzz-crash"
	FailureFuzzTimeout = "fuzz-timeout"
	FailureFuzzOOM     = "fuzz-oom"
	FailureFuzzLeak    = "fuzz-leak"
	FailureFuzzPanic   = "fuzz-panic"
)

// L0FailureIDs is the closed 6-ID subset introduced at TF01 Level 0.
var L0FailureIDs = [6]string{
	FailureNotDeepEqual,
	FailureNoError,
	FailureWrongError,
	FailurePanic,
	FailureCorpusMismatch,
	FailureCorpusMalformed,
}

// RegisteredFailureIDs is the complete closed 15-ID protocol vocabulary.
var RegisteredFailureIDs = [15]string{
	FailureNotDeepEqual,
	FailureNoError,
	FailureWrongError,
	FailurePanic,
	FailureCorpusMismatch,
	FailureCorpusMalformed,
	FailurePropertyCounterexample,
	FailurePropertyExhausted,
	FailurePropertyTimeout,
	FailurePropertyPanic,
	FailureFuzzCrash,
	FailureFuzzTimeout,
	FailureFuzzOOM,
	FailureFuzzLeak,
	FailureFuzzPanic,
}

// IsL0FailureID reports whether candidate belongs to L0FailureIDs.
func IsL0FailureID(candidate string) bool {
	return slices.Contains(L0FailureIDs[:], candidate)
}

// IsRegisteredFailureID reports whether candidate belongs to the closed 15-ID
// TF01 failure vocabulary.
func IsRegisteredFailureID(candidate string) bool {
	return slices.Contains(RegisteredFailureIDs[:], candidate)
}

// ---------------------------------------------------------------------------
// Verdict Core (TF01 §3)
// ---------------------------------------------------------------------------

// Verdict is the outcome of a test or assertion check.  Its zero value has
// Passed == false and FailureID == "", so an uninitialised Verdict fails
// closed at the TAP serialization boundary rather than silently passing.
type Verdict struct {
	Passed    bool
	FailureID string
	Message   string
}

// Pass constructs a passing Verdict.
func Pass() Verdict { return Verdict{Passed: true} }

// Fail constructs a failing Verdict with a failure ID and human detail message.
// Note that the TAP runner still validates failureID against
// RegisteredFailureIDs at the serialization boundary.
func Fail(failureID, message string) Verdict {
	return Verdict{Passed: false, FailureID: failureID, Message: message}
}

// ErrorPtr returns a pointer to s for callers passing raised error IDs to
// ErrorIs.
func ErrorPtr(id string) *string { return &id }

// DeepEqual compares actual and expected under TF01 section 3.1 deep equality.
// It returns Pass() when equal, or Fail(FailureNotDeepEqual, "expected ..., got ...")
// rendered in canonical TFV notation.
func DeepEqual(actual, expected tfv.Value) Verdict {
	if tfv.ValuesEqual(actual, expected) {
		return Pass()
	}
	return Fail(
		FailureNotDeepEqual,
		fmt.Sprintf("expected %s, got %s", tfv.EncodeValue(expected), tfv.EncodeValue(actual)),
	)
}

// ErrorIs checks whether a raised semantic error ID matches expectedID (TF01
// section 3.2):
//
//	raised == nil          -> Fail("no-error")
//	*raised != expectedID  -> Fail("wrong-error")
//	*raised == expectedID  -> Pass()
func ErrorIs(raised *string, expectedID string) Verdict {
	if raised == nil {
		return Fail(FailureNoError, fmt.Sprintf("expected error %s, none raised", strconv.Quote(expectedID)))
	}
	if *raised != expectedID {
		return Fail(FailureWrongError, fmt.Sprintf("expected error %s, got %s", strconv.Quote(expectedID), strconv.Quote(*raised)))
	}
	return Pass()
}

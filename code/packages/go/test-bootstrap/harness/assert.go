package harness

import (
	"bytes"
	"errors"
	"fmt"
	"math"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/tfv"
)

// ---------------------------------------------------------------------------
// Level 1 Assertion Helpers (TF00 / TF01)
//
// All helpers return Verdict using failure IDs from the closed vocabulary so
// they compose cleanly inside Suite callbacks and pass the TAP serialization
// boundary.
// ---------------------------------------------------------------------------

// AssertTrue returns Pass() when cond is true, otherwise Fail(FailureNotDeepEqual, msg).
func AssertTrue(cond bool, msg string) Verdict {
	if cond {
		return Pass()
	}
	if msg == "" {
		msg = "expected condition to be true"
	}
	return Fail(FailureNotDeepEqual, msg)
}

// AssertFalse returns Pass() when cond is false, otherwise Fail(FailureNotDeepEqual, msg).
func AssertFalse(cond bool, msg string) Verdict {
	if !cond {
		return Pass()
	}
	if msg == "" {
		msg = "expected condition to be false"
	}
	return Fail(FailureNotDeepEqual, msg)
}

// AssertEqual checks TF01 deep equality between actual and expected.
func AssertEqual(actual, expected tfv.Value) Verdict {
	return DeepEqual(actual, expected)
}

// AssertNotEqual returns Pass() when actual and unexpected are not TF01 deep-equal.
func AssertNotEqual(actual, unexpected tfv.Value) Verdict {
	if !tfv.ValuesEqual(actual, unexpected) {
		return Pass()
	}
	return Fail(FailureNotDeepEqual, fmt.Sprintf("expected value not equal to %s", tfv.EncodeValue(unexpected)))
}

// AssertBytesEqual checks exact byte-slice equality.
func AssertBytesEqual(actual, expected []byte) Verdict {
	if bytes.Equal(actual, expected) {
		return Pass()
	}
	return DeepEqual(tfv.Bytes(actual), tfv.Bytes(expected))
}

// AssertContains checks that needle occurs in haystack.
func AssertContains(haystack, needle string) Verdict {
	if strings.Contains(haystack, needle) {
		return Pass()
	}
	return Fail(FailureNotDeepEqual, fmt.Sprintf("expected %q to contain %q", haystack, needle))
}

// AssertCloseTo checks |actual - expected| <= tolerance, rejecting NaNs and
// negative tolerances.
func AssertCloseTo(actual, expected, tolerance float64) Verdict {
	if tolerance < 0 || math.IsNaN(tolerance) || math.IsNaN(actual) || math.IsNaN(expected) {
		return Fail(FailureNotDeepEqual, fmt.Sprintf("expected %g close to %g (tolerance %g)", actual, expected, tolerance))
	}
	if actual == expected || math.Abs(actual-expected) <= tolerance {
		return Pass()
	}
	return Fail(FailureNotDeepEqual, fmt.Sprintf("expected %g close to %g (tolerance %g)", actual, expected, tolerance))
}

// AssertLen checks that len(items) == want.
func AssertLen[T any](items []T, want int) Verdict {
	if len(items) == want {
		return Pass()
	}
	return Fail(FailureNotDeepEqual, fmt.Sprintf("expected length %d, got %d", want, len(items)))
}

// AssertNilErr checks that err is nil.
func AssertNilErr(err error) Verdict {
	if err == nil {
		return Pass()
	}
	return Fail(FailureWrongError, fmt.Sprintf("expected nil error, got %q", err.Error()))
}

// AssertErr checks that err is non-nil.
func AssertErr(err error) Verdict {
	if err != nil {
		return Pass()
	}
	return Fail(FailureNoError, "expected non-nil error, got nil")
}

// AssertErrIs checks that err matches target via errors.Is.
func AssertErrIs(err, target error) Verdict {
	if err == nil {
		return Fail(FailureNoError, fmt.Sprintf("expected error %v, got nil", target))
	}
	if errors.Is(err, target) {
		return Pass()
	}
	return Fail(FailureWrongError, fmt.Sprintf("expected error %v, got %v", target, err))
}

// AssertPanics invokes fn and returns Pass() if fn panics, or Fail(FailureNoError, ...)
// if fn returns normally.  fn must not be nil.
func AssertPanics(fn func()) (verdict Verdict) {
	if fn == nil {
		return Fail(FailurePanic, "AssertPanics called with nil function")
	}
	completed := false
	defer func() {
		if r := recover(); r != nil || !completed {
			verdict = Pass()
		}
	}()
	fn()
	completed = true
	return Fail(FailureNoError, "expected panic, none occurred")
}

// AssertNoPanic invokes fn and returns Pass() if fn returns normally, or
// Fail(FailurePanic, ...) without leaking the panic payload if fn panics.
func AssertNoPanic(fn func()) (verdict Verdict) {
	if fn == nil {
		return Fail(FailurePanic, "AssertNoPanic called with nil function")
	}
	completed := false
	defer func() {
		if r := recover(); r != nil || !completed {
			verdict = Fail(FailurePanic, "unexpected panic")
		}
	}()
	fn()
	completed = true
	return Pass()
}

// Require adapts a Verdict onto Go's standard testing.TB for `go test` suites.
func Require(t testing.TB, v Verdict) {
	t.Helper()
	if !v.Passed {
		t.Fatalf("[%s] %s", v.FailureID, v.Message)
	}
}

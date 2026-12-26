package nativeaction

import (
	"errors"
	"fmt"
	"math"
	"testing"
)

// TestMessagesMatchTheFmtOutput: each constant, wrapped in errors.New,
// writes the bytes the fmt.Errorf call it replaced wrote.  The right-hand
// column is those calls, copied from the code before this change (fmt is
// fine in tests: the ratchet counts only non-test files).
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	for _, c := range []struct {
		msg string
		old error
	}{
		{msgEncodedLengthOverflow, fmt.Errorf("encoded length overflow")},
		{msgInvalidUTF8, fmt.Errorf("invalid UTF-8")},
		{msgNegativeInteger, fmt.Errorf("negative integer")},
		{msgUnjoinedSourceInput, fmt.Errorf("unjoined source input")},
		{msgSnapshotEligibility, fmt.Errorf("snapshot eligibility")},
		{msgSnapshotIdentity, fmt.Errorf("snapshot identity")},
		{msgPhaseStructure, fmt.Errorf("phase structure")},
		{msgBuildProducts, fmt.Errorf("build products")},
		{msgStepEligibility, fmt.Errorf("step eligibility")},
		{msgSourceInputMode, fmt.Errorf("source input mode")},
		{msgSourceInputJoin, fmt.Errorf("source input join")},
		{msgProductInput, fmt.Errorf("product input")},
		{msgRecipeSize, fmt.Errorf("recipe size")},
		{msgPreimageSizeOverflow, fmt.Errorf("preimage size overflow")},
		{msgPreimageSize, fmt.Errorf("preimage size")},
		{msgRecipeEncoding, fmt.Errorf("recipe encoding")},
		{msgInvalidPhase, fmt.Errorf("invalid phase")},
		{msgNilPrepared, fmt.Errorf("nil prepared")},
		{msgExpectedIdentityBounds, fmt.Errorf("expected identity bounds")},
		{msgExpectedRunnerMode, fmt.Errorf("expected runner mode")},
		{msgExpectedSourceCount, fmt.Errorf("expected source count")},
		{msgExpectedSourceBounds, fmt.Errorf("expected source bounds")},
		{msgExpectedSourceOrder, fmt.Errorf("expected source order")},
		{msgExpectedStepCount, fmt.Errorf("expected step count")},
		{msgExpectedStepBounds, fmt.Errorf("expected step bounds")},
		{msgExpectedProductCount, fmt.Errorf("expected product count")},
		{msgExpectedProductBounds, fmt.Errorf("expected product bounds")},
		{msgExpectedProductTotal, fmt.Errorf("expected product total")},
		{msgRequestIdentity, fmt.Errorf("request identity")},
		{msgSourceRows, fmt.Errorf("source rows")},
		{msgSourceMismatch, fmt.Errorf("source mismatch")},
		{msgSourceIdentity, fmt.Errorf("source identity")},
		{msgStepRows, fmt.Errorf("step rows")},
		{msgStepMismatch, fmt.Errorf("step mismatch")},
		{msgProductRows, fmt.Errorf("product rows")},
		{msgProductMismatch, fmt.Errorf("product mismatch")},
		{msgExpectedSharedSourceIdentity, fmt.Errorf("expected shared source identity")},
		{msgExpectedSourceUnionBounds, fmt.Errorf("expected source union bounds")},
		{msgReceiptEncoding, fmt.Errorf("receipt encoding")},
		{msgReceiptSize, fmt.Errorf("receipt size")},
	} {
		got := errors.New(c.msg)
		if got.Error() != c.old.Error() {
			t.Errorf("got %q, want %q", got.Error(), c.old.Error())
		}
		if errors.Unwrap(got) != nil || errors.Unwrap(c.old) != nil {
			t.Errorf("%q: neither form may carry a cause", c.msg)
		}
	}
}

// TestIntegerMatchesPercentD: writer.integer writes what %d wrote for every
// int64 it accepts, and still refuses a negative.
func TestIntegerMatchesPercentD(t *testing.T) {
	for _, n := range []int64{0, 1, 9, 10, 255, 1 << 32, math.MaxInt64} {
		w := &writer{b: []byte{}} // emit mode: b non-nil
		w.integer(n)
		if w.err != nil || string(w.b) != fmt.Sprintf("%d", n) || w.n != uint64(len(w.b)) {
			t.Errorf("integer(%d) wrote %q (err %v)", n, w.b, w.err)
		}
	}
	for _, n := range []int64{-1, math.MinInt64} {
		w := &writer{b: []byte{}} // emit mode: b non-nil
		w.integer(n)
		if w.err == nil || w.err.Error() != msgNegativeInteger || len(w.b) != 0 {
			t.Errorf("integer(%d): wrote %q, err %v", n, w.b, w.err)
		}
	}
}

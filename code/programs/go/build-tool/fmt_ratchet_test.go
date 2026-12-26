package main

import (
	"os"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/guard"
)

// # The fmt ratchet (KILN18 §3.5.1, issue #21842)
//
// The build tool's shipped Go code must not use fmt, for the same reasons
// as Kiln's: some hosts, such as a browser running WebAssembly, may not
// offer it, and where diagnostics go is the composer's choice, not the
// library's. The replacement is the pattern of code/packages/go/diagnostics
// (KILN20) and go/source-control (KILN19 §5): errors as values (a closed
// Problem enum and an *Error), diagnostics handed to an injected Recorder,
// machine tokens in tokens.go, and every sentence a person reads in a
// messages.go Messages catalog. internal/gitdiff has started that move.
//
// The build tool still uses fmt in most of its files, so the ban starts as
// a ratchet, the same one Kiln runs. The counting is done by
// guard.CountImportRefs, the counter that was Kiln's fmt_ratchet_test.go
// and now lives in code/packages/go/diagnostics/guard so the two programs
// share it. For each package directory it counts the references to fmt in
// non-test .go files (every fmt.Errorf, fmt.Sprintf, fmt.Stringer and so
// on, under whatever name the file imported fmt, plus one per blank
// import), and this test compares the counts with fmtBaseline
// (fmt_ratchet_baseline_test.go). The baseline can only go down:
//
//	directory not in the baseline, count > 0   fail: a new use
//	count above its baseline                   fail: a new use
//	count below its baseline                   fail: lower the baseline
//	count equal to its baseline                pass
//
// Failing on a *lower* count is deliberate. Without it, a change that
// removes three uses would leave three units of slack behind, and a later
// change could spend them without anyone noticing. Lowering the baseline in
// the same change locks the improvement in.
//
// The walk covers the whole module, testdata included: the go tool skips
// testdata, but a Go program kept there and run by a test would still be
// build-tool code, and an exemption would be a place to hide. Today the
// build tool's testdata holds no .go file at all, so there is no testdata
// landmark below; the first one added is counted. Only _test.go files are
// exempt, because tests never ship. Files are parsed without build tags,
// and any symlink, dot import of fmt, //go:linkname, or file that does not
// parse fails the walk (see guard/ratchet.go for why each one does).
//
// What this does NOT catch, honestly: it counts per directory, so moving a
// use between files of one directory passes; a wrapper exported by a file
// that already uses fmt is not counted where it is called, and a function
// value or type alias of an fmt name counts once however often it is used
// (KILN18 §3.4's analyzer closes these); and fmt still reaches the binary
// through the standard library and through in-repo dependencies such as
// starlark-interpreter.

// fmtWalkFloor is the fewest non-test files the walk may see. The build
// tool has 53; a walk that sees fewer than this is looking in the wrong
// place, and a ratchet that looks at nothing passes vacuously.
const fmtWalkFloor = 45

// fmtWalkLandmarks are non-test files the walk must reach: the root, the
// package that started the move off fmt, and the deepest-nested package
// with the most files.
var fmtWalkLandmarks = []string{
	"main.go",
	"internal/gitdiff/gitdiff.go",
	"internal/validator/validator.go",
}

// The counted import, and the name an import of it without a rename is
// known by.
const (
	fmtImportPath = "fmt"
	fmtPkgName    = "fmt"
)

// # Messages
//
// Every sentence this gate prints, in one place, so it can be reworded
// without touching the logic. Each is a printf format for t.Errorf or
// t.Fatalf; the verbs it takes are listed beside it.
const (
	// the walk's error, then its problem and fields (which name the path)
	msgFmtWalkFailed = "walking the module for fmt uses: %v (%s)"
	// files seen, floor
	msgFmtWalkTooFew = "the walk saw only %d non-test .go files (floor %d); it is not looking at the build tool"
	// the landmark file
	msgFmtLandmarkMissed = "the walk did not reach %s; it is not looking at all of the build tool " +
		"(if the file moved, update fmtWalkLandmarks)"
	// files seen, references, directories
	msgFmtSummary = "fmt ratchet: %d non-test files walked, %d references to fmt, in %d directories"
	// directory, count, baseline entry
	msgFmtNewUse = "%s: %d references to fmt in non-test files, baseline allows %d. Build-tool code must " +
		"not use fmt (KILN18 §3.5.1): return a Problem/*Error value, hand diagnostics to the " +
		"package's injected Recorder, and put sentences in its messages.go Messages catalog " +
		"(code/packages/go/diagnostics, KILN20)"
	// directory
	msgFmtRemoveEntry = "%s: no non-test file uses fmt any more; remove its entry from " +
		"fmtBaseline in fmt_ratchet_baseline_test.go so the ratchet locks that in"
	// directory, count, baseline entry, count
	msgFmtLowerEntry = "%s: %d references to fmt in non-test files, below the baseline of %d; lower " +
		"its entry in fmtBaseline (fmt_ratchet_baseline_test.go) to %d so the ratchet locks that in"
	// directory, baseline entry
	msgFmtBadEntry = "%s: fmtBaseline entry is %d; an entry must be positive, so remove it"
	// directory, the drift's kind
	msgFmtUnknownDrift = "%s: guard.CompareBaseline reported a drift of kind %d that this test does not know; " +
		"handle it here"
)

// TestFmtRatchet is the gate: no directory's count of direct fmt references
// rises, and every removal is locked into the baseline. (Indirect use
// through a wrapper is not seen; see the comment at the top.)
func TestFmtRatchet(t *testing.T) {
	c, err := guard.CountImportRefs(os.DirFS("."), fmtImportPath, fmtPkgName)
	if err != nil {
		// Error() is the catalog sentence only; the path that failed is a
		// field, so render the event to say where.
		ev, _ := diagnostics.EventOf[guard.Problem](err)
		t.Fatalf(msgFmtWalkFailed, err, diagnostics.RenderEvent(ev))
	}

	// A broken walk must not pass by seeing nothing.
	if len(c.Seen) < fmtWalkFloor {
		t.Fatalf(msgFmtWalkTooFew, len(c.Seen), fmtWalkFloor)
	}
	for _, f := range fmtWalkLandmarks {
		if !c.Seen[f] {
			t.Fatalf(msgFmtLandmarkMissed, f)
		}
	}
	t.Logf(msgFmtSummary, len(c.Seen), c.Total(), len(c.Refs))

	for _, d := range guard.CompareBaseline(c.Refs, fmtBaseline) {
		switch d.Kind {
		case guard.DriftAbove:
			t.Errorf(msgFmtNewUse, d.Dir, d.Got, d.Want)
		case guard.DriftBelow:
			if d.Got == 0 {
				t.Errorf(msgFmtRemoveEntry, d.Dir)
			} else {
				t.Errorf(msgFmtLowerEntry, d.Dir, d.Got, d.Want, d.Got)
			}
		case guard.DriftBadEntry:
			t.Errorf(msgFmtBadEntry, d.Dir, d.Want)
		default:
			// A kind added to the guard later must not pass unseen.
			t.Errorf(msgFmtUnknownDrift, d.Dir, d.Kind)
		}
	}
}

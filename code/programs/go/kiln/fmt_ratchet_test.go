package main

import (
	"os"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/guard"
)

// # The fmt ratchet (KILN18 §3.5.1, issue #21842)
//
// Kiln's shipped Go code must not use fmt. Some hosts, such as a browser
// running WebAssembly, may not offer it, and where diagnostics go is the
// composer's choice, not the library's. The replacement is the pattern of
// code/packages/go/source-control (KILN19 §5), written once in
// code/packages/go/diagnostics (KILN20): errors as values (a closed Problem
// enum and an *Error with an index), diagnostics handed to an injected
// Recorder, machine tokens in tokens.go, and every sentence a person reads
// in a messages.go Messages catalog.
//
// Kiln still uses fmt in many files, so the ban starts as a ratchet. The
// test below counts, for each package directory, the references to fmt in
// non-test .go files (every fmt.Errorf, fmt.Sprintf, fmt.Stringer and so
// on), and compares the counts with fmtBaseline (fmt_ratchet_baseline_test.go).
// The baseline can only go down:
//
//	directory not in the baseline, count > 0   fail: a new use
//	count above its baseline                   fail: a new use
//	count below its baseline                   fail: lower the baseline
//	count equal to its baseline                pass
//
// Failing on a *lower* count is deliberate. Without it, a slice that removes
// three uses would leave three units of slack behind, and a later change
// could spend them without anyone noticing. Lowering the baseline in the
// same change locks the improvement in.
//
// The counter and the comparison were written here first (PR #22270). They
// now live in code/packages/go/diagnostics/guard (CountImportRefs and
// CompareBaseline, with their own controls in guard/ratchet_test.go), so
// that the build tool runs the same gate with the same counter. The rule is
// unchanged:
//
//   - Each selector X.Name in a file, where X is the file's local name for
//     the "fmt" import, counts. A renamed import (f "fmt") is followed.
//     A local that shadows the name is counted too: resolving shadows needs
//     Go's scope rules, a mistake there would undercount, and counting
//     every selector can only overcount, which fails closed. A blank import
//     (_ "fmt") counts as one.
//   - A dot import of "fmt", any //go:linkname, any symlink in the tree,
//     and any file that does not parse fail the walk.
//   - Every .go file under the module root is walked except _test.go
//     files, which never ship. testdata directories are NOT skipped: the go
//     tool ignores them, but Kiln compiles and runs Go programs kept there
//     (testdata/declared-package-tool/main.go is the driver of the KILN07
//     Go pilot, ci/declared_package.py). Files are parsed without build
//     tags, so a file for Windows or Linux/amd64 counts on every host.
//
// What this does NOT catch, honestly:
//
//   - A count per directory is coarser than KILN18 §3.4's set of sites:
//     moving a use from one file to another in the same directory passes.
//   - A file that already uses fmt can export a wrapper (func Sprintf(...))
//     that fmt-free files then call. Those calls are not references to fmt,
//     so they are not counted. Likewise a function value, method value or
//     type alias of an fmt name (var p = fmt.Sprintf; type S = fmt.Stringer)
//     counts once however often it is used. Only the call graph of
//     ca-capability-analyzer (KILN18 §3.4) closes these.
//   - fmt still reaches the binary through the standard library and through
//     in-repo dependencies; this counts Kiln's own direct uses only.

// fmtWalkFloor is the fewest non-test files the walk may see. Kiln has about
// 180; a walk that sees fewer than this is looking in the wrong place, and
// a ratchet that looks at nothing passes vacuously.
const fmtWalkFloor = 150

// fmtWalkLandmarks are non-test files the walk must reach: the root, a deep
// internal package, and a testdata program (which proves testdata is not
// being skipped).
var fmtWalkLandmarks = []string{
	"main.go",
	"internal/record/prepare.go",
	"testdata/declared-package-tool/main.go",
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
	msgFmtWalkTooFew = "the walk saw only %d non-test .go files (floor %d); it is not looking at Kiln"
	// the landmark file
	msgFmtLandmarkMissed = "the walk did not reach %s; it is not looking at all of Kiln " +
		"(if the file moved, update fmtWalkLandmarks)"
	// files seen, references, directories
	msgFmtSummary = "fmt ratchet: %d non-test files walked, %d references to fmt, in %d directories"
	// directory, count, baseline entry
	msgFmtNewUse = "%s: %d references to fmt in non-test files, baseline allows %d. Kiln code must " +
		"not use fmt (KILN18 §3.5.1): return a Problem/*Error value, hand diagnostics to the " +
		"package's injected Recorder, and put sentences in its messages.go Messages catalog"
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

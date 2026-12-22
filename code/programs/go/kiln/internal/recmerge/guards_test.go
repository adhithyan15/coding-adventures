package recmerge

import (
	"os"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/guard"
)

// # The guards that keep recmerge off fmt
//
// recmerge has no fmt left (KILN18 §3.5.1, issue #21842), so it keeps the
// two guards of KILN19 §5, through go/diagnostics/guard (KILN20 §3.5): an
// import allowlist without fmt, and no sentence outside messages.go and
// tokens.go.  The fmt ratchet at the module root counts references; these
// say what may be imported at all, and where the words live.  Each test
// grants the guard this directory only (os.DirFS(".")).

// recmergeShippedFloor is the fewest shipped files the guards must see
// (causes.go, index.go, merge.go, messages.go, tokens.go): a guard that saw
// nothing would pass by looking at nothing.
const recmergeShippedFloor = 5

func shippedFiles(t *testing.T) []string {
	t.Helper()
	files, err := guard.ShippedFiles(os.DirFS("."))
	if err != nil {
		t.Fatal(err)
	}
	if len(files) < recmergeShippedFloor {
		t.Fatalf("saw only %d shipped files: %q", len(files), files)
	}
	return files
}

// TestImportAllowlist: the merge is pure (no I/O, no clock: see the package
// comment), and it does not use fmt.  Every import of a shipped file must be
// on this list; adding one is a reviewed change to this test.
func TestImportAllowlist(t *testing.T) {
	const kiln = "github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/"
	allowed := []string{
		"encoding/hex", "hash/fnv", "math", "math/bits", "sort", "strconv", "strings", "time",
		kiln + "key", kiln + "ledger", kiln + "legacy", kiln + "recfmt", kiln + "traced",
	}
	bad, err := guard.ImportsOutside(os.DirFS("."), shippedFiles(t), allowed)
	if err != nil {
		t.Fatal(err)
	}
	for _, b := range bad {
		t.Errorf("%s imports %s, which is not on the allowlist", b.File, b.Path)
	}
}

// TestNoInlineSentences: every void cause's words are in messages.go and
// every worded reason token is in tokens.go, so a reword is one edit there.
func TestNoInlineSentences(t *testing.T) {
	lits, err := guard.InlineSentences(os.DirFS("."), shippedFiles(t))
	if err != nil {
		t.Fatal(err)
	}
	for _, l := range lits {
		t.Errorf("%s has an inline sentence %q; move it to messages.go (or tokens.go for a reason token)", l.File, l.Text)
	}
}

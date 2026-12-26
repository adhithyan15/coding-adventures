package policyfix

import (
	"os"
	"os/exec"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/guard"
)

// policyfix is test support and panics outside a source tree, so no production
// package may import it.  `go list` reports the non-test imports of every
// package (test files are listed separately as TestImports), so any line that
// names policyfix here is a production import.
func TestNoProductionPackageImportsPolicyfix(t *testing.T) {
	goBin, err := exec.LookPath("go")
	if err != nil {
		t.Skip("go is not on PATH")
	}
	out, err := exec.Command(goBin, "list", "-f", "{{.ImportPath}} {{.Imports}}", "../../...").CombinedOutput()
	if err != nil {
		t.Skipf("go list failed (no module context?): %v\n%s", err, out)
	}
	for _, line := range strings.Split(string(out), "\n") {
		path, imports, _ := strings.Cut(line, " ")
		if path == "" || strings.HasSuffix(path, "/internal/policyfix") {
			continue
		}
		if strings.Contains(imports, "/internal/policyfix") {
			t.Errorf("production package %s imports internal/policyfix", path)
		}
	}
}

// policyfix has no fmt left (KILN18 §3.5.1, KILN20), so it keeps the two
// guards of KILN19 §5: an import allowlist without fmt, and no sentence
// outside messages.go and tokens.go.  The test grants the guard this
// directory only.
func TestImportAllowlist(t *testing.T) {
	allowed := []string{
		"encoding/json", "os", "path/filepath", "runtime",
		"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics",
		"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/legacy",
	}
	fsys := os.DirFS(".")
	files, err := guard.ShippedFiles(fsys)
	if err != nil {
		t.Fatal(err)
	}
	if len(files) < 4 {
		t.Fatalf("saw only %d shipped files: %q", len(files), files)
	}
	bad, err := guard.ImportsOutside(fsys, files, allowed)
	if err != nil {
		t.Fatal(err)
	}
	for _, b := range bad {
		t.Errorf("%s imports %s, which is not on the allowlist", b.File, b.Path)
	}
}

func TestNoInlineSentences(t *testing.T) {
	fsys := os.DirFS(".")
	files, err := guard.ShippedFiles(fsys)
	if err != nil {
		t.Fatal(err)
	}
	if len(files) < 4 {
		t.Fatalf("saw only %d shipped files: %q", len(files), files)
	}
	lits, err := guard.InlineSentences(fsys, files)
	if err != nil {
		t.Fatal(err)
	}
	for _, l := range lits {
		t.Errorf("%s has an inline sentence %q; move it to messages.go", l.File, l.Text)
	}
}

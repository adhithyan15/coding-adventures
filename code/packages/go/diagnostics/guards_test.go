package diagnostics_test

import (
	"os"
	"os/exec"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/guard"
)

// # Guards on this module itself
//
// The module follows the rule it helps others follow. Each of its packages
// has an import allowlist, and none of them may spell a sentence outside a
// messages.go or tokens.go. The test grants the guard exactly this module's
// directory (os.DirFS(".")); the guard package itself never opens a path.

// allowlists gives each package directory the only imports its shipped files
// may make, and the fewest shipped files the walk must see there (so a walk
// that sees nothing cannot pass).
//
//   - ".": errors and strconv only. fmt is deliberately absent, and so are
//     os, io, net, time and syscall: the package reaches no host service.
//   - "simulated": sync, for a Recorder that tests share across goroutines.
//   - "guard": the Go parser and io/fs. guard is test support and never
//     ships; go/scanner imports fmt, which is why guard is its own package.
var allowlists = map[string]struct {
	allowed  []string
	minFiles int
}{
	".":         {[]string{"errors", "strconv"}, 5},
	"simulated": {[]string{"sync"}, 1},
	"guard": {[]string{
		"go/ast", "go/parser", "go/token", "io/fs", "path", "sort", "strconv", "strings",
		"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics",
	}, 5},
}

func TestImportAllowlist(t *testing.T) {
	fsys := os.DirFS(".")
	for dir, rule := range allowlists {
		files, err := guard.ShippedFiles(fsys, dir)
		if err != nil {
			t.Fatal(err)
		}
		if len(files) < rule.minFiles {
			t.Fatalf("%s: saw only %d shipped files, want at least %d", dir, len(files), rule.minFiles)
		}
		bad, err := guard.ImportsOutside(fsys, files, rule.allowed)
		if err != nil {
			t.Fatal(err)
		}
		for _, b := range bad {
			t.Errorf("%s imports %s, which is not on the allowlist", b.File, b.Path)
		}
	}
}

func TestNoInlineSentences(t *testing.T) {
	fsys := os.DirFS(".")
	files, err := guard.ShippedFiles(fsys, ".", "simulated", "guard")
	if err != nil {
		t.Fatal(err)
	}
	if len(files) < 10 {
		t.Fatalf("saw only %d shipped files", len(files))
	}
	lits, err := guard.InlineSentences(fsys, files)
	if err != nil {
		t.Fatal(err)
	}
	for _, l := range lits {
		t.Errorf("%s has an inline sentence %q; move it to messages.go", l.File, l.Text)
	}
}

// TestNoFmtInDependencyClosure goes one step past the allowlist: the whole
// import closure of the shipped packages, standard library included, has no
// fmt. errors and strconv do not import it today; this notices if that ever
// changes. It needs the go command, which `go test` always has (since Go
// 1.19 it puts GOROOT/bin first on the test binary's PATH), so a
// missing one is a failure, not a skip: a check that cannot run has not
// passed.
func TestNoFmtInDependencyClosure(t *testing.T) {
	goBin, err := exec.LookPath("go")
	if err != nil {
		t.Fatalf("cannot find the go command, so the closure was not checked: %v", err)
	}
	out, err := exec.Command(goBin, "list", "-deps", ".", "./simulated").CombinedOutput()
	if err != nil {
		t.Fatalf("go list: %v\n%s", err, out)
	}
	deps := strings.Fields(string(out))
	if len(deps) < 3 {
		t.Fatalf("go list saw too little: %q", deps)
	}
	for _, d := range deps {
		if d == "fmt" {
			t.Error("fmt is in the dependency closure of the shipped packages")
		}
	}
}

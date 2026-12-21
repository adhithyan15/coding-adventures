package trace

import (
	"bytes"
	"go/ast"
	"go/parser"
	"go/token"
	"io"
	"path/filepath"
	"strings"
	"testing"
)

// #22392: this package reads no environment variable and writes to no standard
// stream.  The cross-check and the diagnostic window are switched on by their
// callers (Options.CrossCheck, Options.DiffLog, Diagnose's window), which read
// KILN_TRACE_DIFF at their own boundary.

// The guard: no non-test file here names an ambient process service.  Restoring
// a single os.Getenv("KILN_TRACE_DIFF") or os.Stderr makes it fail.
func TestTraceReadsNoAmbientProcessState(t *testing.T) {
	banned := map[string]bool{
		"Getenv": true, "LookupEnv": true, "Environ": true, "ExpandEnv": true,
		"Stdin": true, "Stdout": true, "Stderr": true,
	}
	files, err := filepath.Glob("*.go")
	if err != nil {
		t.Fatal(err)
	}
	checked := 0
	for _, name := range files {
		if strings.HasSuffix(name, "_test.go") {
			continue
		}
		checked++
		f, err := parser.ParseFile(token.NewFileSet(), name, nil, 0)
		if err != nil {
			t.Fatal(err)
		}
		osName := ""
		for _, imp := range f.Imports {
			if imp.Path.Value == `"os"` {
				osName = "os"
				if imp.Name != nil {
					osName = imp.Name.Name
				}
			}
		}
		if osName == "" {
			continue
		}
		ast.Inspect(f, func(n ast.Node) bool {
			sel, ok := n.(*ast.SelectorExpr)
			if !ok {
				return true
			}
			if id, ok := sel.X.(*ast.Ident); ok && id.Name == osName && banned[sel.Sel.Name] {
				t.Errorf("%s uses os.%s: take it from the caller instead (#22392)", name, sel.Sel.Name)
			}
			return true
		})
	}
	if checked == 0 {
		t.Fatal("no source files checked")
	}
}

// The guard itself catches what it is for (negative control).
func TestTheAmbientGuardCatchesARestoredGetenv(t *testing.T) {
	dir := t.TempDir()
	src := "package trace\n\nimport \"os\"\n\nvar on = os.Getenv(\"KILN_TRACE_DIFF\") == \"1\"\n"
	f, err := parser.ParseFile(token.NewFileSet(), filepath.Join(dir, "x.go"), src, 0)
	if err != nil {
		t.Fatal(err)
	}
	found := false
	ast.Inspect(f, func(n ast.Node) bool {
		if sel, ok := n.(*ast.SelectorExpr); ok {
			if id, ok := sel.X.(*ast.Ident); ok && id.Name == "os" && sel.Sel.Name == "Getenv" {
				found = true
			}
		}
		return true
	})
	if !found {
		t.Fatal("the selector check did not see os.Getenv")
	}
}

// Options.CrossCheck, not the environment, runs the oracle: with the package's
// test hook cleared, a trace that takes an allowed divergence is only counted
// when the option is set, whatever KILN_TRACE_DIFF says.
func TestCrossCheckIsTheOption(t *testing.T) {
	saved := crossCheck
	defer func() { crossCheck = saved }()
	crossCheck = nil
	t.Setenv("KILN_TRACE_DIFF", "1")                  // ignored: only the option counts
	const signed = "[pid +5] stat(\"/a\", 0x1) = 0\n" // stricter-only: an allowed row
	for _, on := range []bool{false, true} {
		before := AllowedDivergences()
		_, err := ParseOptions(strings.NewReader(signed), "/w", Options{CrossCheck: on})
		if err == nil {
			t.Fatalf("cross-check %v: the grammar path accepted a signed pid", on)
		}
		if ran := AllowedDivergences() != before; ran != on {
			t.Errorf("CrossCheck %v: oracle ran = %v", on, ran)
		}
	}
}

// A mismatch goes to the injected log, and nowhere when there is none.
func TestMismatchGoesToTheInjectedLog(t *testing.T) {
	m := &CrossCheckMismatch{Detail: "both accepted, traces differ", Window: "  1: \"x\"\n"}
	panics := func(log io.Writer) (got any) {
		defer func() { got = recover() }()
		failMismatch(m, log)
		return nil
	}
	var log bytes.Buffer
	if got := panics(&log); got != m {
		t.Fatalf("panic value %v, want the mismatch", got)
	}
	if !strings.Contains(log.String(), m.Detail) || !strings.Contains(log.String(), `"x"`) {
		t.Errorf("log missing the mismatch: %q", log.String())
	}
	// A nil log is allowed and still panics; whether anything reached a
	// standard stream is what TestTraceReadsNoAmbientProcessState rules out.
	if got := panics(nil); got != m {
		t.Fatalf("nil log: panic value %v, want the mismatch", got)
	}
}

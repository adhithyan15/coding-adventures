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

// ambientUses lists the ambient process services f reaches directly: the
// environment and the standard streams, through os, syscall, log, fmt's Print
// family, the print and println builtins, or a literal path to a standard
// stream, the terminal, or the environment, command line or descriptors under
// /proc/self (a traced path compared with "/proc/self/exe" is data, not
// access).  A dot import of os, syscall or fmt is
// flagged outright: its names would be bare identifiers.
//
// It is a syntactic check of this package's own files.  It does not see a
// wrapper in another package (of this module or a dependency) that reads the
// environment or writes to a stream, nor //go:linkname; KILN04 "Injected
// switches" lists those gaps.
func ambientUses(f *ast.File) []string {
	banned := map[string]map[string]bool{
		"os": {"Getenv": true, "LookupEnv": true, "Environ": true, "ExpandEnv": true,
			"Setenv": true, "Unsetenv": true, "Clearenv": true,
			"Stdin": true, "Stdout": true, "Stderr": true, "NewFile": true},
		"syscall": {"Getenv": true, "Environ": true, "Setenv": true, "Unsetenv": true,
			"Clearenv": true, "Stdin": true, "Stdout": true, "Stderr": true},
		"fmt": {"Print": true, "Printf": true, "Println": true},
	}
	banned["os"]["Args"] = true
	banned["os"]["Getpid"] = true     // /proc/<pid>/environ, built at run time
	banned["syscall"]["Write"] = true // a numeric fd: Write(2, ...)
	banned["syscall"]["Read"] = true
	var found []string
	local := map[string]string{} // local name -> import path
	for _, imp := range f.Imports {
		path := strings.Trim(imp.Path.Value, `"`)
		name := filepath.Base(path)
		if imp.Name != nil {
			name = imp.Name.Name
		}
		switch {
		case path == "log":
			found = append(found, "import of log (writes to standard error)")
		case name == "." && banned[path] != nil:
			found = append(found, "dot import of "+path)
		}
		if banned[path] != nil {
			local[name] = path
		}
	}
	ast.Inspect(f, func(n ast.Node) bool {
		switch n := n.(type) {
		case *ast.SelectorExpr:
			if id, ok := n.X.(*ast.Ident); ok {
				if path, ok := local[id.Name]; ok && banned[path][n.Sel.Name] {
					found = append(found, path+"."+n.Sel.Name)
				}
			}
		case *ast.CallExpr:
			if id, ok := n.Fun.(*ast.Ident); ok && (id.Name == "print" || id.Name == "println") {
				found = append(found, "builtin "+id.Name)
			}
		case *ast.BasicLit:
			for _, p := range []string{"/dev/stdin", "/dev/stdout", "/dev/stderr", "/dev/fd", "/dev/tty", "/proc/self/environ", "/proc/self/cmdline", "/proc/self/fd", "/proc/thread-self"} {
				if n.Kind == token.STRING && strings.Contains(n.Value, p) {
					found = append(found, "literal "+p)
				}
			}
		}
		return true
	})
	return found
}

// The guard: no non-test file here reaches an ambient process service.
// Restoring os.Getenv("KILN_TRACE_DIFF") or os.Stderr makes it fail.
func TestTraceReadsNoAmbientProcessState(t *testing.T) {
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
		for _, use := range ambientUses(f) {
			t.Errorf("%s uses %s: take it from the caller instead (#22392)", name, use)
		}
	}
	if checked < 10 {
		t.Fatalf("only %d source files checked", checked)
	}
}

// The guard catches what it is for (negative controls, run on the real
// checker): each source below must be flagged, and the clean one must not.
func TestTheAmbientGuardCatchesEachRoute(t *testing.T) {
	bad := map[string]string{
		"os.Getenv":          `import "os"; var v = os.Getenv("KILN_TRACE_DIFF")`,
		"aliased os":         `import o "os"; var w = o.Stderr`,
		"dot import os":      `import . "os"; var v = Getenv("X")`,
		"os.LookupEnv":       `import "os"; func f() { os.LookupEnv("X") }`,
		"os.Environ":         `import "os"; var e = os.Environ()`,
		"os.NewFile":         `import "os"; var w = os.NewFile(2, "e")`,
		"syscall":            `import "syscall"; var v, _ = syscall.Getenv("X")`,
		"log":                `import "log"; func f() { log.Print("x") }`,
		"fmt.Println":        `import "fmt"; func f() { fmt.Println("x") }`,
		"builtin print":      `func f() { println("x") }`,
		"/dev/stderr":        `import "os"; var f, _ = os.OpenFile("/dev/stderr", 1, 0)`,
		"/proc environ":      `import "os"; var b, _ = os.ReadFile("/proc/self/environ")`,
		"dot import fmt":     `import . "fmt"; func f() { Println("x") }`,
		"syscall.Write":      `import "syscall"; func f() { syscall.Write(2, nil) }`,
		"os.Args":            `import "os"; var a = os.Args`,
		"/dev/tty":           `import "os"; var f, _ = os.Open("/dev/tty")`,
		"bare /proc/self/fd": `import "os"; var d, _ = os.ReadDir("/proc/self/fd")`,
		"bare /dev/fd":       `import "os"; var d, _ = os.ReadDir("/dev/fd")`,
		"fdinfo dir":         `import "os"; var d, _ = os.ReadDir("/proc/self/fdinfo")`,
		"thread-self":        `import "os"; var b, _ = os.ReadFile("/proc/thread-self/environ")`,
		"os.Getpid":          `import "os"; var p = os.Getpid()`,
	}
	for name, body := range bad {
		f, err := parser.ParseFile(token.NewFileSet(), "x.go", "package trace\n"+body+"\n", 0)
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		if len(ambientUses(f)) == 0 {
			t.Errorf("%s: not flagged", name)
		}
	}
	clean := `import ("io"; "os"; "strings"); func f(w io.Writer) { _ = os.ErrNotExist; io.WriteString(w, strings.ToUpper("x")) }`
	f, err := parser.ParseFile(token.NewFileSet(), "x.go", "package trace\n"+clean+"\n", 0)
	if err != nil {
		t.Fatal(err)
	}
	if uses := ambientUses(f); len(uses) != 0 {
		t.Errorf("a clean file was flagged: %v", uses)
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

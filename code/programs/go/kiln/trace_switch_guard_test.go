package main

import (
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// #22392 made internal/trace's debugging switches inputs:
// trace.Options.CrossCheck (run the oracle too, panic on a mismatch),
// trace.Options.DiffLog (where the mismatch window goes) and
// record.ProbeInput.TraceOptions (a seam that adjusts the probes' parse
// options).  Only tests may set them; production code must parse with the
// grammar path alone, as it always has.  This guard checks every non-test Go
// file under kiln.

// traceDebugSetters lists the places in f that set one of those switches.
//
// It is syntactic.  The names DiffLog and TraceOptions are unique to these
// fields in kiln, so any keyed literal or assignment of them counts.
// CrossCheck is not unique (record's census has a CrossCheck field and
// summary), so it counts in a trace.Options literal (Options inside package
// trace), or as an assignment of the constant true.
func traceDebugSetters(f *ast.File) []string {
	var found []string
	isTraceOptions := func(e ast.Expr) bool {
		switch t := e.(type) {
		case *ast.SelectorExpr:
			id, ok := t.X.(*ast.Ident)
			return ok && id.Name == "trace" && t.Sel.Name == "Options"
		case *ast.Ident:
			return f.Name.Name == "trace" && t.Name == "Options"
		}
		return false
	}
	ast.Inspect(f, func(n ast.Node) bool {
		switch n := n.(type) {
		case *ast.CompositeLit:
			for _, el := range n.Elts {
				kv, ok := el.(*ast.KeyValueExpr)
				if !ok {
					continue
				}
				key, ok := kv.Key.(*ast.Ident)
				if !ok {
					continue
				}
				switch {
				case key.Name == "DiffLog" || key.Name == "TraceOptions":
					found = append(found, key.Name+" in a literal")
				case key.Name == "CrossCheck" && isTraceOptions(n.Type):
					found = append(found, "CrossCheck in a trace.Options literal")
				}
			}
		case *ast.AssignStmt:
			for i, lhs := range n.Lhs {
				sel, ok := lhs.(*ast.SelectorExpr)
				if !ok {
					continue
				}
				switch sel.Sel.Name {
				case "DiffLog", "TraceOptions":
					found = append(found, "assignment to "+sel.Sel.Name)
				case "CrossCheck":
					if i < len(n.Rhs) {
						if id, ok := n.Rhs[i].(*ast.Ident); ok && id.Name == "true" {
							found = append(found, "assignment of true to CrossCheck")
						}
					}
				}
			}
		}
		return true
	})
	return found
}

func TestNoProductionCodeSetsTraceDebugSwitches(t *testing.T) {
	checked := 0
	err := filepath.WalkDir(".", func(path string, d os.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() || !strings.HasSuffix(path, ".go") || strings.HasSuffix(path, "_test.go") {
			return nil
		}
		f, err := parser.ParseFile(token.NewFileSet(), path, nil, 0)
		if err != nil {
			return err
		}
		checked++
		for _, s := range traceDebugSetters(f) {
			t.Errorf("%s: %s: production code must not switch on trace debugging (#22392)", path, s)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	if checked < 50 {
		t.Fatalf("only %d source files checked", checked)
	}
}

// Negative controls on the real checker.
func TestTheTraceSwitchGuardCatchesEachRoute(t *testing.T) {
	bad := map[string]string{
		"CrossCheck literal":  `package record; var o = trace.Options{HelperRoot: true, CrossCheck: true}`,
		"inside trace":        `package trace; var o = Options{CrossCheck: true}`,
		"DiffLog literal":     `package record; var o = trace.Options{DiffLog: os.Stderr}`,
		"TraceOptions field":  `package kiln; var in = record.ProbeInput{TraceOptions: f}`,
		"CrossCheck assigned": `package record; func f(o trace.Options) { o.CrossCheck = true }`,
		"DiffLog assigned":    `package record; func f(o trace.Options) { o.DiffLog = w }`,
		"seam assigned":       `package record; func f(in *ProbeInput) { in.TraceOptions = g }`,
	}
	for name, src := range bad {
		f, err := parser.ParseFile(token.NewFileSet(), "x.go", src, 0)
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		if len(traceDebugSetters(f)) == 0 {
			t.Errorf("%s: not flagged", name)
		}
	}
	// The census's own CrossCheck (a summary and an injected function) is not
	// trace debugging.
	clean := `package record; func f(s *Summary, o *CensusOptions) { s.CrossCheck = a.cross; o.CrossCheck = nil; _ = CensusOptions{CrossCheck: g} }`
	f, err := parser.ParseFile(token.NewFileSet(), "x.go", clean, 0)
	if err != nil {
		t.Fatal(err)
	}
	if got := traceDebugSetters(f); len(got) != 0 {
		t.Errorf("the census's CrossCheck was flagged: %v", got)
	}
}

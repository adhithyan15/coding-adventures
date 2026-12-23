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

// traceImport is where the trace package lives; a file may import it under any
// name.
const traceImport = "github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/trace"

// crossCheckAssignOK names the one production file whose assignments to a
// CrossCheck field are not trace debugging: the census, which has its own
// CrossCheck summary and injected function.
const crossCheckAssignOK = "internal/record/census_report.go"

// traceDebugSetters lists the places in f, at path, that set one of those
// switches.
//
// It is syntactic.  The names DiffLog and TraceOptions are unique to these
// fields in kiln, so any keyed literal or assignment of them counts.
// CrossCheck is not unique, so it counts in a trace.Options literal (under
// whatever name the file imports the package, Options inside package trace,
// and an element or map key whose type is left out, through pointers and
// nested slices, arrays and maps of trace.Options), and in ANY assignment to a .CrossCheck field outside
// crossCheckAssignOK.  A positional trace.Options literal counts too: it could
// set CrossCheck without naming it.  It does not follow a value through a
// function or a variable of another type; KILN04 "Injected switches" lists
// that gap.
func traceDebugSetters(path string, f *ast.File) []string {
	var found []string
	traceName := ""
	if f.Name.Name == "trace" {
		traceName = "."
	}
	for _, imp := range f.Imports {
		if strings.Trim(imp.Path.Value, `"`) == traceImport {
			traceName = "trace"
			if imp.Name != nil {
				traceName = imp.Name.Name
			}
		}
	}
	isTraceOptions := func(e ast.Expr) bool {
		switch t := e.(type) {
		case *ast.SelectorExpr:
			id, ok := t.X.(*ast.Ident)
			return ok && traceName != "" && traceName != "." && id.Name == traceName && t.Sel.Name == "Options"
		case *ast.Ident:
			return traceName == "." && t.Name == "Options"
		}
		return false
	}
	checkLit := func(n *ast.CompositeLit, traceOpts bool) {
		for _, el := range n.Elts {
			kv, ok := el.(*ast.KeyValueExpr)
			if !ok {
				if traceOpts {
					found = append(found, "a positional trace.Options literal")
				}
				continue
			}
			key, ok := kv.Key.(*ast.Ident)
			if !ok {
				continue
			}
			switch {
			case key.Name == "DiffLog" || key.Name == "TraceOptions":
				found = append(found, key.Name+" in a literal")
			case key.Name == "CrossCheck" && traceOpts:
				found = append(found, "CrossCheck in a trace.Options literal")
			}
		}
	}
	// elems checks the elements of n, a literal of type typ, whose own type is
	// left out: their type is typ's element (or key) type.  Through pointers
	// and nested slices, arrays and maps, a trace.Options element is a
	// trace.Options literal.
	var elems func(n *ast.CompositeLit, typ ast.Expr)
	elems = func(n *ast.CompositeLit, typ ast.Expr) {
		var keyType, valueType ast.Expr
		switch t := typ.(type) {
		case *ast.ArrayType:
			valueType = t.Elt
		case *ast.MapType:
			keyType, valueType = t.Key, t.Value
		default:
			return
		}
		visit := func(e, et ast.Expr) {
			inner, ok := e.(*ast.CompositeLit)
			if !ok || inner.Type != nil || et == nil {
				return
			}
			if star, ok := et.(*ast.StarExpr); ok {
				et = star.X
			}
			if isTraceOptions(et) {
				checkLit(inner, true)
				return
			}
			elems(inner, et)
		}
		for _, el := range n.Elts {
			if kv, ok := el.(*ast.KeyValueExpr); ok {
				visit(kv.Key, keyType)
				visit(kv.Value, valueType)
				continue
			}
			visit(el, valueType)
		}
	}
	ast.Inspect(f, func(n ast.Node) bool {
		switch n := n.(type) {
		case *ast.CompositeLit:
			checkLit(n, isTraceOptions(n.Type))
			elems(n, n.Type)
		case *ast.AssignStmt:
			for _, lhs := range n.Lhs {
				sel, ok := lhs.(*ast.SelectorExpr)
				if !ok {
					continue
				}
				switch sel.Sel.Name {
				case "DiffLog", "TraceOptions":
					found = append(found, "assignment to "+sel.Sel.Name)
				case "CrossCheck":
					if filepath.ToSlash(path) != crossCheckAssignOK {
						found = append(found, "assignment to CrossCheck")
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
		for _, s := range traceDebugSetters(path, f) {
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
		"CrossCheck literal":  `package record; import "` + traceImport + `"; var o = trace.Options{HelperRoot: true, CrossCheck: true}`,
		"inside trace":        `package trace; var o = Options{CrossCheck: true}`,
		"DiffLog literal":     `package record; var o = trace.Options{DiffLog: os.Stderr}`,
		"TraceOptions field":  `package kiln; var in = record.ProbeInput{TraceOptions: f}`,
		"CrossCheck assigned": `package record; func f(o trace.Options) { o.CrossCheck = true }`,
		"non-constant":        `package record; func f(o trace.Options, on bool) { o.CrossCheck = on }`,
		"type left out":       `package record; import "` + traceImport + `"; var b = []trace.Options{{CrossCheck: true}}`,
		"aliased import":      `package record; import tr "` + traceImport + `"; var c = tr.Options{CrossCheck: true}`,
		"positional":          `package record; import "` + traceImport + `"; var d = trace.Options{trace.Limits{}, false, "", true, nil}`,
		"pointer element":     `package record; import "` + traceImport + `"; var p = []*trace.Options{{CrossCheck: true}}`,
		"nested element":      `package record; import "` + traceImport + `"; var n = [][]trace.Options{{{CrossCheck: true}}}`,
		"map value":           `package record; import "` + traceImport + `"; var m = map[string]trace.Options{"a": {CrossCheck: true}}`,
		"map key":             `package record; import "` + traceImport + `"; var k = map[trace.Options]bool{{CrossCheck: true}: true}`,
		"nested map":          `package record; import "` + traceImport + `"; var q = map[string][]*trace.Options{"a": {{CrossCheck: true}}}`,
		"DiffLog assigned":    `package record; func f(o trace.Options) { o.DiffLog = w }`,
		"seam assigned":       `package record; func f(in *ProbeInput) { in.TraceOptions = g }`,
	}
	for name, src := range bad {
		f, err := parser.ParseFile(token.NewFileSet(), "x.go", src, 0)
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		if len(traceDebugSetters("internal/record/x.go", f)) == 0 {
			t.Errorf("%s: not flagged", name)
		}
	}
	// The census's own CrossCheck (a summary and an injected function) is not
	// trace debugging, in the one file allowed to assign it.
	clean := `package record; func f(s *Summary, o *CensusOptions) { s.CrossCheck = a.cross; o.CrossCheck = nil; _ = CensusOptions{CrossCheck: g} }`
	f, err := parser.ParseFile(token.NewFileSet(), "x.go", clean, 0)
	if err != nil {
		t.Fatal(err)
	}
	if got := traceDebugSetters(crossCheckAssignOK, f); len(got) != 0 {
		t.Errorf("the census's CrossCheck was flagged: %v", got)
	}
}

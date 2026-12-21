package main

import (
	"go/parser"
	"go/token"
	"io/fs"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"testing"
)

// # The fmt ratchet (KILN18 §3.5.1, issue #21842)
//
// Kiln's shipped Go code must not import fmt. Some hosts, such as a browser
// running WebAssembly, may not offer it, and where diagnostics go is the
// composer's choice, not the library's. The replacement is the pattern of
// code/packages/go/source-control (KILN19 §5): errors as values (a closed
// Problem enum and an *Error with an index), diagnostics handed to an
// injected Recorder, machine tokens in tokens.go, and every sentence a
// person reads in a messages.go Messages catalog.
//
// Kiln still imports fmt in many files, so the ban starts as a ratchet. The
// test below counts, for each package directory, the non-test .go files
// that import fmt, and compares the counts with fmtBaseline
// (fmt_ratchet_baseline_test.go). The baseline can only go down:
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
// What is walked, and why:
//
//   - Every .go file under the module root, except _test.go files. Tests
//     never ship, and they may format freely.
//   - testdata directories are NOT skipped. The go tool ignores them, so
//     `go vet ./...` never sees them, but Kiln compiles and runs Go programs
//     kept there: testdata/declared-package-tool/main.go is the driver of the
//     KILN07 Go pilot (ci/declared_package.py). Skipping testdata would also
//     give new code a place to hide from the ratchet.
//   - Only imports are parsed, so build tags do not matter: a file for
//     Windows or Linux/amd64 counts on every host that runs the test.
//   - Any import of the path "fmt" counts, whatever its name: plain, renamed
//     (f "fmt"), dot (. "fmt") or blank (_ "fmt").
//
// A count per directory is coarser than KILN18 §3.4's set of sites: moving a
// use from one file to another in the same directory passes. This is an
// interim gate until ca-capability-analyzer runs in Kiln's build.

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

// fmtWalk is what one walk of a tree found.
type fmtWalk struct {
	counts map[string]int  // package directory (slash form, "." for the root) -> files importing fmt
	seen   map[string]bool // every non-test .go file visited, slash form
}

// walkFmtImports visits every non-test .go file under root and counts, per
// directory, the files that import fmt. A file that does not parse is an
// error, never a skip: an unread file is not a clean file.
func walkFmtImports(root string) (fmtWalk, error) {
	w := fmtWalk{counts: map[string]int{}, seen: map[string]bool{}}
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() || !strings.HasSuffix(path, ".go") || strings.HasSuffix(path, "_test.go") {
			return nil
		}
		rel, err := filepath.Rel(root, path)
		if err != nil {
			return err
		}
		rel = filepath.ToSlash(rel)
		w.seen[rel] = true
		imports, err := importsFmt(path, nil)
		if err != nil {
			return err
		}
		if imports {
			w.counts[filepath.ToSlash(filepath.Dir(filepath.FromSlash(rel)))]++
		}
		return nil
	})
	return w, err
}

// importsFmt reports whether a Go file imports "fmt" under any name. src is
// the file's contents, or nil to read the file at path.
func importsFmt(path string, src any) (bool, error) {
	parsed, err := parser.ParseFile(token.NewFileSet(), path, src, parser.ImportsOnly)
	if err != nil {
		return false, err
	}
	for _, imp := range parsed.Imports {
		p, err := strconv.Unquote(imp.Path.Value)
		if err != nil {
			return false, err
		}
		if p == "fmt" {
			return true, nil
		}
	}
	return false, nil
}

// fmtRatchetViolation is one way counts and baseline disagree.
type fmtRatchetViolation struct {
	dir       string
	got, want int // want is 0 for a directory missing from the baseline
	kind      fmtViolationKind
}

type fmtViolationKind int

const (
	fmtNewUse      fmtViolationKind = iota // count above the baseline, or a directory not in it
	fmtLowerIt                             // count below the baseline: lower (or remove) the entry
	fmtBadBaseline                         // a baseline entry that is zero or negative
)

// compareFmtBaseline returns every disagreement, sorted by directory.
func compareFmtBaseline(counts, baseline map[string]int) []fmtRatchetViolation {
	var out []fmtRatchetViolation
	for dir, want := range baseline {
		if want <= 0 {
			out = append(out, fmtRatchetViolation{dir: dir, got: counts[dir], want: want, kind: fmtBadBaseline})
			continue
		}
		if got := counts[dir]; got < want {
			out = append(out, fmtRatchetViolation{dir: dir, got: got, want: want, kind: fmtLowerIt})
		}
	}
	for dir, got := range counts {
		if want := baseline[dir]; got > want {
			out = append(out, fmtRatchetViolation{dir: dir, got: got, want: want, kind: fmtNewUse})
		}
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].dir != out[j].dir {
			return out[i].dir < out[j].dir
		}
		return out[i].kind < out[j].kind
	})
	return out
}

// TestFmtRatchet is the gate: Kiln's fmt use never grows, and every removal
// is locked into the baseline.
func TestFmtRatchet(t *testing.T) {
	w, err := walkFmtImports(".")
	if err != nil {
		t.Fatalf("walking the module for fmt imports: %v", err)
	}

	// A broken walk must not pass by seeing nothing.
	if len(w.seen) < fmtWalkFloor {
		t.Fatalf("the walk saw only %d non-test .go files (floor %d); it is not looking at Kiln",
			len(w.seen), fmtWalkFloor)
	}
	for _, f := range fmtWalkLandmarks {
		if !w.seen[f] {
			t.Fatalf("the walk did not reach %s; it is not looking at all of Kiln "+
				"(if the file moved, update fmtWalkLandmarks)", f)
		}
	}

	total := 0
	for _, n := range w.counts {
		total += n
	}
	t.Logf("fmt ratchet: %d non-test files walked, %d import fmt, in %d directories",
		len(w.seen), total, len(w.counts))

	for _, v := range compareFmtBaseline(w.counts, fmtBaseline) {
		switch v.kind {
		case fmtNewUse:
			t.Errorf("%s: %d non-test files import fmt, baseline allows %d. Kiln code must not "+
				"import fmt (KILN18 §3.5.1): return a Problem/*Error value, hand diagnostics to the "+
				"package's injected Recorder, and put sentences in its messages.go Messages catalog",
				v.dir, v.got, v.want)
		case fmtLowerIt:
			if v.got == 0 {
				t.Errorf("%s: no non-test file imports fmt any more; remove its entry from "+
					"fmtBaseline in fmt_ratchet_baseline_test.go so the ratchet locks that in", v.dir)
			} else {
				t.Errorf("%s: %d non-test files import fmt, below the baseline of %d; lower its "+
					"entry in fmtBaseline (fmt_ratchet_baseline_test.go) to %d so the ratchet locks that in",
					v.dir, v.got, v.want, v.got)
			}
		case fmtBadBaseline:
			t.Errorf("%s: fmtBaseline entry is %d; an entry must be positive, so remove it", v.dir, v.want)
		}
	}
}

// TestImportsFmtDetector is the detector's negative and positive controls:
// every way of importing fmt is found, and look-alike paths are not.
func TestImportsFmtDetector(t *testing.T) {
	cases := []struct {
		name string
		src  string
		want bool
	}{
		{"plain", "package p\nimport \"fmt\"\n", true},
		{"grouped", "package p\nimport (\n\t\"os\"\n\t\"fmt\"\n)\n", true},
		{"renamed", "package p\nimport f \"fmt\"\n", true},
		{"dot", "package p\nimport . \"fmt\"\n", true},
		{"blank", "package p\nimport _ \"fmt\"\n", true},
		{"raw string", "package p\nimport `fmt`\n", true},
		{"build tagged", "//go:build windows\n\npackage p\nimport \"fmt\"\n", true},
		{"none", "package p\nimport \"os\"\n", false},
		{"no imports", "package p\n", false},
		{"look-alike suffix", "package p\nimport \"example.com/fmt\"\n", false},
		{"look-alike prefix", "package p\nimport \"fmtx\"\n", false},
		{"in a comment", "package p\n// import \"fmt\"\nimport \"os\"\n", false},
	}
	for _, c := range cases {
		got, err := importsFmt(c.name+".go", c.src)
		if err != nil {
			t.Errorf("%s: %v", c.name, err)
			continue
		}
		if got != c.want {
			t.Errorf("%s: importsFmt = %v, want %v", c.name, got, c.want)
		}
	}
	if _, err := importsFmt("broken.go", "package p\nimport \"fmt\n"); err == nil {
		t.Error("a file that does not parse must be an error, not a clean file")
	}
}

// TestCompareFmtBaseline pins every verdict of the comparison, including the
// one that makes it a ratchet: a count below the baseline fails.
func TestCompareFmtBaseline(t *testing.T) {
	baseline := map[string]int{".": 2, "internal/a": 1}
	cases := []struct {
		name   string
		counts map[string]int
		want   []fmtRatchetViolation
	}{
		{"equal", map[string]int{".": 2, "internal/a": 1}, nil},
		{"new directory", map[string]int{".": 2, "internal/a": 1, "internal/b": 1},
			[]fmtRatchetViolation{{dir: "internal/b", got: 1, want: 0, kind: fmtNewUse}}},
		{"above baseline", map[string]int{".": 3, "internal/a": 1},
			[]fmtRatchetViolation{{dir: ".", got: 3, want: 2, kind: fmtNewUse}}},
		{"below baseline", map[string]int{".": 1, "internal/a": 1},
			[]fmtRatchetViolation{{dir: ".", got: 1, want: 2, kind: fmtLowerIt}}},
		{"reached zero", map[string]int{".": 2},
			[]fmtRatchetViolation{{dir: "internal/a", got: 0, want: 1, kind: fmtLowerIt}}},
	}
	for _, c := range cases {
		got := compareFmtBaseline(c.counts, baseline)
		if len(got) != len(c.want) {
			t.Errorf("%s: got %+v, want %+v", c.name, got, c.want)
			continue
		}
		for i := range got {
			if got[i] != c.want[i] {
				t.Errorf("%s: got %+v, want %+v", c.name, got, c.want)
			}
		}
	}
	bad := compareFmtBaseline(map[string]int{}, map[string]int{"internal/z": 0})
	if len(bad) != 1 || bad[0].kind != fmtBadBaseline {
		t.Errorf("a zero baseline entry: got %+v, want one fmtBadBaseline", bad)
	}
}

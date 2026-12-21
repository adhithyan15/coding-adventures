package main

import (
	"errors"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"testing"
)

// # The fmt ratchet (KILN18 §3.5.1, issue #21842)
//
// Kiln's shipped Go code must not use fmt. Some hosts, such as a browser
// running WebAssembly, may not offer it, and where diagnostics go is the
// composer's choice, not the library's. The replacement is the pattern of
// code/packages/go/source-control (KILN19 §5): errors as values (a closed
// Problem enum and an *Error with an index), diagnostics handed to an
// injected Recorder, machine tokens in tokens.go, and every sentence a
// person reads in a messages.go Messages catalog.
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
// What is counted:
//
//   - Each selector X.Name in a file, where X is the file's local name for
//     the "fmt" import. A renamed import (f "fmt") is followed. Uses inside
//     closures and nested functions count like any other. A local that
//     shadows the name is counted too: telling a shadow from the import
//     needs scope rules (a type switch's guard variable, for one, is not in
//     scope in its own case list), and getting them wrong would undercount.
//     Counting every selector can only overcount, which fails closed.
//   - A //go:linkname directive anywhere in a file is refused: it can bind
//     a local name to an fmt function without importing fmt.
//   - A blank import (_ "fmt") counts as one: it has no uses to count, but
//     it still links fmt in.
//   - A dot import (. "fmt") is refused outright: its uses are bare names
//     that cannot be told apart from the file's own, so they cannot be
//     counted.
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
//   - Files are parsed without build tags, so a file for Windows or
//     Linux/amd64 counts on every host that runs the test.
//   - Any symlink in the tree is refused. filepath.WalkDir does not descend
//     through a symlinked directory, but the go tool compiles through one,
//     and a symlinked file can point outside the tree. Either would hide uses.
//   - A file that does not parse is an error, never a skip: an unread file
//     is not a clean file.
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

var (
	errFmtSymlink   = errors.New("symlinks are refused: the go tool compiles through them, the walk would not")
	errFmtDotImport = errors.New(`a dot import of "fmt" is refused: its uses cannot be counted`)
	errFmtLinkname  = errors.New("//go:linkname is refused: it can reach fmt without importing it")
)

// fmtWalk is what one walk of a tree found.
type fmtWalk struct {
	refs map[string]int  // package directory (slash form, "." for the root) -> references to fmt
	seen map[string]bool // every non-test .go file visited, slash form
}

// walkFmtUses visits every non-test .go file under root and counts, per
// directory, the references to fmt. Any symlink, unparsable file or dot
// import of fmt is an error.
func walkFmtUses(root string) (fmtWalk, error) {
	w := fmtWalk{refs: map[string]int{}, seen: map[string]bool{}}
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		// Before any other check: a symlink of any name, to anything, fails.
		if d.Type()&fs.ModeSymlink != 0 {
			return fmt.Errorf("%s: %w", path, errFmtSymlink)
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
		n, err := fmtUses(path, nil)
		if err != nil {
			return err
		}
		if n > 0 {
			w.refs[filepath.ToSlash(filepath.Dir(filepath.FromSlash(rel)))] += n
		}
		return nil
	})
	return w, err
}

// fmtUses returns how many references a Go file makes to fmt. src is the
// file's contents, or nil to read the file at path.
func fmtUses(path string, src any) (int, error) {
	// Comments are kept so that //go:linkname can be refused. Object
	// resolution is skipped: shadows are counted, not resolved (see the
	// comment at the top), so there is nothing for it to do.
	parsed, err := parser.ParseFile(token.NewFileSet(), path, src, parser.ParseComments|parser.SkipObjectResolution)
	if err != nil {
		return 0, err
	}
	for _, group := range parsed.Comments {
		for _, c := range group.List {
			if strings.HasPrefix(c.Text, "//go:linkname") {
				return 0, fmt.Errorf("%s: %w", path, errFmtLinkname)
			}
		}
	}
	names := map[string]bool{}
	uses := 0
	for _, imp := range parsed.Imports {
		p, err := strconv.Unquote(imp.Path.Value)
		if err != nil {
			return 0, err
		}
		if p != "fmt" {
			continue
		}
		switch {
		case imp.Name == nil:
			names["fmt"] = true
		case imp.Name.Name == ".":
			return 0, fmt.Errorf("%s: %w", path, errFmtDotImport)
		case imp.Name.Name == "_":
			uses++
		default:
			names[imp.Name.Name] = true
		}
	}
	if len(names) == 0 {
		return uses, nil
	}
	ast.Inspect(parsed, func(n ast.Node) bool {
		sel, ok := n.(*ast.SelectorExpr)
		if !ok {
			return true
		}
		if id, ok := sel.X.(*ast.Ident); ok && names[id.Name] {
			uses++
		}
		return true
	})
	return uses, nil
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

// TestFmtRatchet is the gate: no directory's count of direct fmt references
// rises, and every removal is locked into the baseline. (Indirect use
// through a wrapper is not seen; see the comment at the top.)
func TestFmtRatchet(t *testing.T) {
	w, err := walkFmtUses(".")
	if err != nil {
		t.Fatalf("walking the module for fmt uses: %v", err)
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
	for _, n := range w.refs {
		total += n
	}
	t.Logf("fmt ratchet: %d non-test files walked, %d references to fmt, in %d directories",
		len(w.seen), total, len(w.refs))

	for _, v := range compareFmtBaseline(w.refs, fmtBaseline) {
		switch v.kind {
		case fmtNewUse:
			t.Errorf("%s: %d references to fmt in non-test files, baseline allows %d. Kiln code must "+
				"not use fmt (KILN18 §3.5.1): return a Problem/*Error value, hand diagnostics to the "+
				"package's injected Recorder, and put sentences in its messages.go Messages catalog",
				v.dir, v.got, v.want)
		case fmtLowerIt:
			if v.got == 0 {
				t.Errorf("%s: no non-test file uses fmt any more; remove its entry from "+
					"fmtBaseline in fmt_ratchet_baseline_test.go so the ratchet locks that in", v.dir)
			} else {
				t.Errorf("%s: %d references to fmt in non-test files, below the baseline of %d; lower "+
					"its entry in fmtBaseline (fmt_ratchet_baseline_test.go) to %d so the ratchet locks that in",
					v.dir, v.got, v.want, v.got)
			}
		case fmtBadBaseline:
			t.Errorf("%s: fmtBaseline entry is %d; an entry must be positive, so remove it", v.dir, v.want)
		}
	}
}

// TestFmtUsesCounter is the counter's positive and negative controls: every
// reference to fmt is counted under whatever name it was imported, and
// nothing else is.
func TestFmtUsesCounter(t *testing.T) {
	cases := []struct {
		name string
		src  string
		want int
	}{
		{"one call", "package p\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n", 1},
		{"grouped, three uses", "package p\nimport (\n\t\"os\"\n\t\"fmt\"\n)\n" +
			"func f() error { fmt.Fprintln(os.Stderr); _ = fmt.Sprintf(\"x\"); return fmt.Errorf(\"y\") }\n", 3},
		{"type reference", "package p\nimport \"fmt\"\nvar _ fmt.Stringer\n", 1},
		{"renamed", "package p\nimport f \"fmt\"\nvar _ = f.Sprint(1)\nvar _ = f.Sprint(2)\n", 2},
		{"renamed, fmt is someone else", "package p\nimport (\n\tf \"fmt\"\n\tfmt \"example.com/recfmt\"\n)\n" +
			"var _ = f.Sprint(1)\nvar _ = fmt.Shard\n", 1},
		{"blank", "package p\nimport _ \"fmt\"\n", 1},
		{"raw string path", "package p\nimport `fmt`\nvar _ = fmt.Sprint(1)\n", 1},
		{"closure", "package p\nimport \"fmt\"\nfunc f() func() string { return func() string { return fmt.Sprint(1) } }\n", 1},
		{"nested function literal in a call", "package p\nimport \"fmt\"\n" +
			"func g(h func()) { h() }\nfunc f() { g(func() { g(func() { _ = fmt.Sprint(1) }) }) }\n", 1},
		{"method", "package p\nimport \"fmt\"\ntype T struct{}\nfunc (T) String() string { return fmt.Sprint(1) }\n", 1},
		{"build tagged", "//go:build windows\n\npackage p\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n", 1},
		// A shadow is counted too: over-counting fails closed.
		{"shadowed by a local", "package p\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n" +
			"type s struct{ Sprint int }\nfunc f() int { fmt := s{}; return fmt.Sprint }\n", 2},
		// Security review: the guard variable of a type switch is not in
		// scope in the case list, so these are two real references to fmt.
		// go/parser's resolver bound them to the guard and undercounted.
		{"type switch guard named fmt", "package p\nimport \"fmt\"\nfunc f(v any) {\n" +
			"\tswitch fmt := v.(type) {\n\tcase fmt.Stringer, fmt.Formatter:\n\t\t_ = fmt\n\t}\n}\n", 2},
		{"none", "package p\nimport \"os\"\nvar _ = os.Args\n", 0},
		{"no imports", "package p\n", 0},
		{"look-alike path", "package p\nimport fmt \"example.com/fmt\"\nvar _ = fmt.Sprint\n", 0},
		{"look-alike prefix", "package p\nimport \"fmtx\"\nvar _ = fmtx.Sprint\n", 0},
		{"in a comment", "package p\n// import \"fmt\"; fmt.Sprint(1)\nimport \"os\"\nvar _ = os.Args\n", 0},
		{"in a string", "package p\nvar _ = \"fmt.Sprint(1)\"\n", 0},
	}
	for _, c := range cases {
		got, err := fmtUses(c.name+".go", c.src)
		if err != nil {
			t.Errorf("%s: %v", c.name, err)
			continue
		}
		if got != c.want {
			t.Errorf("%s: fmtUses = %d, want %d", c.name, got, c.want)
		}
	}
	if _, err := fmtUses("dot.go", "package p\nimport . \"fmt\"\nvar _ = Sprint(1)\n"); !errors.Is(err, errFmtDotImport) {
		t.Errorf("a dot import of fmt: err = %v, want errFmtDotImport", err)
	}
	// A pull linkname reaches an fmt function with no import of fmt.
	linkname := "package p\nimport _ \"unsafe\"\n//go:linkname sprint fmt.Sprint\nfunc sprint(a ...any) string\n"
	if _, err := fmtUses("linkname.go", linkname); !errors.Is(err, errFmtLinkname) {
		t.Errorf("a //go:linkname: err = %v, want errFmtLinkname", err)
	}
	if _, err := fmtUses("broken.go", "package p\nimport \"fmt\n"); err == nil {
		t.Error("a file that does not parse must be an error, not a clean file")
	}
}

// TestFmtWalkRefusesSymlinks: a symlinked directory or file anywhere in the
// tree is an error, because the go tool would compile through it and the
// walk would not look inside.
func TestFmtWalkRefusesSymlinks(t *testing.T) {
	use := []byte("package p\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n")
	for _, kind := range []string{"directory", "file"} {
		t.Run(kind, func(t *testing.T) {
			base := t.TempDir()
			root, outside := filepath.Join(base, "root"), filepath.Join(base, "outside")
			for _, d := range []string{root, outside} {
				if err := os.MkdirAll(d, 0o700); err != nil {
					t.Fatal(err)
				}
			}
			if err := os.WriteFile(filepath.Join(outside, "p.go"), use, 0o600); err != nil {
				t.Fatal(err)
			}
			target, link := outside, filepath.Join(root, "hidden")
			if kind == "file" {
				target, link = filepath.Join(outside, "p.go"), filepath.Join(root, "p.go")
			}
			if err := os.Symlink(target, link); err != nil {
				t.Skipf("cannot create symlinks here: %v", err)
			}
			if _, err := walkFmtUses(root); !errors.Is(err, errFmtSymlink) {
				t.Errorf("symlinked %s: err = %v, want errFmtSymlink", kind, err)
			}
		})
	}
}

// TestFmtWalkCountsPerDirectory: the walk sums references per directory,
// counts testdata, and leaves _test.go files out.
func TestFmtWalkCountsPerDirectory(t *testing.T) {
	root := t.TempDir()
	files := map[string]string{
		"main.go":            "package main\nimport \"fmt\"\nfunc main() { fmt.Println(fmt.Sprint(1)) }\n",
		"a/a.go":             "package a\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n",
		"a/b.go":             "package a\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n",
		"a/c.go":             "package a\nvar _ = 1\n",
		"a/a_test.go":        "package a\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n",
		"testdata/t/main.go": "package main\nimport _ \"fmt\"\nfunc main() {}\n",
	}
	for rel, src := range files {
		p := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(p), 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(src), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	w, err := walkFmtUses(root)
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]int{".": 2, "a": 2, "testdata/t": 1}
	if len(w.refs) != len(want) {
		t.Errorf("refs = %v, want %v", w.refs, want)
	}
	for dir, n := range want {
		if w.refs[dir] != n {
			t.Errorf("refs = %v, want %v", w.refs, want)
		}
	}
	if len(w.seen) != 5 || w.seen["a/a_test.go"] {
		t.Errorf("seen = %v, want the five non-test files", w.seen)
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

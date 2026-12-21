package guard_test

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/guard"
)

// # The reference ratchet's own controls
//
// These were Kiln's TestFmtUsesCounter, TestFmtWalkRefusesSymlinks,
// TestFmtWalkCountsPerDirectory and TestCompareFmtBaseline (PR #22270),
// moved here with the counter. Each case is a planted use (or non-use) the
// counter must see exactly.

// countOne counts the references to fmt in a tree holding one file, p.go.
func countOne(src string) (int, error) {
	c, err := guard.CountImportRefs(fstest.MapFS{"p.go": file(src)}, "fmt", "fmt")
	return c.Refs["."], err
}

func TestCountImportRefsCounter(t *testing.T) {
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
		// Kiln's security review: the guard variable of a type switch is
		// not in scope in the case list, so these are two real references
		// to fmt. go/parser's resolver bound them to the guard and
		// undercounted, which is why shadows are not resolved.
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
		got, err := countOne(c.src)
		if err != nil {
			t.Errorf("%s: %v", c.name, err)
			continue
		}
		if got != c.want {
			t.Errorf("%s: count = %d, want %d", c.name, got, c.want)
		}
	}
}

// TestCountImportRefsUsesTheStatedName: an import without a rename is
// known by the name the caller states, not by a guess from the path.
func TestCountImportRefsUsesTheStatedName(t *testing.T) {
	tree := fstest.MapFS{"p.go": file("package p\nimport \"math/rand/v2\"\nvar _ = rand.N(2)\nvar _ = v2.N\n")}
	c, err := guard.CountImportRefs(tree, "math/rand/v2", "rand")
	if err != nil || c.Refs["."] != 1 {
		t.Errorf("refs = %v, err = %v, want one use of rand", c.Refs, err)
	}
}

func TestCountImportRefsRefusals(t *testing.T) {
	cases := []struct {
		name string
		src  string
		want guard.Problem
	}{
		{"dot import", "package p\nimport . \"fmt\"\nvar _ = Sprint(1)\n", guard.ProblemDotImport},
		// A pull linkname reaches an fmt function with no import of fmt.
		{"linkname", "package p\nimport _ \"unsafe\"\n//go:linkname sprint fmt.Sprint\nfunc sprint(a ...any) string\n",
			guard.ProblemLinkname},
		{"does not parse", "package p\nimport \"fmt\n", guard.ProblemUnparsable},
	}
	for _, c := range cases {
		_, err := countOne(c.src)
		if !errors.Is(err, c.want) {
			t.Errorf("%s: err = %v, want %v", c.name, err, c.want)
			continue
		}
		var e *guard.Error
		if !errors.As(err, &e) || len(e.Fields) != 1 || e.Fields[0].Value != "p.go" {
			t.Errorf("%s: fields = %+v, want the file", c.name, e)
		}
		if strings.Contains(err.Error(), "p.go") {
			t.Errorf("%s: Error() echoes the file name: %q", c.name, err)
		}
	}
}

// TestCountImportRefsRefusesSymlinks: a symlinked directory or file
// anywhere in the tree is an error, because the go tool would compile
// through it and the walk would not look inside. Checked on a real
// directory through os.DirFS, which is how programs call the guard, and on
// an in-memory tree.
func TestCountImportRefsRefusesSymlinks(t *testing.T) {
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
			if _, err := guard.CountImportRefs(os.DirFS(root), "fmt", "fmt"); !errors.Is(err, guard.ProblemSymlink) {
				t.Errorf("symlinked %s: err = %v, want ProblemSymlink", kind, err)
			}
		})
	}
	mem := fstest.MapFS{
		"a.go":       file("package p\n"),
		"deep/x/l":   &fstest.MapFile{Data: []byte("../a.go"), Mode: fs.ModeSymlink},
		"deep/x/b.g": file("not go"),
	}
	if _, err := guard.CountImportRefs(mem, "fmt", "fmt"); !errors.Is(err, guard.ProblemSymlink) {
		t.Errorf("in-memory symlink, not named .go: err = %v, want ProblemSymlink", err)
	}
}

// TestCountImportRefsRefusesIrregularEntries: anything that is neither a
// regular file nor a directory fails the walk. Go reports a Windows
// junction as irregular, not as a symlink, so refusing symlinks alone
// would let one through.
func TestCountImportRefsRefusesIrregularEntries(t *testing.T) {
	for _, mode := range []fs.FileMode{
		fs.ModeIrregular,
		fs.ModeIrregular | fs.ModeDir,
		fs.ModeNamedPipe,
		fs.ModeSocket,
		fs.ModeDevice,
	} {
		tree := fstest.MapFS{
			"a.go":     file("package p\n"),
			"x/entry":  &fstest.MapFile{Mode: mode},
			"x/b.go":   file("package x\n"),
			"x/c_test": file("not go"),
		}
		_, err := guard.CountImportRefs(tree, "fmt", "fmt")
		if !errors.Is(err, guard.ProblemIrregular) {
			t.Errorf("mode %v: err = %v, want ProblemIrregular", mode, err)
			continue
		}
		var e *guard.Error
		if !errors.As(err, &e) || len(e.Fields) != 1 || e.Fields[0].Value != "x/entry" {
			t.Errorf("mode %v: fields = %+v, want the entry's path", mode, e)
		}
	}
}

// TestCountImportRefsPerDirectory: the walk sums references per directory,
// counts testdata, and leaves _test.go files out.
func TestCountImportRefsPerDirectory(t *testing.T) {
	tree := fstest.MapFS{
		"main.go":            file("package main\nimport \"fmt\"\nfunc main() { fmt.Println(fmt.Sprint(1)) }\n"),
		"a/a.go":             file("package a\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n"),
		"a/b.go":             file("package a\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n"),
		"a/c.go":             file("package a\nvar _ = 1\n"),
		"a/a_test.go":        file("package a\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n"),
		"a/notes.txt":        file("fmt.Sprint(1)"),
		"testdata/t/main.go": file("package main\nimport _ \"fmt\"\nfunc main() {}\n"),
	}
	c, err := guard.CountImportRefs(tree, "fmt", "fmt")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]int{".": 2, "a": 2, "testdata/t": 1}; !reflect.DeepEqual(c.Refs, want) {
		t.Errorf("Refs = %v, want %v", c.Refs, want)
	}
	if c.Total() != 5 {
		t.Errorf("Total = %d, want 5", c.Total())
	}
	wantSeen := map[string]bool{"main.go": true, "a/a.go": true, "a/b.go": true, "a/c.go": true, "testdata/t/main.go": true}
	if !reflect.DeepEqual(c.Seen, wantSeen) {
		t.Errorf("Seen = %v, want the five non-test files", c.Seen)
	}
}

// TestCountImportRefsFailsClosed: an unreadable file or an unlistable
// directory is an error, and no partial counts come back with it.
func TestCountImportRefsFailsClosed(t *testing.T) {
	broken := fstest.MapFS{
		"a.go":     file("package p\nimport \"fmt\"\nvar _ = fmt.Sprint(1)\n"),
		"z/bad.go": file("package z\nfunc {\n"),
	}
	c, err := guard.CountImportRefs(broken, "fmt", "fmt")
	if !errors.Is(err, guard.ProblemUnparsable) || c.Refs != nil || c.Seen != nil {
		t.Errorf("err = %v, counts = %+v; want ProblemUnparsable and no counts", err, c)
	}
	_, err = guard.CountImportRefs(fstest.MapFS{}, "fmt", "fmt")
	if err != nil {
		t.Errorf("an empty tree is an empty count, not an error (the caller's floor catches it): %v", err)
	}
	_, err = guard.CountImportRefs(os.DirFS(filepath.Join(t.TempDir(), "gone")), "fmt", "fmt")
	if !errors.Is(err, guard.ProblemUnlistable) || !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("missing root: err = %v, want ProblemUnlistable wrapping fs.ErrNotExist", err)
	}
}

// TestCompareBaseline pins every verdict of the comparison, including the
// one that makes it a ratchet: a count below the baseline is a drift.
func TestCompareBaseline(t *testing.T) {
	baseline := map[string]int{".": 2, "internal/a": 1}
	cases := []struct {
		name   string
		counts map[string]int
		want   []guard.Drift
	}{
		{"equal", map[string]int{".": 2, "internal/a": 1}, nil},
		{"new directory", map[string]int{".": 2, "internal/a": 1, "internal/b": 1},
			[]guard.Drift{{Dir: "internal/b", Got: 1, Want: 0, Kind: guard.DriftAbove}}},
		{"above baseline", map[string]int{".": 3, "internal/a": 1},
			[]guard.Drift{{Dir: ".", Got: 3, Want: 2, Kind: guard.DriftAbove}}},
		{"below baseline", map[string]int{".": 1, "internal/a": 1},
			[]guard.Drift{{Dir: ".", Got: 1, Want: 2, Kind: guard.DriftBelow}}},
		{"reached zero", map[string]int{".": 2},
			[]guard.Drift{{Dir: "internal/a", Got: 0, Want: 1, Kind: guard.DriftBelow}}},
		{"sorted by directory", map[string]int{".": 1, "internal/a": 2, "b": 1}, []guard.Drift{
			{Dir: ".", Got: 1, Want: 2, Kind: guard.DriftBelow},
			{Dir: "b", Got: 1, Want: 0, Kind: guard.DriftAbove},
			{Dir: "internal/a", Got: 2, Want: 1, Kind: guard.DriftAbove},
		}},
	}
	for _, c := range cases {
		if got := guard.CompareBaseline(c.counts, baseline); !reflect.DeepEqual(got, c.want) {
			t.Errorf("%s: got %+v, want %+v", c.name, got, c.want)
		}
	}
	bad := guard.CompareBaseline(map[string]int{"internal/z": 1}, map[string]int{"internal/z": 0, "y": -1})
	want := []guard.Drift{
		{Dir: "internal/z", Got: 1, Want: 0, Kind: guard.DriftAbove},
		{Dir: "internal/z", Got: 1, Want: 0, Kind: guard.DriftBadEntry},
		{Dir: "y", Got: 0, Want: -1, Kind: guard.DriftBadEntry},
	}
	if !reflect.DeepEqual(bad, want) {
		t.Errorf("non-positive entries: got %+v, want %+v", bad, want)
	}
}
